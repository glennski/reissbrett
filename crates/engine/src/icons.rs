//! Icon libraries (#1300): openly licensed icon sets downloaded on request, searched by name and
//! placed as vector layers at any size, in any colour and in any of the set's variants. Desktop
//! only.
//!
//! Each library is one pinned npm package archive. Its size and sha256 are checked before its SVGs
//! are unpacked into `<icons folder>/<library>/<variant>/<name>.svg`, with the library's licence
//! beside them, and a marker of the version and digest that was installed. As with fonts, nothing is
//! downloaded until the user allows it in the app's own window ([`allow_downloads`], which is not a
//! command). A library stays on the computer after one download, so searching and placing icons never
//! touch the network, from the app, the CLI, the control channel or MCP. `icons.update` fetches the
//! pinned archive again (checked like the first download) and `icons.remove` deletes a library.
// shortcut: Reissbrett's own folder and list. A suite-wide icon store belongs in craft-libs once a
// second app (deckcraft#1484) wants one.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use reissbrett_color::Color;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::automation::file_access as fa;
use crate::cmd::CommandSpec;
use crate::fonts::Download;
use crate::params::{boolean, num, req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// An icon set: where its archive comes from and how its files map to variants and names.
pub struct Library {
    /// The id commands name it by.
    pub id: &'static str,
    pub name: &'static str,
    pub licence: &'static str,
    /// Who made the icons, for the credit the licence asks for.
    pub credit: &'static str,
    pub homepage: &'static str,
    /// The pinned package version ([`Library::url`] names the same one).
    pub version: &'static str,
    /// The first is the default.
    pub variants: &'static [&'static str],
    url: &'static str,
    size: u64,
    sha256: &'static str,
    /// An archive path → `<variant>/<name>.svg`, or None for a file that isn't an icon.
    place: fn(&str) -> Option<String>,
}

const PHOSPHOR_WEIGHTS: [&str; 6] = ["regular", "thin", "light", "bold", "fill", "duotone"];

/// Material Symbols: the style and FILL axes as variants; the package has weight 400, grade 0 and
/// optical size 48 only.
const MATERIAL_VARIANTS: [&str; 6] = ["outlined", "outlined-fill", "rounded", "rounded-fill", "sharp", "sharp-fill"];

/// The libraries the Icons tab offers.
pub const LIBRARIES: [Library; 3] = [
    Library {
        id: "phosphor",
        name: "Phosphor Icons",
        licence: "MIT",
        credit: "Phosphor Icons",
        homepage: "https://phosphoricons.com",
        version: "2.1.1",
        variants: &PHOSPHOR_WEIGHTS,
        url: "https://registry.npmjs.org/@phosphor-icons/core/-/core-2.1.1.tgz",
        size: 1_443_064,
        sha256: "313332be6190b724da24107addd781799b48bf76b13963f24501112ffe1baadd",
        place: place_phosphor,
    },
    Library {
        id: "bootstrap",
        name: "Bootstrap Icons",
        licence: "MIT",
        credit: "The Bootstrap Authors",
        homepage: "https://icons.getbootstrap.com",
        version: "1.13.2",
        variants: &["regular", "fill"],
        url: "https://registry.npmjs.org/bootstrap-icons/-/bootstrap-icons-1.13.2.tgz",
        size: 883_452,
        sha256: "7b5960145e1ab14a49a117f96a9e5a54a94fdf07f21e302d9e4f88d73dd19f9c",
        place: place_bootstrap,
    },
    Library {
        id: "material",
        name: "Material Symbols",
        licence: "Apache-2.0",
        credit: "Google",
        homepage: "https://fonts.google.com/icons",
        version: "0.51.0",
        variants: &MATERIAL_VARIANTS,
        url: "https://registry.npmjs.org/@material-symbols/svg-400/-/svg-400-0.51.0.tgz",
        size: 1_941_546,
        sha256: "1309760a7a0593dc74b054aefa33e016839a6f6b07849741d269734631db93d7",
        place: place_material,
    },
];

