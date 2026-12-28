//! Downloading a missing font (#754) through the suite's font store, `craft-font-store`: its
//! pinned Google Fonts and Noto indexes (compiled in) tell which families can be had, and it
//! downloads their files, checks each one's size and sha256 and installs them into Reißbrett's font
//! folder (`Reissbrett/Fonts` in the per-user data folder, [`reissbrett_text::userfonts`]), which
//! the font scan reads. Desktop only.
//!
//! Downloading is off until the user turns it on, in the app's own window ([`allow_downloads`],
//! which is not a command). The commands drive the store as its agent, as the store's rules
//! have it: they install while the user has downloading on, are refused while it is off, and can
//! never turn it on.
//!
//! A headless run has no window to click in. Whoever starts the process turns downloading on for
//! that process alone, from outside the commands: `reissbrett-cli --allow-font-downloads` or
//! `REISSBRETT_ALLOW_FONT_DOWNLOADS=1` in the environment of the CLI, the MCP server or the
//! server image ([`allow_downloads_for_process`], [`ALLOW_DOWNLOADS_ENV`]). That is the store's
//! host default: nothing is saved, and the user's own saved choice in the app still beats it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use craft_font_store::{Caller, Cancel, FontStore, Index, Network};
use serde_json::{Value, json};

use super::Download;
use crate::cmd::CommandSpec;
use crate::params::req_string;
use crate::{EngineError, Result, Session, bad, spec};

/// Lower-case family → (spelling, download). Installs are the machine's, so the jobs are the
/// process's, whichever document asked.
static JOBS: Mutex<BTreeMap<String, (String, Download)>> = Mutex::new(BTreeMap::new());

fn jobs() -> std::sync::MutexGuard<'static, BTreeMap<String, (String, Download)>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set(family: &str, state: Download) {
    if let Some(job) = jobs().get_mut(&family.to_lowercase()) {
        job.1 = state;
    }
}

/// Use `dir` as the font store instead of Reißbrett's font folder, for this process (a Nightly's
/// profile, tests: they never read the user's setting). The first call wins.
pub fn use_store_dir(dir: PathBuf) {
    reissbrett_text::userfonts::use_font_dir(dir);
}

/// The font store's folder: Reißbrett's font folder ([`reissbrett_text::userfonts::font_dir`]). The
/// fonts the store downloaded are there, and the user's choice to allow downloads is.
pub(super) fn store_dir() -> Option<PathBuf> {
    // This crate's tests never touch the user's store.
    if cfg!(test) {
        use_store_dir(std::env::temp_dir().join(format!("reissbrett-font-store-tests-{}", std::process::id())));
    }
    reissbrett_text::userfonts::font_dir()
}

pub(super) fn store(caller: Caller) -> Option<FontStore> {
    Some(FontStore::new(store_dir()?, caller))
}

/// The indexes, read once: the built-in ones compiled in and the sources the user added as last
/// fetched. No request.
pub(super) fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| store(Caller::Agent).map(|s| s.offline_indexes()).unwrap_or_else(|| Index::bundled().unwrap_or_default()))
}

/// The name of the source `family` can be downloaded from (`Google Fonts`, `Noto`), if any.
pub fn source(family: &str) -> Option<String> {
    let index = index();
    index.family(family.trim()).and_then(|f| index.source_of(f)).map(|s| s.name.clone())
}

/// The families the font store has that aren't installed and have `query` in their name (any
/// case), sorted by name, each once.
pub fn downloadable(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let named: BTreeMap<String, &str> =
        index().families().iter().map(|f| (f.family.to_lowercase(), f.family.as_str())).filter(|(k, _)| k.contains(&q)).collect();
    named.into_values().filter(|f| !reissbrett_text::has_family(f)).map(str::to_string).collect()
}

