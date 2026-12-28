//! Fonts in the browser (RSB-114): families of the font store downloaded on request, the user's
//! own font files, and keeping both in the browser for the next visit. The desktop does this with
//! the file system and a thread ([`super::download`], [`super::manager`]); the browser has neither.
//!
//! Everything that decides something is here and runs on every target, so it is tested natively:
//!
//! - the **consent** to download (off until the user turns it on; the choice is kept in the
//!   browser, per browser and not per account),
//! - the **download decision** and its checks: the font store's bundled index tells the files and
//!   their addresses (jsDelivr, then GitHub), and a file is used only when its size, its sha256
//!   and its being a font match the index,
//! - **uploads**: `.ttf`, `.otf` and `.woff2` are taken (WOFF2 is unpacked), nothing else, and the
//!   font's `fsType` licence flags are read and reported,
//! - **keeping** fonts: a font is loaded for this page first and written to the browser's storage
//!   after; a full storage is said in plain words and the font stays usable until the page reloads,
//! - **removing** what was kept, and **restoring** it at start.
//!
//! What touches the network and the browser's storage is behind two traits, [`FontSource`] and
//! [`FontStorage`]. `apps/reissbrett-web` implements them with `fetch` and IndexedDB; the tests use
//! in-memory fakes. A command only records what is to be done (a [`Task`]): [`WebFonts::pump`]
//! does it, a step at a time, from the page's frame loop. Nothing is requested before the user
//! allowed downloading, and nothing at start-up: the font catalog is the bundled index.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use craft_font_store::{Family, Index, is_font, sha256_hex};
use reissbrett_text::fontfile::{self, EmbeddingRights, embedding_rights, read_faces};

use super::Download;
use crate::{EngineError, Result, bad};

/// Where the browser fetches fonts from: the hosts of the font index's URLs. A page that sets a
/// `Content-Security-Policy` lists them in `connect-src` (`apps/reissbrett-server` does).
pub const FONT_HOSTS: [&str; 2] = ["https://cdn.jsdelivr.net", "https://raw.githubusercontent.com"];
/// The largest font file taken from the user. A font is kept in the browser's storage, which has a
/// quota; one file this size is already a great share of a small one.
pub const MAX_UPLOAD_BYTES: u64 = 64 << 20;
/// The file types the user can upload.
pub const UPLOAD_EXTENSIONS: [&str; 3] = ["ttf", "otf", "woff2"];

/// Why a font could not be fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The request did not get an answer (offline, blocked, a host that is down).
    Network(String),
    /// The host answered with this status.
    Status(u16),
    /// The answer is larger than the index says the file is.
    TooLarge,
}

impl FetchError {
    pub fn why(&self) -> String {
        match self {
            Self::Network(why) => format!("no answer ({why})"),
            Self::Status(code) => format!("the server answered {code}"),
            Self::TooLarge => "the answer is larger than the font index says the file is".into(),
        }
    }
}

/// Fetches a font file. The browser's implementation is `fetch` without cookies and without a
/// referrer; the tests' is a map of addresses to bytes.
pub trait FontSource {
    /// The bytes at `url`; more than `max` of them is [`FetchError::TooLarge`].
    fn fetch(&self, url: &str, max: u64) -> impl Future<Output = std::result::Result<Vec<u8>, FetchError>>;
}

/// Why the browser's storage did not keep something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// The site's quota is used up.
    Full,
    /// No storage, or it failed (a private window that keeps nothing, a blocked database).
    Unavailable(String),
}

impl StorageError {
    pub fn why(&self) -> String {
        match self {
            Self::Full => "the browser's storage for this site is full".into(),
            Self::Unavailable(why) => format!("the browser's storage failed: {why}"),
        }
    }
}

/// Where a kept font came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A family of the font store.
    Downloaded,
    /// A file the user uploaded.
    Uploaded,
}