impl Library {
    /// The size of the pinned archive in bytes: what a download fetches.
    pub fn bytes(&self) -> u64 {
        self.size
    }
}

/// `package/assets/<weight>/<name>-<weight>.svg` (`<name>.svg` for regular).
fn place_phosphor(path: &str) -> Option<String> {
    let (weight, file) = path.strip_prefix("package/assets/")?.split_once('/')?;
    let stem = file.strip_suffix(".svg")?;
    let name = if weight == "regular" { stem } else { stem.strip_suffix(weight)?.strip_suffix('-')? };
    (PHOSPHOR_WEIGHTS.contains(&weight) && is_name(name)).then(|| format!("{weight}/{name}.svg"))
}

/// `package/icons/<name>.svg`; `<name>-fill.svg` is `<name>`'s fill variant.
fn place_bootstrap(path: &str) -> Option<String> {
    let stem = path.strip_prefix("package/icons/")?.strip_suffix(".svg")?;
    let (variant, name) = stem.strip_suffix("-fill").map_or(("regular", stem), |base| ("fill", base));
    is_name(name).then(|| format!("{variant}/{name}.svg"))
}

/// `package/<style>/<name>.svg`; `<name>-fill.svg` is the style's filled variant. Its names have
/// `_` where the others have `-`.
fn place_material(path: &str) -> Option<String> {
    let (style, file) = path.strip_prefix("package/")?.split_once('/')?;
    let stem = file.strip_suffix(".svg")?;
    let (variant, name) = stem.strip_suffix("-fill").map_or_else(|| (style.to_string(), stem), |base| (format!("{style}-fill"), base));
    let name = name.replace('_', "-");
    (MATERIAL_VARIANTS.contains(&variant.as_str()) && is_name(&name)).then(|| format!("{variant}/{name}.svg"))
}

/// An icon name as the libraries spell them; nothing else reaches a path.
fn is_name(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Largest icon file read, and all of a library's files together.
const MAX_SVG: u64 = 256 * 1024;
const MAX_UNPACKED: u64 = 64 * 1024 * 1024;
const ALLOWED: &str = "downloads-allowed";
/// A library's file holding the version and archive digest it was installed from.
const MARKER: &str = "INSTALLED";
/// What a refusal says when nobody has allowed downloading yet. The person at the app does; no
/// command, agent or script can.
const HOW_TO_ALLOW: &str = "downloading icon libraries is turned off. Only the person using the Reißbrett app can turn it on: open the Icons tab and click Download (no command or agent can). A library downloads once and then works offline here";

/// How many times a download reached for the network in this process (tests assert it stays put).
static NETWORK_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

/// Library id → its download in this process.
static JOBS: Mutex<BTreeMap<&'static str, Download>> = Mutex::new(BTreeMap::new());
/// (library, variant) → its icon names, sorted; dropped when the library is installed again.
type Names = HashMap<(&'static str, String), Arc<[String]>>;
static NAMES: Mutex<Option<Names>> = Mutex::new(None);
/// Set by [`use_dir`].
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn set(id: &'static str, state: Download) {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).insert(id, state);
}

/// Keep the icons in `dir` instead of the user's folder, for this process (a Nightly's profile,
/// tests). The first call wins.
pub fn use_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// The icons folder: `Reissbrett/Icons` in the platform's folder for app data (beside the suite's
/// font store). Reissbrett's own folder: it is read and written outside any automation roots
/// ([`fa::app_owned`]), with names no command chooses.
pub fn dir() -> Option<PathBuf> {
    if let Some(dir) = DIR.get() {
        return Some(dir.clone());
    }
    // This crate's tests never touch the user's icons.
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("reissbrett-icons-tests-{}", std::process::id())));
    }
    let store = craft_font_catalog::font_store_dir(&craft_font_catalog::FontEnv::from_process())?;
    Some(store.with_file_name("Reissbrett").join("Icons"))
}

