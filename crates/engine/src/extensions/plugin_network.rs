//! Plugins and the network (plugin API 8, RSB-40). The sandbox has no connection of its own: a
//! plugin hands the host a request, which is checked here against its manifest and the origins the
//! user allowed it, sent by the app's own link without following redirects, and answered to the
//! plugin's open panel by `plugin.network.deliver`, so nothing waits while the server does.
//!
//! What is kept: the allowed origins, in the preferences. A credential for an origin is kept in
//! memory for this session only, added to the request here and taken out of the answer; a plugin
//! never sees it, and it is written nowhere.

use std::collections::BTreeSet;

use reissbrett_plugin::{HttpRequest, Manifest, parse_origin, split_url};
use serde_json::{Value, json};

use crate::account::Secret;
use crate::cmd::CommandSpec;
use crate::live::{NetReply, NetRequest, PluginCall};
use crate::params::{req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// The most requests a panel may have waiting.
pub(crate) const MAX_PENDING: usize = 8;

/// The origins the user allowed plugin `id` to reach.
pub(crate) fn granted<'a>(s: &'a Session, id: &str) -> impl Iterator<Item = &'a String> {
    s.prefs.plugin_origins.get(id).into_iter().flatten()
}

impl Session {
    /// A token for `origin` is held for plugin `id` (the token itself is never handed out).
    pub fn plugin_has_token(&self, id: &str, origin: &str) -> bool {
        self.plugins.tokens.contains_key(&(id.to_string(), origin.to_string()))
    }
}

fn allowed_origin(s: &Session, m: &Manifest, origin: &str) -> std::result::Result<(), String> {
    if granted(s, &m.id).any(|o| o == origin) {
        return Ok(());
    }
    Err(format!("{} isn't allowed to reach {origin}: allow it in Plugins ▸ Manage plugins (`plugin.network.allow`)", m.name))
}

/// Whether plugin `m` may send `r` now: its origin, its path and the origin it goes to.
pub(crate) fn permit(s: &Session, m: &Manifest, r: &HttpRequest) -> std::result::Result<String, String> {
    let network = m.permissions.network.as_ref().ok_or_else(|| format!("{} didn't ask permission to use the network", m.name))?;
    let (origin, path) = split_url(&r.url)?;
    allowed_origin(s, m, &origin)?;
    network.check(&r.method, &path)?;
    Ok(origin)
}

/// Whether plugin `m` may open `url` for the user: an address of an origin it may reach.
pub(crate) fn permit_open(s: &Session, m: &Manifest, url: &str) -> std::result::Result<(), String> {
    if m.permissions.network.is_none() {
        return Err(format!("{} didn't ask permission to use the network", m.name));
    }
    allowed_origin(s, m, &split_url(url)?.0)
}

/// Forget what plugin `id` was allowed, its credentials and what it still wanted to send.
pub(crate) fn forget(s: &mut Session, id: &str) {
    s.prefs.plugin_origins.remove(id);
    s.plugins.tokens.retain(|(plugin, _), _| plugin != id);
}

/// The installed plugin `id`, which must have asked for the network.
fn asking(s: &Session, cmd: &str, id: &str) -> Result<Manifest> {
    let m = crate::plugins::installed(s, cmd, id)?.manifest.clone();
    if m.permissions.network.is_none() {
        return Err(bad(cmd, format!("{} doesn't ask for the network (`permissions.network`)", m.name)));
    }
    Ok(m)
}

fn status_of(s: &Session, m: &Manifest) -> Value {
    let origins: Vec<Value> = granted(s, &m.id).map(|o| json!({"origin": o, "hasToken": s.plugin_has_token(&m.id, o)})).collect();
    let pending = s.plugins.panel(&m.id).map_or(0, |p| p.requests.len());
    json!({"id": m.id, "network": m.permissions.network, "origins": origins, "pending": pending})
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "plugin.network.status";
    let m = asking(s, CMD, &req_string(CMD, p, "id")?)?;
    Ok(status_of(s, &m))
}

fn allow(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "plugin.network.allow";
    if let Some(why) = crate::file_access::network_refused() {
        return Err(EngineError::Other(why));
    }
    let m = asking(s, CMD, &req_string(CMD, p, "id")?)?;
    let origin = parse_origin(&req_string(CMD, p, "origin")?).map_err(|e| bad(CMD, e))?;
    if s.prefs.plugin_origins.entry(m.id.clone()).or_insert_with(BTreeSet::new).insert(origin) {
        s.plugins.unsaved = true;
    }
    Ok(status_of(s, &m))
}