/// The environment variable that turns downloading on for a process whose operator can't click in
/// the app (the CLI, the MCP server, a container): `1`, `true`, `yes` or `on`.
pub const ALLOW_DOWNLOADS_ENV: &str = "REISSBRETT_ALLOW_FONT_DOWNLOADS";

/// The operator started this process with downloading allowed (`--allow-font-downloads`).
static PROCESS_OPT_IN: AtomicBool = AtomicBool::new(false);

/// Allow font downloads for the rest of this process: what `reissbrett-cli --allow-font-downloads`
/// does. For the process's operator, from its command line or environment; no command calls it,
/// so an agent can't. Nothing is saved: the app's own setting is untouched, and a choice the user
/// saved there (off) still wins.
pub fn allow_downloads_for_process() {
    PROCESS_OPT_IN.store(true, Ordering::Relaxed);
}

fn env_allows(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on" | "y" | "t"))
}

/// The store `font.download` and `font.downloads` drive. An agent's, unless the operator allowed
/// downloads for this process: then the store's host default is On (the app's setting beats it).
fn download_store(operator_allows: bool) -> Option<FontStore> {
    if operator_allows { store(Caller::User).map(|s| s.with_default_network(Network::On)) } else { store(Caller::Agent) }
}

pub(super) fn operator_allows() -> bool {
    PROCESS_OPT_IN.load(Ordering::Relaxed) || env_allows(std::env::var(ALLOW_DOWNLOADS_ENV).ok().as_deref())
}

/// Whether downloading fonts is on: the user turned it on in the app (the setting is kept in the
/// font folder), or the process's operator allowed it ([`allow_downloads_for_process`]).
pub fn downloads_allowed() -> bool {
    download_store(operator_allows()).is_some_and(|s| s.network() == Network::On)
}

/// Turn downloading fonts on. Only from the user's own action in the app's interface (a click in
/// the Missing fonts window), never from a command: agents can't.
pub fn allow_downloads() -> std::result::Result<(), String> {
    store(Caller::User).ok_or_else(|| "this system has no font store folder".to_string())?.enable_network().map_err(|e| e.to_string())
}

/// Turn downloading fonts off again, as the user's own choice in the app's interface (Preferences ▸
/// Privacy): the store's setting becomes Off and beats an operator's default for this process. The
/// fonts already downloaded stay installed. Not a command.
pub fn disallow_downloads() -> std::result::Result<(), String> {
    store(Caller::User).ok_or_else(|| "this system has no font store folder".to_string())?.disable_network().map_err(|e| e.to_string())
}

/// The downloads of this process: (family, state).
pub fn downloads() -> Vec<(String, Download)> {
    jobs().values().cloned().collect()
}

fn state_json(family: &str, state: &Download) -> Value {
    match state {
        Download::Running { done, total } => json!({"family": family, "state": "downloading", "done": done, "total": total}),
        Download::Installed => json!({"family": family, "state": "installed"}),
        Download::Failed(error) => json!({"family": family, "state": "failed", "error": error}),
    }
}

