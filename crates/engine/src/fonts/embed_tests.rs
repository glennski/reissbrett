//! Embedding font files in the document (RSB-113, point 6): embed, save, reopen on a machine
//! without the font, a font whose licence forbids it, exports that cannot carry it.
//!
//! The fonts are small synthetic TrueType files with a family name of their own, so a test never
//! depends on what the machine has installed.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use reissbrett_doc::{Document, EmbeddedFont, EmbeddedFonts, NodeKind};

use crate::params::id_of;
use serde_json::{Value, json};

use super::*;

fn synthetic_font(family: &str, fs_type: Option<u16>) -> Vec<u8> {
    reissbrett_text::synthetic::font(family, fs_type)
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A family name no other test or machine has.
fn unique(prefix: &str) -> String {
    format!("Reissbrett {prefix} {} {}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A scratch file path for one test, removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new(ext: &str) -> Self {
        Self(std::env::temp_dir().join(format!("reissbrett-embed-{}-{}.{ext}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// Install `family` as a session font with licence flags `fs_type`, as `text.loadFont` does.
fn install(family: &str, fs_type: Option<u16>) {
    assert_eq!(reissbrett_text::load_font_bytes(synthetic_font(family, fs_type)), vec![family.to_string()]);
}

#[test]
fn a_family_is_embedded_only_when_asked_and_font_unembed_takes_it_out_again() {
    let family = unique("Embed");
    install(&family, Some(0));
    let mut s = Session::new();
    assert!(s.doc().unwrap().embedded_fonts.is_empty(), "never the default");
    let r = run(&mut s, "font.embed", json!({"families": [family]}));
    assert!(r["addedBytes"].as_u64().unwrap() > 0, "{r}");
    assert!(s.doc().unwrap().embedded_fonts.has_family(&family));
    let listed = run(&mut s, "font.embedded", json!({}));
    assert_eq!(listed["families"][0]["family"], json!(family));
    // The same family again changes nothing.
    let again = run(&mut s, "font.embed", json!({"family": family}));
    assert_eq!(again["alreadyEmbedded"], json!([family]));
    assert_eq!(again["addedBytes"], json!(0));

    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc().unwrap().embedded_fonts.is_empty(), "one undo step takes the embedding back");
    run(&mut s, "edit.redo", json!({}));
    let gone = run(&mut s, "font.unembed", json!({"family": family}));
    assert!(gone["freedBytes"].as_u64().unwrap() > 0, "{gone}");
    assert!(s.doc().unwrap().embedded_fonts.is_empty());
    assert!(s.execute("font.unembed", &json!({"family": family})).is_err(), "nothing left to take out");
}

#[test]
fn a_font_whose_fstype_forbids_embedding_is_refused_with_the_reason_and_changes_nothing() {
    let mut s = Session::new();
    for (fs_type, word) in [(0x0002u16, "forbid"), (0x0004, "view and print"), (0x0200 | 0x0008, "bitmaps")] {
        let family = unique("Licence");
        install(&family, Some(fs_type));
        let e = s.execute("font.embed", &json!({"families": [family]})).unwrap_err().to_string();
        assert!(e.contains(word), "{e}");
        assert!(s.doc().unwrap().embedded_fonts.is_empty());
        let c = run(&mut s, "font.embedded", json!({"family": family}));
        assert_eq!(c["candidate"]["allowed"], json!(false), "{c}");
        assert_eq!(c["candidate"]["refusal"], json!("licence"));
    }
    // A font with no licence flags at all is not forbidden.
    let family = unique("Unflagged");
    install(&family, None);
    run(&mut s, "font.embed", json!({"family": family}));
    assert!(s.doc().unwrap().embedded_fonts.has_family(&family));
}

#[test]
fn some_families_embedded_and_one_refused_says_so_instead_of_reporting_success() {
    let ok = unique("Fine");
    let no = unique("Locked");
    install(&ok, Some(0));
    install(&no, Some(0x0002));
    let mut s = Session::new();
    let r = run(&mut s, "font.embed", json!({"families": [ok, no]}));
    assert_eq!(r["embedded"][0]["family"], json!(ok));
    assert_eq!(r["refused"][0]["family"], json!(no));
    assert!(r["warning"].is_string(), "{r}");
    assert!(!s.doc().unwrap().embedded_fonts.has_family(&no));
    // None embedded is an error, not an empty success.
    assert!(s.execute("font.embed", &json!({"families": [no, "Reissbrett Not Installed Anywhere"]})).is_err());
}

#[test]
fn a_family_the_machine_lacks_has_nothing_to_embed() {
    let mut s = Session::new();
    let e = s.execute("font.embed", &json!({"family": "Reissbrett Not Installed Anywhere"})).unwrap_err().to_string();
    assert!(e.contains("isn't installed"), "{e}");
}

#[test]
fn a_family_built_into_the_app_is_not_offered() {
    let Some(built_in) = reissbrett_text::CRAFT_FONTS.first() else { return };
    let mut s = Session::new();
    let family = built_in.family;
    // A copy loaded for the session next to it would be embeddable: only the app's own is refused.
    let files = reissbrett_text::family_files(family);
    if files.session || !files.files.is_empty() {
        return;
    }
    let e = s.execute("font.embed", &json!({"family": family})).unwrap_err().to_string();
    assert!(e.contains("built into"), "{e}");
}

#[test]
fn a_saved_file_carries_the_fonts_and_reopens_where_the_family_is_not_installed() {
    // The family is never installed in this process: only the file has it.
    let family = unique("Passed On");
    let bytes = synthetic_font(&family, Some(0));
    let font = EmbeddedFont {
        hash: reissbrett_format::content_hash(&bytes),
        families: vec![family.clone()],
        name: format!("{family} Regular"),
        bytes: Arc::new(bytes),
    };
    // A document that names the family in a text layer and embeds its font, saved by the engine.
    let mut maker = Session::new();
    let id = id_of(&run(&mut maker, "text.create", json!({"text": "Hamburgefonstiv", "x": 0, "y": 0}))["id"]).unwrap();
    {
        let doc = maker.doc_mut().unwrap();
        if let NodeKind::Text(t) = &mut doc.get_mut(id).unwrap().kind {
            t.style.font_family = family.clone();
        }
        let mut list = EmbeddedFonts::default();
        list.insert(font).unwrap();
        doc.embedded_fonts = Arc::new(list);
    }
    let file = Scratch::new("figcraft");
    run(&mut maker, "file.saveAs", json!({"path": file.path()}));
    assert!(!reissbrett_text::has_family(&family), "not installed before the file is opened");

    let mut s = Session::new();
    let opened = run(&mut s, "file.open", json!({"path": file.path()}));
    assert!(opened.get("missingFonts").is_none(), "the document's own font is not missing: {opened}");
    assert!(opened.get("fontWarning").is_none(), "{opened}");
    assert!(reissbrett_text::has_family(&family), "the embedded font is used from memory, no download");
    let face = reissbrett_text::find_face(&family, "Regular").unwrap();
    assert!(face.family.eq_ignore_ascii_case(&family));
    // Listed as the document's own, and the Missing fonts command says the same.
    let installed = run(&mut s, "font.installed", json!({"source": "in document", "query": family}));
    assert_eq!(installed["families"][0]["family"], json!(family), "{installed}");
    let missing = run(&mut s, "text.missingFonts", json!({}));
    assert!(missing["families"].as_array().unwrap().iter().all(|f| f["family"] != json!(family)), "{missing}");
    assert_eq!(missing["inDocument"], json!([family]));
    let embedded = run(&mut s, "font.embedded", json!({}));
    assert_eq!(embedded["families"][0]["source"], json!("in document"));
}

#[test]
fn another_document_naming_a_family_only_an_open_file_embeds_still_finds_it_missing() {
    let family = unique("Elsewhere");
    let bytes = synthetic_font(&family, Some(0));
    reissbrett_text::load_document_font_bytes(bytes);
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "text.create", json!({"text": "Hamburgefonstiv", "x": 0, "y": 0}))["id"]).unwrap();
    let other: &mut Document = s.doc_mut().unwrap();
    if let NodeKind::Text(t) = &mut other.get_mut(id).unwrap().kind {
        t.style.font_family = family.clone();
    }
    let other: &Document = other;
    // Nothing installed provides it and this document embeds nothing.
    assert!(crate::fonts::missing(other).iter().any(|m| m.family == family), "{:?}", crate::fonts::missing(other));
}

#[test]
fn an_export_to_a_format_without_a_place_for_fonts_skips_them_and_says_so() {
    let family = unique("Export");
    install(&family, Some(0));
    let mut s = Session::new();
    run(&mut s, "font.embed", json!({"family": family}));
    for format in ["fig", "penpot"] {
        let r = run(&mut s, "file.export", json!({"format": format}));
        let warnings = r["warnings"].as_array().unwrap();
        assert!(warnings.iter().any(|w| w.as_str().is_some_and(|w| w.contains("embedded font") && w.contains(&family))), "{format}: {r}");
        assert_eq!(r["embeddedFontsLoss"][0]["family"], json!(family), "{format}: {r}");
    }
    // A document that embeds nothing reports no loss.
    let mut plain = Session::new();
    assert!(run(&mut plain, "file.export", json!({"format": "fig"})).get("embeddedFontsLoss").is_none());
}

#[test]
fn saving_reports_the_embedded_fonts_only_while_the_document_has_some() {
    let family = unique("Saved");
    install(&family, Some(0));
    let mut s = Session::new();
    let plain = Scratch::new("figcraft");
    let r = run(&mut s, "file.saveAs", json!({"path": plain.path()}));
    assert!(r.get("embeddedFonts").is_none(), "{r}");
    let plain_size = std::fs::metadata(&plain.0).unwrap().len();

    run(&mut s, "font.embed", json!({"family": family}));
    let with = Scratch::new("figcraft");
    let r = run(&mut s, "file.saveAs", json!({"path": with.path()}));
    assert_eq!(r["embeddedFonts"]["families"], json!([family]), "{r}");
    assert!(std::fs::metadata(&with.0).unwrap().len() > plain_size, "the font makes the file larger");

    // Reopened, the fonts are still the document's, and a save after unembedding writes none.
    let mut t = Session::new();
    run(&mut t, "file.open", json!({"path": with.path()}));
    assert!(t.doc().unwrap().embedded_fonts.has_family(&family));
    run(&mut t, "font.unembed", json!({"family": family}));
    let again = Scratch::new("figcraft");
    let r = run(&mut t, "file.saveAs", json!({"path": again.path()}));
    assert!(r.get("embeddedFonts").is_none(), "{r}");
}

#[test]
fn every_file_of_a_family_the_machine_lacks_is_used_not_only_the_first() {
    // Two files that both list `family` (a static family's Regular and Bold). The second file's
    // faces carry a family name of their own here, so that loading it can be told apart.
    let family = unique("Static");
    let second = unique("StaticBold");
    let entry = |bytes: Vec<u8>| EmbeddedFont {
        hash: reissbrett_format::content_hash(&bytes),
        families: vec![family.clone()],
        name: family.clone(),
        bytes: Arc::new(bytes),
    };
    let mut list = EmbeddedFonts::default();
    list.insert(entry(synthetic_font(&family, Some(0)))).unwrap();
    list.insert(entry(synthetic_font(&second, Some(0)))).unwrap();
    let mut doc = Document::new("static");
    doc.embedded_fonts = Arc::new(list);
    assert!(!reissbrett_text::has_family(&family) && !reissbrett_text::has_family(&second));
    activate(&doc);
    assert!(reissbrett_text::has_family(&family));
    assert!(reissbrett_text::has_family(&second), "the family's other file is loaded too");
}

#[test]
fn restoring_a_version_keeps_the_fonts_the_file_embeds() {
    let family = unique("Restored");
    install(&family, Some(0));
    let mut s = Session::new();
    let v = run(&mut s, "file.saveVersion", json!({"name": "before embedding"}));
    run(&mut s, "font.embed", json!({"family": family}));
    run(&mut s, "version.restore", json!({"id": v["id"]}));
    assert!(s.doc().unwrap().embedded_fonts.has_family(&family), "the fonts belong to the file, not to a version");
}

#[test]
fn an_edit_from_a_live_session_keeps_the_fonts_the_file_embeds() {
    let family = unique("Remote");
    install(&family, Some(0));
    let mut s = Session::new();
    run(&mut s, "font.embed", json!({"family": family}));
    let uid = s.ds().unwrap().uid;
    // The session's document has no embedded fonts: they are not part of what it syncs.
    let mut remote = s.doc().unwrap().clone();
    remote.embedded_fonts = Arc::default();
    s.apply_remote(uid, Arc::new(remote));
    assert!(s.doc().unwrap().embedded_fonts.has_family(&family));
}
