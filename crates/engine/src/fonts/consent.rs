//! Consent to external font downloads, per document (RSB-66).
//!
//! A download needs the person's yes for this **document**, this **person** (the signed-in account,
//! else this computer), this **source** (Google Fonts, Noto) and this version of the question
//! ([`CONSENT_VERSION`]). One yes covers every further family of that source in that document.
//! The record is the person's own ([`Prefs::font_consents`](crate::Prefs)), never part of the
//! document, so nobody consents for somebody else.
//!
//! What a document is: the account's or the server's file by its id, a file on this computer by its
//! path, a joined file by its server and id. A copy is another document and asks again; renaming the
//! document's title, or the account's file, doesn't. A document with none of these (never saved) has
//! its consent for this run only; its first save keeps it.
//!
//! Only the app's own dialog grants ([`Session::grant_font_consent`], not a command): commands read
//! ([`specs`]) and take back. Whoever starts a headless run may still allow downloads for that
//! process (`--allow-font-downloads`, [`super::download`]).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::params::string;
use crate::{Result, Session, spec};

/// The version of what the person was asked. A change to what is sent, or to whom, raises it, and
/// everyone is asked again.
pub const CONSENT_VERSION: u32 = 1;

/// One yes: downloads from `provider` for `document`, by `scope`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontConsent {
    /// The document ([`Session::consent_document`]).
    pub document: String,
    /// Its name when consent was given, for the list in the settings.
    pub name: String,
    /// Who consented: `local`, or the account.
    pub scope: String,
    /// The font store source's id.
    pub provider: String,
    pub version: u32,
}

/// Where a family's download comes from: what the person is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// The source's id, which consent is kept under.
    pub id: String,
    /// The source's name (`Google Fonts`, `Noto`).
    pub name: String,
    /// The hosts the files are actually fetched from, first choice first.
    pub hosts: Vec<String>,
}

/// The source of `family` and the hosts its files come from, from the bundled index: no request.
pub fn provider(family: &str) -> Option<Provider> {
    let index = index();
    let family = index.family(family.trim())?;
    let name = index.source_of(family).map_or_else(|| family.source.clone(), |s| s.name.clone());
    let mut hosts: Vec<String> = Vec::new();
    for url in family.files.first().map(|f| index.file_urls(family, f)).unwrap_or_default() {
        if let Some(host) = url.split("://").nth(1).and_then(|rest| rest.split('/').next())
            && !hosts.iter().any(|h| h == host)
        {
            hosts.push(host.to_string());
        }
    }
    Some(Provider { id: family.source.clone(), name, hosts })
}

fn index() -> &'static craft_font_store::Index {
    #[cfg(not(target_arch = "wasm32"))]
    return super::download::index();
    #[cfg(target_arch = "wasm32")]
    return super::web::index();
}

/// The name of the source with id `provider`, for the list of consents.
pub fn source_name(provider: &str) -> String {
    index().source(provider).map_or_else(|| provider.to_string(), |s| s.name.clone())
}

/// `server:file` of an invite link to a file on a server; its tokens and keys stay out.
fn linked_file(link: &str) -> Option<String> {
    let query = link.split_once('?')?.1;
    let value = |key: &str| query.split('&').find_map(|p| p.strip_prefix(key)?.strip_prefix('=')).filter(|v| !v.is_empty());
    Some(format!("online:{}:{}", bare(value("server")?), value("file")?))
}

/// A server address without its query (which may carry the server's key).
fn bare(server: &str) -> &str {
    server.split(['?', '#']).next().unwrap_or(server)
}

impl Session {
    /// What identifies the open document for consent, and whether it lasts beyond this run.
    pub fn consent_document(&self) -> Option<(String, bool)> {
        let d = self.ds().ok()?;
        // A branch's tab is the same file as its main one.
        let uid = d.branch_of.as_ref().map_or(d.uid, |b| b.0);
        let main = self.docs.iter().find(|x| x.uid == uid)?;
        let live = self.live.iter().find(|l| l.doc_uid == Some(uid));
        let on_server = live.and_then(|l| {
            if let Some(id) = &l.account {
                return Some(format!("account:{}:{id}", self.account().map_or("", |a| bare(&a.server))));
            }
            l.published.as_ref().map(|p| format!("online:{}:{}", bare(&p.server), p.file))
        });
        let lasting = on_server
            .or_else(|| main.path.as_ref().map(|p| format!("file:{p}")))
            .or_else(|| live.and_then(|l| l.info.as_ref()).and_then(|i| linked_file(&i.link)));
        Some(match lasting {
            Some(id) => (id, true),
            None => (format!("tab:{uid}"), false),
        })
    }

    /// Who is consenting: the account (by a hash, so the list holds no address), else this computer.
    fn consent_scope(&self) -> String {
        match self.account() {
            Some(a) => {
                let who = if a.email.is_empty() { &a.id } else { &a.email };
                let hash = craft_font_store::sha256_hex(who.to_lowercase().as_bytes());
                format!("account:{}:{}", bare(&a.server), hash.get(..16).unwrap_or(&hash))
            }
            None => "local".into(),
        }
    }