pub fn library(id: &str) -> Option<&'static Library> {
    LIBRARIES.iter().find(|l| l.id == id)
}

/// Whether `lib`'s icons are in `root`.
fn installed_in(root: &Path, lib: &Library) -> bool {
    fa::app_owned(|| fa::is_dir(root.join(lib.id).join(lib.variants[0])))
}

/// Whether `lib`'s icons are on this computer.
pub fn installed(lib: &Library) -> bool {
    dir().is_some_and(|d| installed_in(&d, lib))
}

/// The marker `lib` is installed from in `root`: its version and archive digest.
fn marker_in(root: &Path, lib: &Library) -> Option<String> {
    let bytes = fa::app_owned(|| fa::read_capped(root.join(lib.id).join(MARKER), 512)).ok()?;
    Some(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// Whether the copy in `root` is the archive this build pins. A copy made before the marker existed
/// is not known to be.
fn up_to_date_in(root: &Path, lib: &Library) -> bool {
    installed_in(root, lib) && marker_in(root, lib).is_some_and(|m| m == format!("{} {}", lib.version, lib.sha256))
}

/// Whether `lib` is installed from the archive this build pins (`icons.update` has nothing to do).
pub fn up_to_date(lib: &Library) -> bool {
    dir().is_some_and(|d| up_to_date_in(&d, lib))
}

/// The version `lib` was installed at, when it was installed with a marker.
pub fn installed_version(lib: &Library) -> Option<String> {
    let marker = dir().and_then(|d| marker_in(&d, lib))?;
    marker.split_whitespace().next().map(str::to_string)
}

/// Delete `lib` from `root`: its icons, its licence and a half-finished download. Whether anything
/// was there. Not undoable.
fn remove_in(root: &Path, lib: &Library) -> std::result::Result<bool, String> {
    if matches!(download_state(lib), Some(Download::Running { .. })) {
        return Err(format!("{} is downloading right now; remove it once that is done", lib.name));
    }
    let mut was = false;
    for folder in [root.join(lib.id), root.join(format!("{}.part", lib.id))] {
        if fa::app_owned(|| fa::exists(&folder)) {
            was = true;
            fa::app_owned(|| fa::remove_dir_all(&folder)).map_err(|e| format!("couldn't remove {}: {e}", lib.name))?;
        }
    }
    if let Some(cache) = NAMES.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        cache.retain(|(id, _), _| *id != lib.id);
    }
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).remove(lib.id);
    Ok(was)
}

/// Delete `lib` from this computer.
pub fn remove(lib: &Library) -> std::result::Result<bool, String> {
    let root = dir().ok_or("this system has no folder for app data")?;
    remove_in(&root, lib)
}

/// Whether the user allowed downloading icon libraries.
pub fn downloads_allowed() -> bool {
    dir().is_some_and(|d| fa::app_owned(|| fa::exists(d.join(ALLOWED))))
}

/// Allow downloading icon libraries. Only from the user's own action in the app's interface (a
/// Download button in the Icons tab), never from a command: agents can't.
pub fn allow_downloads() -> std::result::Result<(), String> {
    let dir = dir().ok_or("this system has no folder for app data")?;
    fa::app_owned(|| fa::create_dir_all(&dir).and_then(|()| fa::write(dir.join(ALLOWED), b""))).map_err(|e| e.to_string())
}

/// Take the permission back: downloading icon libraries is off again, as before the first click.
/// The libraries already on the computer stay and keep working offline. Like [`allow_downloads`] it
/// is for the app's own interface; a command cannot call it, so an agent can neither allow nor
/// revoke.
pub fn disallow_downloads() -> std::result::Result<(), String> {
    dir().map_or(Ok(()), |d| disallow_in(&d))
}

/// [`disallow_downloads`] for the icons folder `dir`: the marker goes, nothing else.
pub(crate) fn disallow_in(dir: &Path) -> std::result::Result<(), String> {
    let marker = dir.join(ALLOWED);
    if !fa::app_owned(|| fa::exists(&marker)) {
        return Ok(());
    }
    fa::app_owned(|| fa::remove_file(&marker)).map_err(|e| e.to_string())
}