/// A font file as the browser keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedFont {
    /// Its name in the storage, unique: `store/<source>/<family>/<file>` or `upload/<sha256 of the file>/<file>`.
    pub key: String,
    pub kind: Kind,
    /// The file's name.
    pub file: String,
    /// The file as it came: an uploaded WOFF2 stays WOFF2.
    pub bytes: Vec<u8>,
}

/// The browser's persistent storage, for the fonts and for the one setting. IndexedDB in the
/// browser; the tests' is in memory.
pub trait FontStorage {
    fn load_all(&self) -> impl Future<Output = std::result::Result<Vec<SavedFont>, StorageError>>;
    fn save(&self, font: &SavedFont) -> impl Future<Output = std::result::Result<(), StorageError>>;
    fn delete(&self, key: &str) -> impl Future<Output = std::result::Result<(), StorageError>>;
    /// Whether the user allowed downloading fonts (off when nothing was kept).
    fn consent(&self) -> impl Future<Output = bool>;
    fn set_consent(&self, allowed: bool) -> impl Future<Output = std::result::Result<(), StorageError>>;
    /// Ask to keep what is stored for good: a browser may otherwise delete it when space runs low
    /// or the site is not visited for long. Whether it will keep it.
    fn persist(&self) -> impl Future<Output = bool> {
        std::future::ready(true)
    }
}

/// One font file of a family to download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub key: String,
    pub name: String,
    /// Where to fetch it, best first.
    pub urls: Vec<String>,
    pub size: u64,
    pub sha256: String,
}

/// What is to be done, in order, by [`WebFonts::pump`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Download { family: String, files: Vec<Wanted> },
    Save(SavedFont),
    Delete(String),
    Consent(bool),
}

/// A font the browser keeps and loaded into this page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub key: String,
    pub kind: Kind,
    pub file: String,
    pub families: Vec<String>,
    /// The file's licence flags (`fsType`), when they can be read.
    pub rights: Option<EmbeddingRights>,
}

#[derive(Default)]
struct State {
    allowed: bool,
    /// Lower-case family → (spelling, download).
    jobs: BTreeMap<String, (String, Download)>,
    queue: VecDeque<Task>,
    records: Vec<Record>,
    /// What went wrong that nobody asked about. The page shows each to the person once
    /// (`announced` of them are shown), and they stay listed for commands.
    notes: Vec<String>,
    announced: usize,
    /// Fonts came in after a command returned: text measured in a fallback fits them.
    changed: bool,
    pumping: bool,
    /// The browser was asked to keep the fonts for good (once per page is enough).
    persist_asked: bool,
}

/// The browser's fonts: consent, downloads, uploads and what is kept. One per page ([`global`]);
/// the tests make their own.
#[derive(Default)]
pub struct WebFonts {
    state: Mutex<State>,
}

/// The page's fonts.
pub fn global() -> &'static WebFonts {
    static GLOBAL: OnceLock<WebFonts> = OnceLock::new();
    GLOBAL.get_or_init(WebFonts::default)
}

/// The font store's index, compiled in: no request. Read once.
pub fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| Index::bundled().unwrap_or_default())
}

/// The answer to a request to download a family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requested {
    /// It is there: the open document's text can fit it.
    Installed,
    /// A download of it is under way.
    Running { family: String, done: u64, total: u64 },
    /// A download was queued.
    Started { family: String, source: Option<String>, total: u64, files: usize },
}

/// An upload that was taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uploaded {
    pub file: String,
    pub families: Vec<String>,
    pub rights: Option<EmbeddingRights>,
    /// The same file was uploaded before: nothing changed.
    pub unchanged: bool,
}

/// What [`WebFonts::remove`] took away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub families: Vec<String>,
    pub files: usize,
}

fn store_key(family: &Family, file: &craft_font_store::FontFile) -> String {
    format!("store/{}/{}/{}", family.source, family.family, file.file_name())
}

