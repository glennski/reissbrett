//! The browser's font logic against an in-memory network and an in-memory storage: what is
//! decided here is decided the same in the browser, where only the two traits differ. Every test
//! uses families of its own, because the font database is shared by the whole test process.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::task::{Context, Poll, Waker};

use craft_font_store::{Index, sha256_hex};
use serde_json::json;

use super::*;
use crate::text_behaviour_tests::synthetic_mono_font;

/// Runs a future whose fakes never wait.
fn block_on<F: Future>(f: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut f = std::pin::pin!(f);
    for _ in 0..1000 {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
    panic!("a fake waited");
}

/// A network that has the bytes of some addresses and counts the requests.
#[derive(Default)]
struct FakeSource {
    files: BTreeMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl FontSource for FakeSource {
    async fn fetch(&self, url: &str, max: u64) -> std::result::Result<Vec<u8>, FetchError> {
        self.asked.borrow_mut().push(url.to_string());
        match self.files.get(url) {
            Some(bytes) if bytes.len() as u64 > max => Err(FetchError::TooLarge),
            Some(bytes) => Ok(bytes.clone()),
            None => Err(FetchError::Status(404)),
        }
    }
}

/// A browser storage with a quota.
#[derive(Default)]
struct FakeStorage {
    kept: RefCell<BTreeMap<String, SavedFont>>,
    consent: Cell<bool>,
    /// The most bytes it keeps (none: no limit).
    quota: Cell<Option<usize>>,
    broken: Cell<bool>,
    /// The browser won't promise to keep what is stored; how often it was asked.
    no_promise: Cell<bool>,
    asked_to_persist: Cell<usize>,
}

impl FontStorage for FakeStorage {
    async fn persist(&self) -> bool {
        self.asked_to_persist.set(self.asked_to_persist.get() + 1);
        !self.no_promise.get()
    }

    async fn load_all(&self) -> std::result::Result<Vec<SavedFont>, StorageError> {
        if self.broken.get() {
            return Err(StorageError::Unavailable("no database".into()));
        }
        Ok(self.kept.borrow().values().cloned().collect())
    }

    async fn save(&self, font: &SavedFont) -> std::result::Result<(), StorageError> {
        let used: usize = self.kept.borrow().values().map(|f| f.bytes.len()).sum();
        if self.quota.get().is_some_and(|q| used + font.bytes.len() > q) {
            return Err(StorageError::Full);
        }
        self.kept.borrow_mut().insert(font.key.clone(), font.clone());
        Ok(())
    }

    async fn delete(&self, key: &str) -> std::result::Result<(), StorageError> {
        self.kept.borrow_mut().remove(key);
        Ok(())
    }

    async fn consent(&self) -> bool {
        self.consent.get()
    }

    async fn set_consent(&self, allowed: bool) -> std::result::Result<(), StorageError> {
        self.consent.set(allowed);
        Ok(())
    }
}

/// An index of one family of one file, the file's bytes, and its addresses.
struct Fixture {
    index: Index,
    bytes: Vec<u8>,
    urls: Vec<String>,
}

fn fixture(family: &str) -> Fixture {
    let bytes = synthetic_mono_font(family);
    let squashed = family.replace(' ', "");
    let path = format!("ofl/{}/{squashed}-Regular.ttf", squashed.to_lowercase());
    let commit = "45e3d5269e4a17d823f6d84470bc084dc5ae46f6";
    let json = json!({
        "schema": 1, "version": "1.0", "source": "google/fonts", "commit": commit,
        "base_url": format!("https://cdn.jsdelivr.net/gh/google/fonts@{commit}/"),
        "fallback_base_url": format!("https://raw.githubusercontent.com/google/fonts/{commit}/"),
        "languages": [{"id": "en_Latn", "name": "English", "autonym": "English", "script": "Latn", "population": 1, "historical": false}],
        "scripts": [{"id": "Latn", "name": "Latin"}],
        "families": [{
            "family": family, "license": "OFL", "license_path": null, "languages": [0], "scripts": ["Latn"],
            "files": [{
                "path": path, "size": bytes.len(), "sha256": sha256_hex(&bytes), "style": "normal", "weight": 400, "axes": [],
                "postscript": [format!("{squashed}-Regular")],
            }],
        }],
    });
    let index = Index::from_json(json.to_string().as_bytes()).unwrap();
    let found = index.family(family).unwrap();
    let urls = index.file_urls(found, &found.files[0]);
    Fixture { index, bytes, urls }
}

/// A network that serves the fixture's file at its first address.
fn network(f: &Fixture) -> FakeSource {
    FakeSource { files: BTreeMap::from([(f.urls[0].clone(), f.bytes.clone())]), ..FakeSource::default() }
}

fn state_of(web: &WebFonts, family: &str) -> Option<Download> {
    web.downloads().into_iter().find(|(f, _)| f.eq_ignore_ascii_case(family)).map(|(_, d)| d)
}

/// `bytes` with an OS/2 table whose `fsType` is `fs_type`, tables in the order a font has them.
fn with_fs_type(bytes: &[u8], fs_type: u16) -> Vec<u8> {
    let be32 = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
    let count = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    let mut tables: Vec<([u8; 4], Vec<u8>)> = (0..count)
        .map(|i| {
            let entry = 12 + 16 * i;
            let (offset, len) = (be32(entry + 8), be32(entry + 12));
            ([bytes[entry], bytes[entry + 1], bytes[entry + 2], bytes[entry + 3]], bytes[offset..offset + len].to_vec())
        })
        .collect();
    let mut os2 = vec![0u8; 96];
    os2[0..2].copy_from_slice(&4u16.to_be_bytes());
    os2[8..10].copy_from_slice(&fs_type.to_be_bytes());
    tables.push((*b"OS/2", os2));
    tables.sort_by_key(|(tag, _)| *tag);
    let mut font = 0x0001_0000u32.to_be_bytes().to_vec();
    for x in [tables.len() as u16, 128, 3, (tables.len() * 16 - 128) as u16] {
        font.extend_from_slice(&x.to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        font.extend_from_slice(tag);
        font.extend_from_slice(&0u32.to_be_bytes());
        font.extend_from_slice(&(offset as u32).to_be_bytes());
        font.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        font.extend_from_slice(data);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    font
}

#[test]
fn nothing_is_requested_until_the_user_allowed_downloading() {
    let family = "Rsb114 Needs Consent";
    let f = fixture(family);
    let web = WebFonts::default();
    let source = network(&f);
    let storage = FakeStorage::default();
    assert!(!web.downloads_allowed(), "off until the user turns it on");

    let refused = web.request_download(&f.index, family).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(cmd, why) if cmd == "font.download" && why.contains("turned off")), "{refused}");
    assert!(web.queued().is_empty() && state_of(&web, family).is_none(), "nothing is queued for a refused download");
    block_on(web.pump(&source, &storage));
    assert!(source.asked.borrow().is_empty(), "no request without consent");

    let unknown = web.request_download(&f.index, "Rsb114 Not A Store Font").unwrap_err();
    assert!(unknown.to_string().contains("not in the font store's index"), "{unknown}");
}

#[test]
fn allowing_downloads_is_kept_in_the_browser() {
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    web.allow_downloads();
    assert!(web.downloads_allowed());
    assert!(!storage.consent.get(), "kept when the page does its queued work, not before");
    block_on(web.pump(&FakeSource::default(), &storage));
    assert!(storage.consent.get(), "the choice is in the browser's storage");

    // The next page start: the choice is back, and so is nothing else.
    let next = WebFonts::default();
    assert!(!next.downloads_allowed());
    block_on(next.restore(&storage));
    assert!(next.downloads_allowed());
}

#[test]
fn taking_downloads_back_is_kept_in_the_browser_and_stops_new_downloads() {
    let f = fixture("Rsb131 Revoked");
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    web.allow_downloads();
    block_on(web.pump(&FakeSource::default(), &storage));
    assert!(storage.consent.get());

    web.disallow_downloads();
    assert!(!web.downloads_allowed());
    assert!(web.request_download(&f.index, "Rsb131 Revoked").is_err(), "nothing starts while it is off");
    block_on(web.pump(&FakeSource::default(), &storage));
    assert!(!storage.consent.get(), "the browser keeps the choice for the next visit");
}

#[test]
fn a_downloaded_family_is_checked_loaded_and_kept() {
    let family = "Rsb114 Download Kept";
    let f = fixture(family);
    let web = WebFonts::default();
    let (source, storage) = (network(&f), FakeStorage::default());
    web.allow_downloads();

    let started = web.request_download(&f.index, family).unwrap();
    assert!(matches!(&started, Requested::Started { total, files: 1, .. } if *total == f.bytes.len() as u64), "{started:?}");
    assert!(matches!(state_of(&web, family), Some(Download::Running { done: 0, .. })));
    assert!(matches!(web.request_download(&f.index, family).unwrap(), Requested::Running { .. }), "no second download");
    assert!(web.has_pending());

    block_on(web.pump(&source, &storage));
    assert_eq!(state_of(&web, family), Some(Download::Installed));
    assert!(reissbrett_text::has_family(family), "the text can use it now");
    assert_eq!(storage.kept.borrow().len(), 1, "and the browser keeps it");
    assert!(web.take_changed() && !web.take_changed(), "the open document is told once");
    assert!(web.take_notes().is_empty());
    assert!(!web.has_pending());
    // Asking again fits the text, it does not download again.
    assert_eq!(web.request_download(&f.index, family).unwrap(), Requested::Installed);
    assert_eq!(source.asked.borrow().len(), 1);
}

#[test]
fn a_file_that_differs_from_the_index_is_never_used() {
    let family = "Rsb114 Tampered";
    let f = fixture(family);
    let mut tampered = f.bytes.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert_eq!(tampered.len(), f.bytes.len(), "the same size: only the checksum tells");

    let web = WebFonts::default();
    let storage = FakeStorage::default();
    web.allow_downloads();
    web.request_download(&f.index, family).unwrap();
    // The first address serves a changed file, the second the right one: the second is used.
    let source =
        FakeSource { files: BTreeMap::from([(f.urls[0].clone(), tampered.clone()), (f.urls[1].clone(), f.bytes.clone())]), ..FakeSource::default() };
    block_on(web.pump(&source, &storage));
    assert_eq!(state_of(&web, family), Some(Download::Installed));
    assert_eq!(source.asked.borrow().len(), 2, "the second address was tried after the first one failed its check");

    // Both addresses serve the changed file, or a short one: nothing is loaded or kept.
    for (name, served) in [("Rsb114 Tampered Both", tampered), ("Rsb114 Short File", f.bytes[..f.bytes.len() / 2].to_vec())] {
        let g = fixture(name);
        web.request_download(&g.index, name).unwrap();
        let bad = FakeSource { files: g.urls.iter().map(|u| (u.clone(), served.clone())).collect(), ..FakeSource::default() };
        let kept_before = storage.kept.borrow().len();
        block_on(web.pump(&bad, &storage));
        let Some(Download::Failed(why)) = state_of(&web, name) else { panic!("{name} should have failed") };
        assert!(why.contains("Nothing was changed"), "{why}");
        assert!(!reissbrett_text::has_family(name), "{name} is not there");
        assert_eq!(storage.kept.borrow().len(), kept_before, "and nothing was kept");
    }
}

#[test]
fn an_address_that_cannot_be_reached_fails_with_a_reason_and_can_be_tried_again() {
    let family = "Rsb114 Offline";
    let f = fixture(family);
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    web.allow_downloads();
    web.request_download(&f.index, family).unwrap();
    block_on(web.pump(&FakeSource::default(), &storage));
    let Some(Download::Failed(why)) = state_of(&web, family) else { panic!("it should have failed") };
    assert!(why.contains("404"), "the reason is said: {why}");
    assert!(!reissbrett_text::has_family(family));

    // Back online: the same request downloads it.
    assert!(matches!(web.request_download(&f.index, family).unwrap(), Requested::Started { .. }));
    block_on(web.pump(&network(&f), &storage));
    assert_eq!(state_of(&web, family), Some(Download::Installed));
}

#[test]
fn a_full_storage_is_said_and_the_font_still_works_until_the_page_reloads() {
    let family = "Rsb114 Quota";
    let f = fixture(family);
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    storage.quota.set(Some(10));
    web.allow_downloads();
    web.request_download(&f.index, family).unwrap();
    block_on(web.pump(&network(&f), &storage));
    assert_eq!(state_of(&web, family), Some(Download::Installed), "the font is usable");
    assert!(storage.kept.borrow().is_empty(), "but not kept");
    let notes = web.take_notes();
    assert!(notes.len() == 1 && notes[0].contains("full") && notes[0].contains("reload"), "said in plain words: {notes:?}");
    assert!(web.take_notes().is_empty(), "once");
    assert_eq!(web.notes(), notes, "and a command still finds it after the page showed it");
}

#[test]
fn an_upload_is_taken_by_what_it_is() {
    let web = WebFonts::default();
    let font = synthetic_mono_font("Rsb114 Upload Kinds");
    for (name, bytes, why) in [
        ("notes.txt", font.clone(), ".ttf, .otf and .woff2"),
        ("font.woff", font.clone(), "WOFF 1"),
        ("font", font.clone(), ".ttf, .otf and .woff2"),
        (".hidden.ttf", font.clone(), ".ttf, .otf and .woff2"),
        ("empty.ttf", Vec::new(), "1 byte"),
        ("junk.ttf", b"%PDF-1.7 not a font".to_vec(), "not a font file"),
        ("damaged.woff2", b"wOF2 not a woff2".to_vec(), "damaged"),
    ] {
        let refused = web.add_upload(name, bytes).unwrap_err().to_string();
        assert!(refused.contains(why), "{name}: {refused}");
    }
    assert!(web.queued().is_empty() && web.records().is_empty(), "a refused upload changes nothing");

    let up = web.add_upload("C:\\fonts\\Kinds.TTF", font.clone()).unwrap();
    assert_eq!((up.file.as_str(), up.families.as_slice(), up.unchanged), ("Kinds.TTF", ["Rsb114 Upload Kinds".to_string()].as_slice(), false));
    assert!(reissbrett_text::has_family("Rsb114 Upload Kinds"), "usable at once");
    assert!(matches!(web.queued().as_slice(), [Task::Save(s)] if s.kind == Kind::Uploaded && s.bytes == font));
    // The same file again: nothing new to keep.
    let again = web.add_upload("Kinds.TTF", font).unwrap();
    assert!(again.unchanged);
    assert_eq!(web.queued().len(), 1);
}

#[test]
fn another_font_under_a_name_taken_before_is_a_new_font() {
    let web = WebFonts::default();
    let first = web.add_upload("Regular.ttf", synthetic_mono_font("Rsb114 Same Name A")).unwrap();
    let second = web.add_upload("Regular.ttf", synthetic_mono_font("Rsb114 Same Name B")).unwrap();
    assert!(!first.unchanged && !second.unchanged, "the content tells, not the name");
    assert_eq!(second.families, ["Rsb114 Same Name B"]);
    assert!(reissbrett_text::has_family("Rsb114 Same Name B"), "loaded");
    assert_eq!(web.records().len(), 2);
    assert_eq!(web.queued().len(), 2, "and kept next to the first");
}

#[test]
fn an_uploads_licence_flags_are_read() {
    let web = WebFonts::default();
    let plain = synthetic_mono_font("Rsb114 Licence Plain");
    let rights = web.add_upload("plain.ttf", plain.clone()).unwrap().rights.unwrap();
    assert_eq!(rights.embedding, fontfile::Embedding::Unflagged, "a file with no OS/2 table says nothing against embedding");

    let restricted = web.add_upload("restricted.ttf", with_fs_type(&synthetic_mono_font("Rsb114 Licence Restricted"), 0x0002)).unwrap();
    let rights = restricted.rights.unwrap();
    assert_eq!((rights.embedding, rights.fs_type), (fontfile::Embedding::Restricted, Some(2)));
    let open = web.add_upload("open.ttf", with_fs_type(&synthetic_mono_font("Rsb114 Licence Open"), 0)).unwrap();
    assert_eq!(open.rights.unwrap().embedding, fontfile::Embedding::Allowed);
}

#[test]
fn removing_a_family_takes_it_from_the_page_and_the_storage() {
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    let font = synthetic_mono_font("Rsb114 Removable");
    web.add_upload("removable.otf", font).unwrap();
    block_on(web.pump(&FakeSource::default(), &storage));
    assert_eq!(storage.kept.borrow().len(), 1);
    assert!(reissbrett_text::has_family("Rsb114 Removable"));

    let r = web.remove("rsb114 removable").unwrap();
    assert_eq!((r.families.as_slice(), r.files), (["Rsb114 Removable".to_string()].as_slice(), 1));
    assert!(!reissbrett_text::has_family("Rsb114 Removable"), "gone from the page");
    assert!(web.records().is_empty());
    block_on(web.pump(&FakeSource::default(), &storage));
    assert!(storage.kept.borrow().is_empty(), "gone from the browser's storage");

    assert!(web.remove("Rsb114 Removable").is_err(), "nothing left to remove");
    assert!(web.remove("Rsb114 Never Heard Of").unwrap_err().to_string().contains("isn't installed"));
}

#[test]
fn a_removed_download_can_be_downloaded_again() {
    let family = "Rsb114 Download Twice";
    let f = fixture(family);
    let web = WebFonts::default();
    let storage = FakeStorage::default();
    web.allow_downloads();
    web.request_download(&f.index, family).unwrap();
    block_on(web.pump(&network(&f), &storage));
    web.remove(family).unwrap();
    assert!(state_of(&web, family).is_none(), "the finished download is forgotten with the font");
    assert!(matches!(web.request_download(&f.index, family).unwrap(), Requested::Started { .. }));
}

#[test]
fn kept_fonts_come_back_at_the_next_start_and_a_damaged_one_is_dropped() {
    let storage = FakeStorage::default();
    let first = WebFonts::default();
    first.add_upload("kept.ttf", synthetic_mono_font("Rsb114 Restored")).unwrap();
    block_on(first.pump(&FakeSource::default(), &storage));
    storage.kept.borrow_mut().insert(
        "upload/damaged.ttf".into(),
        SavedFont { key: "upload/damaged.ttf".into(), kind: Kind::Uploaded, file: "damaged.ttf".into(), bytes: b"not a font".to_vec() },
    );

    let next = WebFonts::default();
    let families = block_on(next.restore(&storage));
    assert_eq!(families, ["Rsb114 Restored"]);
    assert_eq!(next.records().len(), 1, "only the readable one is listed");
    assert!(next.take_changed(), "text fitted in a fallback is fitted again");
    let notes = next.take_notes();
    assert!(notes.len() == 1 && notes[0].contains("damaged.ttf"), "{notes:?}");
    block_on(next.pump(&FakeSource::default(), &storage));
    assert!(!storage.kept.borrow().contains_key("upload/damaged.ttf"), "it is not read, and not said, again");

    // A storage that fails to open loses nothing: the fonts that were loaded stay, and it is said.
    let broken = FakeStorage::default();
    broken.broken.set(true);
    let page = WebFonts::default();
    assert!(block_on(page.restore(&broken)).is_empty());
    assert!(page.take_notes().iter().any(|n| n.contains("could not be read")));
}

#[test]
fn the_font_hosts_cover_every_address_of_the_bundled_index() {
    let index = index();
    let mut checked = 0;
    for family in index.families().iter().step_by(97).take(40) {
        for file in &family.files {
            for url in index.file_urls(family, file) {
                assert!(FONT_HOSTS.iter().any(|h| url.starts_with(&format!("{h}/"))), "{url} is not on a listed font host");
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "the bundled index lists files");
}

/// The browser is asked once to keep the fonts for good; what it refuses is said, once, and the
/// fonts are kept all the same.
#[test]
fn the_browser_is_asked_to_keep_fonts_and_a_refusal_is_said() {
    let storage = FakeStorage::default();
    storage.no_promise.set(true);
    let web = WebFonts::default();
    web.add_upload("one.ttf", synthetic_mono_font("Rsb68 One")).unwrap();
    web.add_upload("two.ttf", synthetic_mono_font("Rsb68 Two")).unwrap();
    block_on(web.pump(&FakeSource::default(), &storage));
    assert_eq!(storage.kept.borrow().len(), 2);
    assert_eq!(storage.asked_to_persist.get(), 1);
    let notes = web.take_notes();
    assert!(notes.len() == 1 && notes[0].contains("may delete them"), "{notes:?}");

    let granted = FakeStorage::default();
    let web = WebFonts::default();
    web.add_upload("three.ttf", synthetic_mono_font("Rsb68 Three")).unwrap();
    block_on(web.pump(&FakeSource::default(), &granted));
    assert!(granted.asked_to_persist.get() == 1 && web.take_notes().is_empty());
}