/// `lib`'s download in this process, if one ran.
pub fn download_state(lib: &Library) -> Option<Download> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).get(lib.id).cloned()
}

/// The names of `lib`'s icons in `variant`, sorted (empty when it isn't installed).
pub fn names(lib: &'static Library, variant: &str) -> Arc<[String]> {
    let mut cache = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some(found) = cache.get(&(lib.id, variant.to_string())) {
        return found.clone();
    }
    let mut list: Vec<String> = dir()
        .and_then(|d| fa::app_owned(|| fa::read_dir(d.join(lib.id).join(variant))).ok())
        .into_iter()
        .flatten()
        .filter_map(|p| p.file_name()?.to_str()?.strip_suffix(".svg").filter(|n| is_name(n)).map(str::to_string))
        .collect();
    list.sort();
    let list: Arc<[String]> = list.into();
    // An empty list isn't kept: the library may be installing.
    if !list.is_empty() {
        cache.insert((lib.id, variant.to_string()), list.clone());
    }
    list
}

/// The names in `names` holding every word of `query` (any case).
pub fn search<'a>(names: &'a [String], query: &str) -> Vec<&'a str> {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).collect();
    names.iter().filter(|n| words.iter().all(|w| n.contains(w))).map(String::as_str).collect()
}

/// Icon `name` of `lib` in `variant` as SVG drawn in `color`.
pub fn svg(lib: &Library, variant: &str, name: &str, color: Color) -> std::result::Result<String, String> {
    if !lib.variants.contains(&variant) {
        return Err(format!("{} has no variant `{variant}`; it has {}", lib.name, lib.variants.join(", ")));
    }
    if !is_name(name) {
        return Err(format!("`{name}` is not an icon name"));
    }
    if !installed(lib) {
        return Err(not_installed_message(lib));
    }
    let path = dir().ok_or("this system has no folder for app data")?.join(lib.id).join(variant).join(format!("{name}.svg"));
    let bytes = fa::app_owned(|| fa::read_capped(&path, MAX_SVG)).map_err(|_| format!("{} has no icon `{name}` in {variant}", lib.name))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{}'s icon `{name}` isn't text", lib.name))?;
    let hex = color.to_css_hex();
    Ok(if text.contains("currentColor") {
        text.replace("currentColor", &hex)
    } else {
        // Material Symbols name no colour: the root's fill is inherited by every path.
        text.replacen("<svg ", &format!("<svg fill=\"{hex}\" "), 1)
    })
}

/// Icon `name` drawn in `color`, alone in a document of its own (the Icons tab's tiles).
pub fn preview(lib: &Library, variant: &str, name: &str, color: Color) -> Option<(reissbrett_doc::Document, reissbrett_doc::NodeId)> {
    let text = svg(lib, variant, name, color).ok()?;
    let mut doc = reissbrett_doc::Document::new(name);
    let page = doc.current_page?;
    let id = reissbrett_svg::import_svg(&mut doc, text.as_bytes(), page, 0.0, 0.0, name).ok()?;
    Some((doc, id))
}

/// Unpack `lib`'s archive `tgz` into `into/<lib id>`, replacing what was there: the number of icons.
fn unpack(lib: &Library, tgz: &[u8], into: &Path) -> std::result::Result<usize, String> {
    fa::app_owned(|| unpack_into(lib, tgz, into))
}

