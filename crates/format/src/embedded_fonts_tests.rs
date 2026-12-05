//! Embedded fonts in `.figcraft` files: they survive saving and reopening, cost an unchanged file
//! nothing, and a damaged one is left out without losing the document.

use std::io::Read;
use std::sync::Arc;

use reissbrett_doc::{Document, EmbeddedFont, EmbeddedFonts};

use super::*;

fn font(families: &[&str], seed: u8) -> EmbeddedFont {
    let bytes: Vec<u8> = (0..4096u32).map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed)).collect();
    EmbeddedFont {
        hash: content_hash(&bytes),
        families: families.iter().map(|f| f.to_string()).collect(),
        file: format!("font-{seed}.ttf"),
        bytes: Arc::new(bytes),
    }
}

fn with_fonts(fonts: Vec<EmbeddedFont>) -> Document {
    let mut d = Document::new("fonts");
    let mut list = EmbeddedFonts::default();
    for f in fonts {
        list.insert(f).unwrap();
    }
    d.embedded_fonts = Arc::new(list);
    d
}

fn members(bytes: &[u8]) -> Vec<String> {
    let z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    z.file_names().map(|n| n.expect("ZIP member name").into_owned()).collect()
}

fn member_bytes(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// The archive with `edit` applied to each member (`None` drops it).
fn rebuild(bytes: &[u8], edit: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
    let files: Vec<(String, Vec<u8>)> = members(bytes).into_iter().filter_map(|n| edit(&n, member_bytes(bytes, &n)).map(|d| (n, d))).collect();
    zip_files(files.iter().map(|(n, b)| (n.as_str(), b.as_slice()))).unwrap()
}

#[test]
fn embedded_fonts_survive_save_and_reopen() {
    let d = with_fonts(vec![font(&["Roboto"], 3), font(&["Lato", "Lato Light"], 5)]);
    let bytes = save_bytes(&d, None).unwrap();
    let (back, issues) = load_bytes(&bytes).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(*back.embedded_fonts, *d.embedded_fonts);
    assert!(back.embedded_fonts.has_family("lato light"));
    // Saved again after the reopen, the same fonts stay.
    let (twice, _) = load_bytes(&save_bytes(&back, None).unwrap()).unwrap();
    assert_eq!(*twice.embedded_fonts, *d.embedded_fonts);
}

#[test]
fn a_file_that_embeds_nothing_has_no_font_member_and_an_unchanged_document_json() {
    let plain = Document::new("fonts");
    let names = members(&save_bytes(&plain, None).unwrap());
    assert!(names.iter().all(|n| !n.starts_with("fonts/")), "{names:?}");

    // The document structure is the same with or without embedded fonts: they are extra members.
    let embedded = with_fonts(vec![font(&["Roboto"], 3)]);
    let with = save_bytes(&embedded, None).unwrap();
    let mut plain_copy = embedded.clone();
    plain_copy.embedded_fonts = Arc::default();
    let without = save_bytes(&plain_copy, None).unwrap();
    assert_eq!(member_bytes(&with, "document.json"), member_bytes(&without, "document.json"));
    assert!(members(&with).iter().any(|n| n == "fonts/index.json"));
}

#[test]
fn a_font_whose_content_is_not_its_name_is_left_out_and_reported() {
    let good = font(&["Roboto"], 3);
    let bad = font(&["Lato"], 5);
    let d = with_fonts(vec![good.clone(), bad.clone()]);
    let bytes = save_bytes(&d, None).unwrap();
    // Replace the second file's bytes by others, keeping its name.
    let damaged = rebuild(&bytes, |n, data| Some(if n == member_name(&bad.hash) { vec![1, 2, 3] } else { data }));
    let (back, issues) = load_bytes(&damaged).unwrap();
    assert!(back.embedded_fonts.has_family("Roboto"));
    assert!(!back.embedded_fonts.has_family("Lato"));
    assert!(issues.iter().any(|i| i.contains("Lato")), "{issues:?}");
}

fn member_name(hash: &str) -> String {
    format!("fonts/{hash}")
}

#[test]
fn a_listed_font_that_is_missing_from_the_file_is_reported_and_the_document_opens() {
    let d = with_fonts(vec![font(&["Roboto"], 3)]);
    let bytes = save_bytes(&d, None).unwrap();
    let hash = d.embedded_fonts.iter().next().unwrap().hash.clone();
    let cut = rebuild(&bytes, |n, data| (n != member_name(&hash)).then_some(data));
    let (back, issues) = load_bytes(&cut).unwrap();
    assert!(back.embedded_fonts.is_empty());
    assert!(issues.iter().any(|i| i.contains("Roboto")), "{issues:?}");
}

#[test]
fn a_newer_index_and_a_bare_list_still_open() {
    let d = with_fonts(vec![font(&["Roboto"], 3)]);
    let bytes = save_bytes(&d, None).unwrap();
    let mut index: serde_json::Value = serde_json::from_slice(&member_bytes(&bytes, "fonts/index.json")).unwrap();
    // A later block: a higher version and fields this build does not know.
    index["version"] = serde_json::json!(99);
    index["fonts"][0]["subset"] = serde_json::json!(true);
    let reopen = |index: serde_json::Value| {
        let edited = rebuild(&bytes, |n, data| Some(if n == "fonts/index.json" { index.to_string().into_bytes() } else { data }));
        load_bytes(&edited).unwrap()
    };
    let (newer, issues) = reopen(index.clone());
    assert!(issues.is_empty(), "{issues:?}");
    assert!(newer.embedded_fonts.has_family("Roboto"));
    let (bare, issues) = reopen(index["fonts"].clone());
    assert!(issues.is_empty(), "{issues:?}");
    assert!(bare.embedded_fonts.has_family("Roboto"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_file_saved_to_disk_reopens_with_its_fonts_by_the_streaming_reader() {
    let d = with_fonts(vec![font(&["Roboto"], 3)]);
    let path = std::env::temp_dir().join(format!("reissbrett-embedded-fonts-{}.figcraft", std::process::id()));
    save_file_with_history(&d, &path, None, &[], &[], &[]).unwrap();
    let loaded = load_file_with_versions(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(*loaded.doc.embedded_fonts, *d.embedded_fonts);
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
}

#[test]
fn a_font_whose_hash_does_not_match_its_bytes_is_not_saved() {
    let mut f = font(&["Roboto"], 3);
    f.hash = "0".repeat(64);
    let d = with_fonts(vec![f]);
    assert!(save_bytes(&d, None).is_err());
}