    /// Whether the person allowed downloads from `provider` for the open document.
    pub fn font_consented(&self, provider: &str) -> bool {
        let Some((document, _)) = self.consent_document() else { return false };
        let scope = self.consent_scope();
        self.prefs
            .font_consents
            .iter()
            .chain(&self.run_font_consents)
            .any(|c| c.version == CONSENT_VERSION && c.document == document && c.scope == scope && c.provider == provider)
    }

    /// Whether a download from `provider` may start for the open document: its consent, with the
    /// font store's switch on, or the operator's permission for this process.
    pub fn font_download_allowed(&self, provider: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if super::download::operator_allows() {
            return super::downloads_allowed();
        }
        self.font_consented(provider) && super::downloads_allowed()
    }

    /// Whether the open document may download from some source now: what `font.downloads` and
    /// `font.search` report to scripts and agents.
    pub fn font_downloads_allowed_here(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if super::download::operator_allows() {
            return super::downloads_allowed();
        }
        super::downloads_allowed() && self.font_consents().any(|c| self.font_consented(&c.provider))
    }

    /// The person said yes, in the app's own dialog, to downloads from `provider` for the open
    /// document. **Never call this from a command**: agents can't consent.
    pub fn grant_font_consent(&mut self, provider: &str) -> std::result::Result<(), String> {
        // The store itself downloads only with its switch on.
        super::allow_downloads()?;
        self.record_font_consent(provider)
    }

    fn record_font_consent(&mut self, provider: &str) -> std::result::Result<(), String> {
        let (document, lasting) = self.consent_document().ok_or("no file is open")?;
        let name = self.doc().map(|d| d.name.clone()).unwrap_or_default();
        let consent = FontConsent { document, name, scope: self.consent_scope(), provider: provider.to_string(), version: CONSENT_VERSION };
        let list = if lasting { &mut self.prefs.font_consents } else { &mut self.run_font_consents };
        list.retain(|c| (&c.document, &c.scope, &c.provider) != (&consent.document, &consent.scope, &consent.provider));
        list.push(consent);
        self.prefs_unsaved |= lasting;
        Ok(())
    }

    /// The never-saved document `uid` now has a file at `path`: what was consented to for it stays.
    pub(crate) fn keep_font_consents(&mut self, uid: u64, path: &str) {
        let tab = format!("tab:{uid}");
        let (mine, others): (Vec<FontConsent>, Vec<FontConsent>) =
            std::mem::take(&mut self.run_font_consents).into_iter().partition(|c| c.document == tab);
        self.run_font_consents = others;
        self.prefs_unsaved |= !mine.is_empty();
        self.prefs.font_consents.extend(mine.into_iter().map(|c| FontConsent { document: format!("file:{path}"), ..c }));
    }

    /// Every consent given, the lasting ones and this run's.
    pub fn font_consents(&self) -> impl Iterator<Item = &FontConsent> {
        self.prefs.font_consents.iter().chain(&self.run_font_consents)
    }

    /// Take consent back: for `document` and `provider`, or all of either. No new request starts;
    /// fonts already downloaded stay. How many went.
    pub fn revoke_font_consents(&mut self, document: Option<&str>, provider: Option<&str>) -> usize {
        let before = self.font_consents().count();
        let hit = |c: &FontConsent| document.is_none_or(|d| d == c.document) && provider.is_none_or(|p| p == c.provider);
        self.prefs.font_consents.retain(|c| !hit(c));
        self.run_font_consents.retain(|c| !hit(c));
        let left = self.font_consents().count();
        if left < before {
            self.prefs_unsaved = true;
            // The last one: the store's own switch goes off too, as the person's choice.
            if left == 0
                && let Err(e) = super::disallow_downloads()
            {
                log::warn!("the font store's download switch could not be turned off: {e}");
            }
        }
        before - left
    }
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    let current = s.consent_document().map(|d| d.0);
    let consents: Vec<Value> = s
        .font_consents()
        .map(|c| {
            json!({"document": c.document, "name": c.name, "provider": c.provider, "source": source_name(&c.provider),
                "current": current.as_deref() == Some(c.document.as_str())})
        })
        .collect();
    Ok(json!({"document": current, "consents": consents}))
}

fn revoke(s: &mut Session, p: &Value) -> Result<Value> {
    let revoked = s.revoke_font_consents(string(p, "document").as_deref(), string(p, "provider").as_deref());
    Ok(json!({"revoked": revoked, "left": s.font_consents().count()}))
}

/// The consent commands: reading and taking back. There is none that grants.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "font.consents",
            "Font download permissions",
            "{}  the documents the person allowed font downloads for, and the open document's id → {document, consents: [{document, name, provider, source, current}]}. Only the person can give one, in the app",
            false,
            list
        ),
        spec!(
            "font.revokeConsent",
            "Revoke font download permission",
            "{document?, provider? (as font.consents names them; neither: every one)}  takes permissions to download fonts back: nothing new is fetched for them, fonts already downloaded stay installed (font.remove deletes them) → {revoked, left}",
            false,
            revoke
        ),
    ]
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