fn unpack_into(lib: &Library, tgz: &[u8], into: &Path) -> std::result::Result<usize, String> {
    let fail = |e: &dyn std::fmt::Display| format!("couldn't unpack {}: {e}", lib.name);
    let part = into.join(format!("{}.part", lib.id));
    let _ = fa::remove_dir_all(&part);
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(tgz));
    let (mut icons, mut total) = (0, 0u64);
    for entry in archive.entries().map_err(|e| fail(&e))? {
        let mut entry = entry.map_err(|e| fail(&e))?;
        let path = entry.path().map_err(|e| fail(&e))?.to_string_lossy().into_owned();
        let to = if path == "package/LICENSE" { Some("LICENSE".to_string()) } else { (lib.place)(&path) };
        let Some(to) = to.filter(|_| entry.size() <= MAX_SVG) else { continue };
        total += entry.size();
        if total > MAX_UNPACKED {
            return Err(format!("{} unpacks to more than {} MB", lib.name, MAX_UNPACKED / 1024 / 1024));
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| fail(&e))?;
        let file = part.join(&to);
        file.parent().map_or(Ok(()), fa::create_dir_all).and_then(|()| fa::write(&file, &bytes)).map_err(|e| fail(&e))?;
        icons += usize::from(to != "LICENSE");
    }
    if icons == 0 {
        let _ = fa::remove_dir_all(&part);
        return Err(format!("{}'s archive has no icons", lib.name));
    }
    let marker = format!("{} {:x}\n", lib.version, Sha256::digest(tgz));
    fa::write(part.join(MARKER), marker.as_bytes()).map_err(|e| fail(&e))?;
    // The copy there now stays until the new one is in place: a failed update loses nothing.
    let dest = into.join(lib.id);
    let old = into.join(format!("{}.old", lib.id));
    let _ = fa::remove_dir_all(&old);
    let had = fa::exists(&dest);
    if had {
        fa::rename(&dest, &old).map_err(|e| fail(&e))?;
    }
    if let Err(e) = fa::rename(&part, &dest) {
        if had {
            let _ = fa::rename(&old, &dest);
        }
        return Err(fail(&e));
    }
    if had {
        let _ = fa::remove_dir_all(&old);
    }
    if let Some(cache) = NAMES.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        cache.retain(|(id, _), _| *id != lib.id);
    }
    Ok(icons)
}

/// Download `lib`'s archive, reporting bytes read (at most its pinned size plus one byte; [`install`] checks it).
fn fetch(lib: &'static Library) -> std::result::Result<Vec<u8>, String> {
    NETWORK_ATTEMPTS.fetch_add(1, Ordering::Relaxed);
    let fail = |e: &dyn std::fmt::Display| format!("couldn't download {}: {e}", lib.name);
    let response = ureq::get(lib.url).call().map_err(|e| fail(&e))?;
    let mut reader = response.into_body().into_with_config().limit(lib.size + 1).reader();
    let mut bytes = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| fail(&e))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
        set(lib.id, Download::Running { done: bytes.len() as u64, total: lib.size });
    }
    Ok(bytes)
}

/// Whether `bytes` are the archive `lib` pins, by exact size and sha256.
fn verify(lib: &Library, bytes: &[u8]) -> std::result::Result<(), String> {
    let sum = format!("{:x}", Sha256::digest(bytes));
    if bytes.len() as u64 != lib.size || sum != lib.sha256 {
        return Err(format!("{}'s download isn't the expected file (size or checksum differs); nothing was installed", lib.name));
    }
    Ok(())
}

/// Check `tgz` against `lib`'s pin, then unpack it into `into`: nothing is unpacked from a file that
/// fails the check.
fn install(lib: &Library, tgz: &[u8], into: &Path) -> std::result::Result<usize, String> {
    verify(lib, tgz)?;
    unpack(lib, tgz, into)
}

fn lib_param(cmd: &str, p: &Value) -> Result<&'static Library> {
    let id = req_string(cmd, p, "library")?;
    library(&id).ok_or_else(|| bad(cmd, format!("no icon library `{id}`; there are {}", LIBRARIES.map(|l| l.id).join(", "))))
}

/// Why this session can't download now, or None when it may.
fn download_refusal() -> Option<String> {
    if let Some(why) = fa::network_refused() {
        return Some(format!(
            "{why}. The person using the Reißbrett app downloads a library once in the Icons tab; it then works here from the computer's cache"
        ));
    }
    (!downloads_allowed()).then(|| HOW_TO_ALLOW.to_string())
}

