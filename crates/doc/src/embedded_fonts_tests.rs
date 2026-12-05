//! Embedded font files: the document's own list, its limits and the loss note for other formats.

use std::sync::Arc;

use crate::{Document, EmbeddedFont, EmbeddedFonts, MAX_EMBEDDED_FONT_BYTES, MAX_EMBEDDED_FONTS};

fn font(hash: &str, families: &[&str], len: usize) -> EmbeddedFont {
    EmbeddedFont { hash: hash.into(), families: families.iter().map(|f| f.to_string()).collect(), name: String::new(), bytes: Arc::new(vec![0; len]) }
}

#[test]
fn a_new_document_embeds_nothing_and_says_nothing_is_left_out() {
    let doc = Document::new("x");
    assert!(doc.embedded_fonts.is_empty());
    assert!(doc.embedded_fonts_loss_note().is_none());
}

#[test]
fn the_same_file_is_embedded_once_and_found_by_family_in_any_case() {
    let mut fonts = EmbeddedFonts::default();
    assert_eq!(fonts.insert(font("a", &["Roboto"], 10)), Ok(true));
    assert_eq!(fonts.insert(font("a", &["Roboto"], 10)), Ok(false));
    assert_eq!(fonts.len(), 1);
    assert!(fonts.has_family("roboto"));
    assert!(!fonts.has_family("Lato"));
}

#[test]
fn a_file_past_a_limit_is_refused_and_leaves_the_list_as_it_was() {
    let mut fonts = EmbeddedFonts::default();
    let too_big = font("big", &["Big"], MAX_EMBEDDED_FONT_BYTES as usize + 1);
    assert!(fonts.insert(too_big).is_err());
    for i in 0..MAX_EMBEDDED_FONTS {
        assert_eq!(fonts.insert(font(&format!("h{i}"), &["F"], 1)), Ok(true));
    }
    assert!(fonts.insert(font("one-more", &["G"], 1)).is_err());
    assert_eq!(fonts.len(), MAX_EMBEDDED_FONTS);
}

#[test]
fn removing_a_family_keeps_a_file_another_embedded_family_still_needs() {
    let mut fonts = EmbeddedFonts::default();
    fonts.insert(font("solo", &["A"], 5)).unwrap();
    fonts.insert(font("pair", &["B", "C"], 7)).unwrap();
    assert_eq!(fonts.remove_family("a"), 5);
    assert!(!fonts.has_family("A"));
    assert_eq!(fonts.remove_family("B"), 0);
    assert!(fonts.has_family("C") && !fonts.has_family("B"));
    assert_eq!(fonts.len(), 1);
}

#[test]
fn the_loss_note_names_the_families_and_the_bytes() {
    let mut doc = Document::new("x");
    let mut fonts = EmbeddedFonts::default();
    fonts.insert(font("a", &["Roboto"], 1234)).unwrap();
    doc.embedded_fonts = Arc::new(fonts);
    let note = doc.embedded_fonts_loss_note().unwrap();
    assert!(note.contains("Roboto") && note.contains("1234"), "{note}");
}

#[test]
fn embedded_fonts_are_not_part_of_document_json() {
    let mut doc = Document::new("x");
    let mut fonts = EmbeddedFonts::default();
    fonts.insert(font("a", &["Roboto"], 10)).unwrap();
    doc.embedded_fonts = Arc::new(fonts);
    let json = serde_json::to_string(&doc).unwrap();
    assert!(!json.contains("Roboto"), "document.json stays as it was: the files live beside it");
}