/// The licence flags of the strictest face of `bytes` (a TrueType or OpenType file).
fn rights_of(bytes: &[u8]) -> Option<EmbeddingRights> {
    read_faces(bytes).iter().filter_map(|f| embedding_rights(bytes, f.index)).reduce(EmbeddingRights::strictest)
}

fn unique(families: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in families {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&f)) {
            out.push(f);
        }
    }
    out
}

/// The note for a browser that keeps fonts only as long as it has room.
const NOT_PERSISTENT: &str = "The fonts are kept in this browser, but it may delete them when its storage runs low or after a long time without a visit. Then download or add them again.";

/// The note for a font the browser could not keep.
fn not_kept(file: &str, why: &StorageError) -> String {
    match why {
        StorageError::Full => format!(
            "{file}: the browser's storage for this site is full, so the font was not kept. It works until you reload this page. Remove fonts you no longer need (Text ▸ Fonts ▸ Installed) or free space for this site, then add it again."
        ),
        StorageError::Unavailable(why) => format!("{file}: the browser would not keep the font ({why}). It works until you reload this page."),
    }
}

/// Fetches one file, trying its addresses in order, and checks it against the index: its size, its
/// sha256, and that it is a font. The last reason, when none works.
async fn fetch_checked<S: FontSource>(source: &S, want: &Wanted) -> std::result::Result<Vec<u8>, String> {
    let mut last = format!("{} has no address to fetch it from", want.name);
    for url in &want.urls {
        match source.fetch(url, want.size).await {
            Ok(bytes) => match check(want, &bytes) {
                Ok(()) => return Ok(bytes),
                Err(why) => last = format!("{}: {why}", want.name),
            },
            Err(e) => last = format!("{}: {}", want.name, e.why()),
        }
    }
    Err(last)
}

fn check(want: &Wanted, bytes: &[u8]) -> std::result::Result<(), String> {
    if bytes.len() as u64 != want.size {
        return Err(format!("the file is {} bytes, the font index says {}", bytes.len(), want.size));
    }
    if sha256_hex(bytes) != want.sha256 {
        return Err("the file does not match the font index (its checksum differs), so it was not used".into());
    }
    if !is_font(bytes) {
        return Err("the file is not a font, or a damaged one".into());
    }
    Ok(())
}