/// What to say about `lib` not being on this computer, and what to do about it from here.
fn not_installed_message(lib: &Library) -> String {
    match download_refusal() {
        Some(why) => format!("{} isn't downloaded and this session can't download it: {why}", lib.name),
        None => format!("{} isn't downloaded; call icons.download with library `{}` first", lib.name, lib.id),
    }
}

fn not_installed(cmd: &str, lib: &Library) -> EngineError {
    EngineError::Disabled(cmd.into(), not_installed_message(lib))
}

fn state_json(lib: &Library) -> Value {
    let on = installed(lib);
    let mut out = json!({
        "id": lib.id, "name": lib.name, "licence": lib.licence, "credit": lib.credit, "homepage": lib.homepage,
        "variants": lib.variants, "installed": on, "version": lib.version, "bytes": lib.size,
    });
    if on {
        out["installedVersion"] = json!(installed_version(lib));
        out["upToDate"] = json!(up_to_date(lib));
    }
    match download_state(lib) {
        Some(Download::Running { done, total }) => {
            out["state"] = json!("downloading");
            out["done"] = json!(done);
            out["total"] = json!(total);
        }
        Some(Download::Failed(error)) => {
            out["state"] = json!("failed");
            out["error"] = json!(error);
        }
        Some(Download::Installed) | None => {}
    }
    out
}

/// A source of `lib`'s archive: the network in the app, a fixed one in tests.
type Fetcher = fn(&'static Library) -> std::result::Result<Vec<u8>, String>;

/// Fetch and install `lib` into `root` and note how it went ([`download_state`]).
fn run_job(lib: &'static Library, root: &Path, get: Fetcher) {
    let done = get(lib).and_then(|tgz| install(lib, &tgz, root));
    set(lib.id, done.map_or_else(Download::Failed, |_| Download::Installed));
}

/// Start `lib`'s download (or update) on a thread of its own. Refused unless the user allowed
/// downloading and no automation roots confine the session: nothing reaches the network before.
fn start(cmd: &str, lib: &'static Library) -> Result<Value> {
    if let Some(why) = download_refusal() {
        return Err(EngineError::Disabled(cmd.into(), why));
    }
    let root = dir().ok_or_else(|| EngineError::Other("this system has no folder for app data".into()))?;
    set(lib.id, Download::Running { done: 0, total: lib.size });
    let spawned = std::thread::Builder::new().name("reissbrett-icon-download".into()).spawn(move || run_job(lib, &root, fetch));
    if let Err(e) = spawned {
        set(lib.id, Download::Failed(e.to_string()));
        return Err(EngineError::Other(format!("couldn't start the download: {e}")));
    }
    Ok(state_json(lib))
}

/// `icons.download`: download and unpack a library on a thread of its own.
fn download(_: &mut Session, p: &Value) -> Result<Value> {
    let lib = lib_param("icons.download", p)?;
    if matches!(download_state(lib), Some(Download::Running { .. })) || installed(lib) {
        return Ok(state_json(lib));
    }
    start("icons.download", lib)
}

/// `icons.update`: fetch an installed library's pinned archive again, checked like the first
/// download, and replace the copy only when it passes.
fn update(_: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.update";
    let lib = lib_param(CMD, p)?;
    if matches!(download_state(lib), Some(Download::Running { .. })) {
        return Ok(state_json(lib));
    }
    if !installed(lib) {
        return Err(bad(CMD, format!("{} isn't downloaded, so there is nothing to update; icons.download fetches it", lib.name)));
    }
    if up_to_date(lib) && !boolean(p, "force").unwrap_or(false) {
        return Ok(state_json(lib));
    }
    start(CMD, lib)
}

/// `icons.remove`: delete a library from this computer.
fn remove_cmd(_: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.remove";
    let lib = lib_param(CMD, p)?;
    let removed = remove(lib).map_err(|e| EngineError::Other(format!("{CMD}: {e}")))?;
    let note = if removed {
        "the downloaded files are deleted and Undo can't bring them back; icons already placed in documents stay as they are; icons.download fetches the library again"
    } else {
        "the library wasn't on this computer"
    };
    Ok(json!({"id": lib.id, "removed": removed, "installed": false, "undoable": false, "note": note}))
}

/// `icons.search`: icon names matching a query, in the installed libraries.
fn search_cmd(_: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.search";
    // Without a library, a variant only some libraries have searches just those.
    let libs: Vec<&'static Library> = match (p.get("library"), string(p, "variant")) {
        (Some(_), _) => vec![lib_param(CMD, p)?],
        (None, Some(v)) => LIBRARIES.iter().filter(|l| l.variants.contains(&v.as_str())).collect(),
        (None, None) => LIBRARIES.iter().collect(),
    };
    if libs.is_empty() {
        let variant = string(p, "variant").unwrap_or_default();
        return Err(bad(CMD, format!("no icon library has a variant `{variant}`")));
    }
    let missing: Vec<&'static Library> = libs.iter().copied().filter(|l| !installed(l)).collect();
    // Nothing to search in: say how to get a library instead of an empty list that looks like "no match".
    if missing.len() == libs.len() {
        return Err(not_installed(CMD, libs[0]));
    }
    let libs: Vec<&'static Library> = libs.into_iter().filter(|l| installed(l)).collect();
    let query = string(p, "query").unwrap_or_default();
    let limit = num(p, "limit").map_or(200, |n| n.clamp(1.0, 2000.0) as usize);
    let mut icons = Vec::new();
    let mut total = 0;
    for lib in libs {
        let variant = string(p, "variant").unwrap_or_else(|| lib.variants[0].to_string());
        if !lib.variants.contains(&variant.as_str()) {
            return Err(bad(CMD, format!("{} has no variant `{variant}`; it has {}", lib.name, lib.variants.join(", "))));
        }
        let names = names(lib, &variant);
        let found = search(&names, &query);
        total += found.len();
        icons.extend(found.into_iter().take(limit.saturating_sub(icons.len())).map(|n| json!({"library": lib.id, "variant": variant, "name": n})));
    }
    let mut out = json!({"icons": icons, "total": total});
    if !missing.is_empty() {
        out["notInstalled"] = json!(missing.iter().map(|l| l.id).collect::<Vec<_>>());
        out["hint"] = json!(not_installed_message(missing[0]));
    }
    Ok(out)
}

