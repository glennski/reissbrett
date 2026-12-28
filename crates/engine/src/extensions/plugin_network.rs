//! Plugins and the network (plugin API 8, RSB-40). The sandbox has no connection of its own: a
//! plugin hands the host a request, which is checked here against its manifest and the origins the
//! user allowed it, sent by the app's own link without following redirects, and answered to the
//! plugin's open panel by `plugin.network.deliver`, so nothing waits while the server does.
//!
//! What is kept: the allowed origins, in the preferences. A credential for an origin is kept in
//! memory for this session only, added to the request here and taken out of the answer; a plugin
//! never sees it, and it is written nowhere.
//!
//! Only a person grants, in Manage plugins ([`Session::grant_plugin_origin`],
//! [`Session::set_plugin_token`]; neither is a command), as with font downloads (RSB-66): commands
//! read ([`specs`]), take back and send what was allowed. A script or an agent could otherwise open
//! any server for a plugin and send it the document.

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
    /// The person allowed plugin `id` to reach `origin`, in the app's own window. **Never call this
    /// from a command**: agents and scripts can't grant.
    pub fn grant_plugin_origin(&mut self, id: &str, origin: &str) -> std::result::Result<(), String> {
        if let Some(why) = crate::file_access::network_refused() {
            return Err(why);
        }
        let m = asking(self, "Plugins", id).map_err(|e| e.to_string())?;
        let origin = parse_origin(origin)?;
        if self.prefs.plugin_origins.entry(m.id).or_default().insert(origin) {
            self.plugins.unsaved = true;
        }
        Ok(())
    }

    /// The access token the person typed for an origin they allowed plugin `id` (empty: forget it),
    /// kept in memory only. **Never call this from a command**: with a token of its own choosing an
    /// agent could point the plugin's requests at another account on the allowed server.
    pub fn set_plugin_token(&mut self, id: &str, origin: &str, token: &str) -> std::result::Result<(), String> {
        let m = asking(self, "Plugins", id).map_err(|e| e.to_string())?;
        let origin = parse_origin(origin)?;
        allowed_origin(self, &m, &origin)?;
        let token = token.trim();
        // It goes into a header: nothing that could end one. The value is never quoted back.
        if token.len() > 4096 || !token.chars().all(|c| c.is_ascii_graphic()) {
            return Err("an access token is at most 4096 printable ASCII characters without spaces".into());
        }
        let key = (m.id, origin);
        if token.is_empty() {
            self.plugins.tokens.remove(&key);
        } else {
            self.plugins.tokens.insert(key, Secret::new(token));
        }
        Ok(())
    }

    /// A token for `origin` is held for plugin `id` (the token itself is never handed out).
    pub fn plugin_has_token(&self, id: &str, origin: &str) -> bool {
        self.plugins.tokens.contains_key(&(id.to_string(), origin.to_string()))
    }
}

fn allowed_origin(s: &Session, m: &Manifest, origin: &str) -> std::result::Result<(), String> {
    if granted(s, &m.id).any(|o| o == origin) {
        return Ok(());
    }
    Err(format!("{} isn't allowed to reach {origin}: only you can allow it, in the app (Plugins ▸ Manage plugins)", m.name))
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
    // Opening an address sends it: where the network is refused, and outside what the plugin asked
    // for, it isn't opened either.
    if let Some(why) = crate::file_access::network_refused() {
        return Err(why);
    }
    let network = m.permissions.network.as_ref().ok_or_else(|| format!("{} didn't ask permission to use the network", m.name))?;
    let (origin, path) = split_url(url)?;
    allowed_origin(s, m, &origin)?;
    network.check("GET", &path)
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
    // Its answer would draw into another document: it waits for its own, or goes with the panel.
    if open.doc != s.ds().ok().map(|d| d.uid) {
        return Ok(json!({"plugin": id, "delivered": false, "pending": open.requests.len(), "otherDocument": true}));
    }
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

/// The commands: reading, taking back and sending what was allowed. There is none that grants.
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "plugin.network.status",
            "Plugin network access",
            "{id} → {id, network (what the manifest asks: methods, paths, reason), origins: [{origin, hasToken}], pending}. Only the person can allow a server or set its token, in the app",
            false,
            status
        ),
        spec!(
            "plugin.network.revoke",
            "Revoke plugin network access",
            "{id, origin? (default: every one)} → like plugin.network.status",
            false,
            revoke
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