/// Delete the installed files of a family that no longer match their checksum: the store takes a
/// file that is there for installed, so a damaged one would never be fetched again.
// The app's own font store, not a path anyone names: the automation roots don't apply.
#[allow(clippy::disallowed_methods)]
fn drop_damaged(store: &FontStore, source: &str, family: &str) {
    let Some(have) = store.installed_family(source, family) else { return };
    for f in &have.files {
        let path = store.dir().join(&have.dir).join(&f.name);
        if std::fs::read(&path).is_ok_and(|bytes| craft_font_store::sha256_hex(&bytes) != f.sha256) {
            // A file that can't be deleted stays as it is, and the install says what is wrong.
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// `font.download`: start downloading `family`'s files on a thread of its own, or report the
/// download under way; a family that is there now fits the open document's text to it instead.
fn download(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "font.download";
    let family = req_string(CMD, p, "family")?.trim().to_string();
    let key = family.to_lowercase();
    let state = jobs().get(&key).map(|(_, st)| st.clone());
    if let Some(running @ Download::Running { .. }) = &state {
        return Ok(state_json(&family, running));
    }
    // Installed: even when no scan sees it (system fonts opted out), it isn't downloaded again.
    if state == Some(Download::Installed) || reissbrett_text::has_family(&family) {
        jobs().remove(&key);
        let refitted = crate::fonts::refit_open(s, None, Some(std::slice::from_ref(&family)));
        return Ok(json!({"family": family, "state": "installed", "refitted": refitted}));
    }
    let index = index();
    let found = index.family(&family).ok_or_else(|| bad(CMD, format!("{family} is not in the font store's index")))?;
    let operator = operator_allows();
    if !operator && !s.font_consented(&found.source) {
        return Err(EngineError::Disabled(
            CMD.into(),
            "downloading fonts is turned off for this document until the user allows it in the app (Text ▸ Missing fonts or Text ▸ Fonts); whoever starts a headless run may allow it with `reissbrett-cli --allow-font-downloads` or REISSBRETT_ALLOW_FONT_DOWNLOADS=1".into(),
        ));
    }
    let store = download_store(operator).ok_or_else(|| EngineError::Other("this system has no font store folder".into()))?;
    if store.network() != Network::On {
        return Err(EngineError::Disabled(
            CMD.into(),
            "downloading fonts is turned off; the user turns it on in Text ▸ Missing fonts, or whoever starts a headless run allows it with `reissbrett-cli --allow-font-downloads` or REISSBRETT_ALLOW_FONT_DOWNLOADS=1".into(),
        ));
    }
    let total: u64 = found.files.iter().map(|f| f.size).sum();
    let source = index.source_of(found).map(|src| src.name.clone());
    jobs().insert(key, (found.family.clone(), Download::Running { done: 0, total }));
    let name = found.family.clone();
    let spawned = std::thread::Builder::new().name("reissbrett-font-download".into()).spawn(move || {
        drop_damaged(&store, &found.source, &found.family);
        let result = store.install_family(index, found, &Cancel::new(), &mut |p| set(&name, Download::Running { done: p.done, total: p.total }));
        match result {
            Ok(_) => {
                // The new files are scanned here, off the interface's thread.
                reissbrett_text::rescan_system_fonts();
                set(&name, Download::Installed);
            }
            Err(e) => set(&name, Download::Failed(e.to_string())),
        }
    });
    if let Err(e) = spawned {
        jobs().remove(&family.to_lowercase());
        return Err(EngineError::Other(format!("couldn't start the download: {e}")));
    }
    Ok(json!({"family": found.family, "source": source, "state": "downloading", "done": 0, "total": total, "files": found.files.len()}))
}

/// The font commands that download: `font.download` and `font.downloads`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "font.download",
            "Download font",
            "{family}  downloads a missing font family from the font store (Google Fonts, Noto: pinned, checksum-verified files installed into Reißbrett's font folder in the user's data folder, where they stay) on a thread of its own; refused unless the user allowed downloads from that source for this file, which only they can, in the dialog the app shows before the first download (font.consents lists the permissions); a headless run is started with `--allow-font-downloads` or REISSBRETT_ALLOW_FONT_DOWNLOADS=1 by whoever runs it, never by a command. Call again to see its progress; once it is installed, the call fits the open document's text to it (text.refit) → {family, state: downloading|installed, done?, total?, refitted?}",
            true,
            download
        ),
        spec!(
            "font.downloads",
            "Font downloads",
            "{}  this session's font downloads and whether the open file may download (font.consents) → {allowed, downloads: [{family, state: downloading|installed|failed, done?, total?, error?}]}",
            false,
            |s, _| {
                let list: Vec<Value> = downloads().iter().map(|(f, st)| state_json(f, st)).collect();
                Ok(json!({"allowed": s.font_downloads_allowed_here(), "downloads": list}))
            }
        ),
    ]
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