/// `icons.insert`: an icon as a frame of vector layers, centred on a point, in the frame under it.
fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.insert";
    let lib = lib_param(CMD, p)?;
    let variant = string(p, "variant").unwrap_or_else(|| lib.variants[0].to_string());
    let name = req_string(CMD, p, "name")?;
    let size = num(p, "size").unwrap_or(24.0);
    if !(1.0..=4096.0).contains(&size) {
        return Err(bad(CMD, "`size` is from 1 to 4096"));
    }
    let color = match string(p, "color") {
        Some(c) => Color::from_hex_or_name(&c).ok_or_else(|| bad(CMD, format!("`{c}` is not a colour")))?,
        None => Color::BLACK,
    };
    if !installed(lib) && lib.variants.contains(&variant.as_str()) && is_name(&name) {
        return Err(not_installed(CMD, lib));
    }
    let text = svg(lib, &variant, &name, color).map_err(|e| bad(CMD, e))?;
    let page = s.page()?;
    let center = s.ds().map(|d| (d.view.cx, d.view.cy)).unwrap_or((0.0, 0.0));
    let (x, y) = (num(p, "x").unwrap_or(center.0), num(p, "y").unwrap_or(center.1));
    let doc = s.doc_mut()?;
    // The frame (or auto layout slot) under the point, found before the icon is there to be hit.
    let slot = crate::drop::slot(doc, page, reissbrett_geom::Point::new(x, y));
    let id = reissbrett_svg::import_svg(doc, text.as_bytes(), page, 0.0, 0.0, &name).map_err(|e| bad(CMD, e.to_string()))?;
    let side = doc.get(id).map(|n| n.width.max(n.height))?;
    if side > 0.0 {
        crate::cmd::arrange::scale_node(doc, id, size / side)?;
    }
    let n = doc.get_mut(id)?;
    n.plugin_data.insert(crate::canvas::drop::ICON_DATA.into(), format!("{}/{variant}/{name}", lib.id));
    n.transform = reissbrett_geom::Affine::translate(((x - n.width / 2.0).round(), (y - n.height / 2.0).round()));
    // Reparenting keeps the icon where it is on the page. A frame that can't take it leaves it on the page.
    if slot.parent != page {
        let _ = doc.reparent(id, slot.parent, slot.index);
    }
    s.set_selection(vec![id]);
    Ok(json!({"id": id, "parent": doc_parent(s, id)}))
}

