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

fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

/// A synthetic TrueType font: printable ASCII as outline-less glyphs 500 of 1000 units wide, with
/// an OS/2 table carrying `fs_type` (none: no OS/2 table, so no licence flags).
fn synthetic_font(family: &str, fs_type: Option<u16>) -> Vec<u8> {
    let glyphs: u16 = 1 + (0x7E - 0x20 + 1);
    let mut head = Vec::new();
    for x in [0x0001_0000u32, 0x0001_0000, 0, 0x5F0F_3CF5] {
        head.extend_from_slice(&x.to_be_bytes());
    }
    be16(&mut head, 0);
    be16(&mut head, 1000);
    head.extend_from_slice(&[0; 16]);
    for x in [0u16, (-200i16) as u16, 500, 800, 0, 8, 2, 0, 0] {
        be16(&mut head, x);
    }
    let mut hhea = 0x0001_0000u32.to_be_bytes().to_vec();
    for x in [800u16, (-200i16) as u16, 0, 500, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0, glyphs] {
        be16(&mut hhea, x);
    }
    let mut maxp = 0x0001_0000u32.to_be_bytes().to_vec();
    be16(&mut maxp, glyphs);
    for x in [0u16, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0] {
        be16(&mut maxp, x);
    }
    let mut hmtx = Vec::new();
    for _ in 0..glyphs {
        be16(&mut hmtx, 500);
        be16(&mut hmtx, 0);
    }
    let loca = vec![0; 2 * (usize::from(glyphs) + 1)];
    let glyf = vec![0; 4];
    let mut cmap = Vec::new();
    for x in [0u16, 1, 3, 1, 0, 12] {
        be16(&mut cmap, x);
    }
    for x in [4u16, 32, 0, 4, 4, 1, 0, 0x7E, 0xFFFF, 0, 0x20, 0xFFFF, (1i16 - 0x20) as u16, 1, 0, 0] {
        be16(&mut cmap, x);
    }
    let strings = [(1u16, family.to_string()), (2, "Regular".into()), (6, family.replace(' ', "") + "-Regular")];
    let mut name = Vec::new();
    be16(&mut name, 0);
    be16(&mut name, strings.len() as u16);
    be16(&mut name, 6 + 12 * strings.len() as u16);
    let mut storage = Vec::new();
    for (id, s) in &strings {
        let utf16: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for x in [3u16, 1, 0x409, *id, utf16.len() as u16, storage.len() as u16] {
            be16(&mut name, x);
        }
        storage.extend(utf16);
    }
    name.extend(storage);
    let mut post = 0x0003_0000u32.to_be_bytes().to_vec();
    post.extend_from_slice(&[0; 28]);
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> =
        vec![(b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", hmtx), (b"loca", loca), (b"maxp", maxp), (b"name", name)];
    if let Some(fs) = fs_type {
        // OS/2 version 0 (78 bytes): weight 400, width 5, fsType, then zeros, the sTypo/usWin metrics.
        let mut os2 = Vec::new();
        for x in [0u16, 500, 400, 5, fs] {
            be16(&mut os2, x);
        }
        os2.resize(68, 0);
        for x in [800u16, (-200i16) as u16, 0, 800, 200] {
            be16(&mut os2, x);
        }
        tables.push((b"OS/2", os2));
    }
    tables.push((b"post", post));
    tables.sort_by_key(|(tag, _)| **tag);
    let mut font = 0x0001_0000u32.to_be_bytes().to_vec();
    for x in [tables.len() as u16, 128, 3, 16] {
        be16(&mut font, x);
    }
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        font.extend_from_slice(*tag);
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
    assert!(missing(other).iter().any(|m| m.family == family), "{:?}", missing(other));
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