impl WebFonts {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, text: String) {
        let mut st = self.lock();
        if !st.notes.contains(&text) {
            st.notes.push(text);
        }
    }

    fn set_job(&self, key: &str, state: Download) {
        if let Some(job) = self.lock().jobs.get_mut(key) {
            job.1 = state;
        }
    }

    /// Whether the user allowed downloading fonts.
    pub fn downloads_allowed(&self) -> bool {
        self.lock().allowed
    }

    /// The user allowed downloading fonts. Only the app's own interface calls this (a click in the
    /// Fonts or Missing fonts window), never a command: agents can't turn it on. The browser keeps the
    /// choice.
    pub fn allow_downloads(&self) {
        let mut st = self.lock();
        if !st.allowed {
            st.allowed = true;
            st.queue.push_back(Task::Consent(true));
        }
    }

    /// The user took the permission back (Preferences ▸ Privacy): downloading fonts is off, and the
    /// browser keeps that choice. Fonts already kept stay. Not a command.
    pub fn disallow_downloads(&self) {
        let mut st = self.lock();
        if st.allowed {
            st.allowed = false;
            st.queue.push_back(Task::Consent(false));
        }
    }

    /// This page's downloads: (family, state).
    pub fn downloads(&self) -> Vec<(String, Download)> {
        self.lock().jobs.values().cloned().collect()
    }

    /// The fonts the browser keeps, as loaded into this page.
    pub fn records(&self) -> Vec<Record> {
        self.lock().records.clone()
    }

    /// What went wrong that nobody asked about so far (fonts that were not kept, a damaged one),
    /// also what the page showed already: a command reads it later and still finds it.
    pub fn notes(&self) -> Vec<String> {
        self.lock().notes.clone()
    }

    /// The [`notes`](Self::notes) the page did not show yet, once each: the page tells the person,
    /// and the notes stay listed in [`notes`](Self::notes).
    pub fn take_notes(&self) -> Vec<String> {
        let mut st = self.lock();
        let fresh = st.notes[st.announced..].to_vec();
        st.announced = st.notes.len();
        fresh
    }

    /// Fonts came in after the last call that had to be fitted by the text (a download finished, the
    /// kept fonts were restored).
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut self.lock().changed)
    }

    /// Something waits for [`pump`](Self::pump).
    pub fn has_pending(&self) -> bool {
        let st = self.lock();
        !st.pumping && !st.queue.is_empty()
    }

    /// The tasks waiting, for the tests.
    pub fn queued(&self) -> Vec<Task> {
        self.lock().queue.iter().cloned().collect()
    }

    /// Ask to download `family` of `index`: queued, not started. Refused while downloading is off
    /// (nothing is requested then), and for a family the index does not have.
    pub fn request_download(&self, index: &Index, family: &str) -> Result<Requested> {
        const CMD: &str = "font.download";
        let family = family.trim();
        let key = family.to_lowercase();
        let job = self.lock().jobs.get(&key).map(|(_, d)| d.clone());
        match job {
            Some(Download::Running { done, total }) => return Ok(Requested::Running { family: family.to_string(), done, total }),
            Some(Download::Installed) => {
                self.lock().jobs.remove(&key);
                return Ok(Requested::Installed);
            }
            _ => {}
        }
        if reissbrett_text::has_family(family) {
            self.lock().jobs.remove(&key);
            return Ok(Requested::Installed);
        }
        let found = index.family(family).ok_or_else(|| bad(CMD, format!("{family} is not in the font store's index")))?;
        let mut st = self.lock();
        if !st.allowed {
            let why =
                "downloading fonts is turned off; the user turns it on in Text ▸ Fonts or Text ▸ Missing fonts (the choice is kept in this browser)";
            return Err(EngineError::Disabled(CMD.into(), why.into()));
        }
        let files: Vec<Wanted> = found
            .files
            .iter()
            .map(|f| Wanted {
                key: store_key(found, f),
                name: f.file_name().to_string(),
                urls: index.file_urls(found, f),
                size: f.size,
                sha256: f.sha256.clone(),
            })
            .collect();
        let total = found.size();
        st.jobs.insert(key, (found.family.clone(), Download::Running { done: 0, total }));
        st.queue.push_back(Task::Download { family: found.family.clone(), files: files.clone() });
        let source = index.source_of(found).map(|s| s.name.clone());
        Ok(Requested::Started { family: found.family.clone(), source, total, files: files.len() })
    }

    /// Take a font file the user gave: check it, load it into this page and queue keeping it.
    /// `name` is the file's name; the type is told by the name (`.ttf`, `.otf`, `.woff2`) and by the
    /// file itself, and both have to agree with a font.
    pub fn add_upload(&self, name: &str, bytes: Vec<u8>) -> Result<Uploaded> {
        const CMD: &str = "font.add";
        let file = name.rsplit(['/', '\\']).next().unwrap_or(name).trim().to_string();
        let ext = file.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        if file.is_empty() || file.starts_with('.') || !UPLOAD_EXTENSIONS.contains(&ext.as_str()) {
            let why = if ext == "woff" { fontfile::UnpackError::Woff1.why() } else { "only .ttf, .otf and .woff2 files are taken" };
            let named = if file.is_empty() { "the file" } else { file.as_str() };
            return Err(bad(CMD, format!("{named}: {why}")));
        }
        if bytes.is_empty() || bytes.len() as u64 > MAX_UPLOAD_BYTES {
            let mb = MAX_UPLOAD_BYTES >> 20;
            return Err(bad(CMD, format!("{file}: a font file is taken from 1 byte up to {mb} MB, this one is {} bytes", bytes.len())));
        }
        // The content is part of the key: another font under a name taken before is a new font.
        let key = format!("upload/{}/{file}", sha256_hex(&bytes));
        let known = self.lock().records.iter().find(|r| r.key == key).cloned();
        if let Some(r) = known {
            return Ok(Uploaded { file, families: r.families, rights: r.rights, unchanged: true });
        }
        let sfnt = fontfile::unpack(&bytes).map_err(|e| bad(CMD, format!("{file}: {}", e.why())))?;
        if read_faces(&sfnt).is_empty() {
            return Err(bad(CMD, format!("{file}: not a usable font file")));
        }
        let rights = rights_of(&sfnt);
        let families = unique(reissbrett_text::load_font_bytes(sfnt));
        if families.is_empty() {
            return Err(bad(CMD, format!("{file}: not a usable font file")));
        }
        let mut st = self.lock();
        st.records.push(Record { key: key.clone(), kind: Kind::Uploaded, file: file.clone(), families: families.clone(), rights });
        st.queue.push_back(Task::Save(SavedFont { key, kind: Kind::Uploaded, file: file.clone(), bytes }));
        Ok(Uploaded { file, families, rights, unchanged: false })
    }

    /// Remove the fonts this browser keeps for `family` (downloaded or uploaded): they leave this
    /// page and the browser's storage, and so does every other family in the same files. Fonts that
    /// are built in or that the browser names itself are not this page's to remove.
    pub fn remove(&self, family: &str) -> Result<Removed> {
        const CMD: &str = "font.remove";
        let family = family.trim();
        let mut st = self.lock();
        let (hit, keep): (Vec<Record>, Vec<Record>) =
            std::mem::take(&mut st.records).into_iter().partition(|r| r.families.iter().any(|f| f.eq_ignore_ascii_case(family)));
        st.records = keep;
        if hit.is_empty() {
            drop(st);
            return Err(if reissbrett_text::has_family(family) {
                bad(CMD, format!("{family} is built in or a font of this computer: only fonts downloaded or uploaded here are removed"))
            } else {
                bad(CMD, format!("{family} isn't installed"))
            });
        }
        let families = unique(hit.iter().flat_map(|r| r.families.clone()).collect());
        for r in &hit {
            st.queue.push_back(Task::Delete(r.key.clone()));
        }
        for f in &families {
            st.jobs.remove(&f.to_lowercase());
        }
        drop(st);
        for f in &families {
            reissbrett_text::forget_loaded_family(f);
        }
        Ok(Removed { families, files: hit.len() })
    }

    /// Do what is queued, one task at a time, until nothing is left. At most one pump runs at a
    /// time (a second call returns at once). The page calls it from its frame loop while
    /// [`has_pending`](Self::has_pending).
    pub async fn pump<S: FontSource, T: FontStorage>(&self, source: &S, storage: &T) {
        {
            let mut st = self.lock();
            if st.pumping {
                return;
            }
            st.pumping = true;
        }
        loop {
            let Some(task) = self.lock().queue.pop_front() else { break };
            self.run(task, source, storage).await;
        }
        self.lock().pumping = false;
    }

    async fn run<S: FontSource, T: FontStorage>(&self, task: Task, source: &S, storage: &T) {
        match task {
            Task::Download { family, files } => self.download(&family, &files, source, storage).await,
            Task::Save(font) => self.keep(&font, storage).await,
            Task::Delete(key) => {
                if let Err(e) = storage.delete(&key).await {
                    self.note(format!("{key} could not be deleted from the browser's storage ({}): it comes back after a reload.", e.why()));
                }
            }
            Task::Consent(allowed) => {
                if let Err(e) = storage.set_consent(allowed).await {
                    self.note(format!(
                        "The choice to allow downloading fonts could not be kept in this browser ({}): you are asked again after a reload.",
                        e.why()
                    ));
                }
            }
        }
    }

    /// Write `font` to the browser's storage and ask, the first time, to keep it for good. What the
    /// browser doesn't promise is said.
    async fn keep<T: FontStorage>(&self, font: &SavedFont, storage: &T) {
        if let Err(e) = storage.save(font).await {
            return self.note(not_kept(&font.file, &e));
        }
        let asked = std::mem::replace(&mut self.lock().persist_asked, true);
        if !asked && !storage.persist().await {
            self.note(NOT_PERSISTENT.into());
        }
    }

    /// Fetch and check every file of `family`; only when all of them are right, load them into the
    /// page and keep them. A family is never half there.
    async fn download<S: FontSource, T: FontStorage>(&self, family: &str, files: &[Wanted], source: &S, storage: &T) {
        let key = family.to_lowercase();
        let total: u64 = files.iter().map(|f| f.size).sum();
        let mut got: Vec<(&Wanted, Vec<u8>)> = Vec::new();
        for want in files {
            match fetch_checked(source, want).await {
                Ok(bytes) => {
                    got.push((want, bytes));
                    let done: u64 = got.iter().map(|(w, _)| w.size).sum();
                    self.set_job(&key, Download::Running { done, total });
                }
                Err(why) => {
                    self.set_job(&key, Download::Failed(format!("Couldn't download {family}: {why}. Nothing was changed.")));
                    return;
                }
            }
        }
        for (want, bytes) in got {
            let rights = rights_of(&bytes);
            let families = unique(reissbrett_text::load_font_bytes(bytes.clone()));
            let font = SavedFont { key: want.key.clone(), kind: Kind::Downloaded, file: want.name.clone(), bytes };
            {
                let mut st = self.lock();
                st.records.retain(|r| r.key != font.key);
                st.records.push(Record { key: font.key.clone(), kind: font.kind, file: font.file.clone(), families, rights });
            }
            self.keep(&font, storage).await;
        }
        let mut st = self.lock();
        st.changed = true;
        if let Some(job) = st.jobs.get_mut(&key) {
            job.1 = Download::Installed;
        }
    }

    /// At start: the user's choice about downloading and the fonts the browser kept, loaded into the
    /// page. The families that came in. A kept file that cannot be read is dropped and said.
    pub async fn restore<T: FontStorage>(&self, storage: &T) -> Vec<String> {
        if storage.consent().await {
            self.lock().allowed = true;
        }
        let saved = match storage.load_all().await {
            Ok(saved) => saved,
            Err(e) => {
                self.note(format!("The fonts kept in this browser could not be read ({}).", e.why()));
                return Vec::new();
            }
        };
        let mut families = Vec::new();
        for font in saved {
            match self.load_kept(&font) {
                Some(f) => families.extend(f),
                None => {
                    self.note(format!("{} was kept in this browser but cannot be read, so it was deleted.", font.file));
                    self.lock().queue.push_back(Task::Delete(font.key));
                }
            }
        }
        if !families.is_empty() {
            self.lock().changed = true;
        }
        unique(families)
    }

    fn load_kept(&self, font: &SavedFont) -> Option<Vec<String>> {
        let sfnt = fontfile::unpack(&font.bytes).ok()?;
        let rights = rights_of(&sfnt);
        let families = unique(reissbrett_text::load_font_bytes(sfnt));
        if families.is_empty() {
            return None;
        }
        let mut st = self.lock();
        st.records.retain(|r| r.key != font.key);
        st.records.push(Record { key: font.key.clone(), kind: font.kind, file: font.file.clone(), families: families.clone(), rights });
        Some(families)
    }
}

/// The families of `records`, lower-cased, for a lookup.
pub fn kept_families(records: &[Record]) -> BTreeSet<String> {
    records.iter().flat_map(|r| r.families.iter().map(|f| f.to_lowercase())).collect()
}

#[cfg(test)]
#[path = "web_tests.rs"]
mod tests;