fn doc_parent(s: &Session, id: reissbrett_doc::NodeId) -> Option<reissbrett_doc::NodeId> {
    s.doc().ok().and_then(|d| d.node(id)).and_then(|n| n.parent)
}

/// The icon library commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "icons.libraries",
            "Icon libraries",
            "{}  the icon libraries (Phosphor Icons, Bootstrap Icons, Material Symbols) with their licence and credit, whether each is downloaded, which version, whether it is the one this build pins, and whether downloading is turned on → {allowed, libraries: [{id, name, licence, credit, homepage, variants, version, bytes, installed, installedVersion?, upToDate?, state?: downloading|failed, done?, total?, error?}]}",
            false,
            |_, _| Ok(json!({"allowed": downloads_allowed(), "libraries": LIBRARIES.iter().map(state_json).collect::<Vec<_>>()}))
        ),
        spec!(
            "icons.download",
            "Download icon library",
            "{library}  downloads an icon library (a pinned, checksum-verified npm archive) on a thread of its own and unpacks its SVGs into Reißbrett's icons folder. Refused, with how to allow it, while the person using the app has downloading turned off (only they turn it on, with Download in the Icons tab) and in a session confined to automation roots (which includes MCP); a library downloaded once works offline everywhere. Call again or call icons.libraries to see its progress → {id, name, installed, state?: downloading|failed, done?, total?, error?}",
            false,
            download
        ),
        spec!(
            "icons.update",
            "Update icon library",
            "{library, force? (fetch again even when the copy is the pinned one)}  fetches an installed library's pinned archive again, checks its size and sha256, and replaces the copy only when they match (the old copy stays on a failure); does nothing when the copy is already the pinned version. Needs the same permission as icons.download → {id, name, installed, upToDate, state?: downloading|failed, done?, total?, error?}",
            false,
            update
        ),
        spec!(
            "icons.remove",
            "Remove icon library",
            "{library}  deletes a downloaded icon library from this computer. Not undoable (Undo doesn't bring files back); icons already placed in documents are ordinary layers and stay → {id, removed, installed: false, undoable: false, note}",
            false,
            remove_cmd
        ),
        spec!(
            "icons.search",
            "Search icons",
            "{query? (words the name holds; empty: all), library? (default: every downloaded one), variant? (default: the library's first), limit? (default 200, at most 2000)}  icons of the downloaded libraries by name; refused, saying how to get one, when none of the libraries asked for is downloaded → {icons: [{library, variant, name}], total, notInstalled?, hint?}",
            false,
            search_cmd
        ),
        spec!(
            "icons.insert",
            "Insert icon",
            "{library, name, variant? (Phosphor: regular|thin|light|bold|fill|duotone; Bootstrap: regular|fill; Material: outlined|rounded|sharp, each also -fill), size? (px, 1–4096, default 24), color? (hex or CSS name, default black), x?, y? (its centre; default: the middle of the view)}  places a downloaded icon as a frame of vector layers on the current page, in the frame or auto layout slot under the point, and selects it → {id, parent}",
            true,
            insert
        ),
    ]
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