fn revoke(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "plugin.network.revoke";
    let m = asking(s, CMD, &req_string(CMD, p, "id")?)?;
    match string(p, "origin") {
        None => forget(s, &m.id),
        Some(o) => {
            let origin = parse_origin(&o).map_err(|e| bad(CMD, e))?;
            if let Some(set) = s.prefs.plugin_origins.get_mut(&m.id) {
                set.remove(&origin);
                if set.is_empty() {
                    s.prefs.plugin_origins.remove(&m.id);
                }
            }
            s.plugins.tokens.remove(&(m.id.clone(), origin));
        }
    }
    s.plugins.unsaved = true;
    Ok(status_of(s, &m))
}

fn token(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "plugin.network.token";
    let m = asking(s, CMD, &req_string(CMD, p, "id")?)?;
    let origin = parse_origin(&req_string(CMD, p, "origin")?).map_err(|e| bad(CMD, e))?;
    allowed_origin(s, &m, &origin).map_err(|e| bad(CMD, e))?;
    let token = string(p, "token").unwrap_or_default();
    let token = token.trim();
    // It goes into a header: nothing that could end one. The value is never quoted back.
    if token.len() > 4096 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(bad(CMD, "`token` must be at most 4096 printable ASCII characters without spaces"));
    }
    let key = (m.id.clone(), origin);
    if token.is_empty() {
        s.plugins.tokens.remove(&key);
    } else {
        s.plugins.tokens.insert(key, Secret::new(token));
    }
    Ok(status_of(s, &m))
}

/// Send the oldest waiting request of plugin `id`'s panel and call the plugin back with the answer,
/// or with why there is none.
fn deliver(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "plugin.network.deliver";
    let id = req_string(CMD, p, "id")?;
    let open = s.plugins.panel(&id).ok_or_else(|| bad(CMD, format!("`{id}` has no panel open")))?;
    let Some(request) = open.requests.front().cloned() else {
        return Ok(json!({"plugin": id, "delivered": false, "pending": 0}));
    };
    let manifest = open.manifest.clone();
    // Checked again: the permission may have been taken back since it was asked.
    let answer = match permit(s, &manifest, &request) {
        Err(why) => Err(why),
        Ok(origin) => {
            let token = s.plugins.tokens.get(&(id.clone(), origin)).cloned();
            let call = PluginCall { method: request.method.clone(), url: request.url.clone(), body: request.body.clone(), token: token.clone() };
            match s.net(NetRequest::PluginHttp(call)) {
                Err(EngineError::Waiting) => return Err(EngineError::Waiting),
                Err(e) => Err(e.to_string()),
                Ok((NetReply::PluginHttp(reply), _)) => reply.map(|mut r| {
                    // A server that echoes the credential must not hand it to the plugin.
                    if let Some(t) = token.as_ref().filter(|t| !t.expose().is_empty()) {
                        r.body = r.body.replace(t.expose(), "…");
                        r.content_type = r.content_type.replace(t.expose(), "…");
                    }
                    r
                }),
                Ok(_) => Err("the request wasn't answered".into()),
            }
        }
    };
    let response = match answer {
        Ok(r) => {
            json!({"id": request.id, "status": r.status, "ok": (200..300).contains(&r.status), "contentType": r.content_type, "body": r.body})
        }
        Err(why) => json!({"id": request.id, "status": 0, "ok": false, "error": why}),
    };
    let status = response["status"].clone();
    let mut out = crate::plugins::answer(s, &id, response)?;
    out["delivered"] = json!(true);
    out["status"] = status;
    Ok(out)
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "plugin.network.status",
            "Plugin network access",
            "{id} → {id, network (what the manifest asks: methods, paths, reason), origins: [{origin, hasToken}], pending}",
            false,
            status
        ),
        spec!(
            "plugin.network.allow",
            "Allow plugin a server",
            "{id, origin (https://host[:port]; http for this machine only)} lets the plugin send its requests there → like plugin.network.status. Ask the user first",
            false,
            allow
        ),
        spec!(
            "plugin.network.revoke",
            "Revoke plugin network access",
            "{id, origin? (default: every one)} → like plugin.network.status",
            false,
            revoke
        ),
        spec!(
            "plugin.network.token",
            "Set plugin access token",
            "{id, origin (allowed before), token (empty: forget it)} the host sends it as `Authorization: Bearer`; kept for this session only, never saved, never shown to the plugin → like plugin.network.status",
            false,
            token
        ),
        spec!(
            "plugin.network.deliver",
            "Send plugin request",
            "{id} sends the oldest request the plugin's open panel is waiting for and calls the plugin back with the answer → {delivered, status (0: no answer), pending, …like plugin.event}. The app does this by itself; scripts and agents call it while `pending` isn't 0",
            false,
            deliver
        ),
    ]
}
