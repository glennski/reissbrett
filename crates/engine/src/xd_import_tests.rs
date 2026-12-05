//! `.xd` files through the file commands. The importer's own tests (fixtures built in code) are in
//! `reissbrett_format::xd`.

use base64::Engine;
use serde_json::{Value, json};

use reissbrett_doc::NodeKind;
use reissbrett_doc::geom::Point;
use reissbrett_format::xd::fixtures;

use crate::{EngineError, Session};

/// A minimal `.xd` zip: one artboard "Home" at (100, 50), 400 × 300, holding `layers` (in document
/// coordinates).
fn xd(layers: Value) -> Vec<u8> {
    fixtures::one_board(100.0, 50.0, layers, json!({}))
}

/// Centred point text anchored at document (300, 200): 200, 150 inside the board.
fn centred_text() -> Value {
    json!({"type": "text", "name": "Label", "transform": {"a": 1, "b": 0, "c": 0, "d": 1, "tx": 300, "ty": 200},
        "style": {"fill": {"type": "solid", "color": {"mode": "RGB", "value": {"r": 0, "g": 0, "b": 0}}},
                  "font": {"family": "Sans", "style": "Regular", "size": 24}, "textAttributes": {"paragraphAlign": "center"}},
        "text": {"frame": {"type": "positioned"}, "paragraphs": [{"lines": [[{"x": -10, "y": 0, "from": 0, "to": 13}]]}], "rawText": "Hello, world!"}})
}

fn open(s: &mut Session, bytes: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    s.execute("file.open", &json!({"data": data, "name": "design.xd"})).unwrap()
}

#[test]
fn xd_files_open_with_point_text_on_its_anchor() {
    let mut s = Session::new();
    let r = open(&mut s, &xd(json!([centred_text()])));
    assert_eq!(r["summary"]["pages"], 1, "{r}");
    let doc = s.doc().unwrap();
    let board = doc.nodes().find(|n| n.name == "Home").unwrap();
    assert!(board.kind.is_frame_like());
    let label = doc.nodes().find(|n| n.name == "Label").unwrap();
    let NodeKind::Text(t) = &label.kind else { panic!("not text") };
    assert_eq!(t.characters, "Hello, world!");
    let at = doc.world_transform(label.id) * Point::ORIGIN;
    let anchor = doc.world_transform(board.id) * Point::new(200.0, 150.0);
    assert!((at.x + label.width / 2.0 - anchor.x).abs() < 1e-6, "centred on the anchor: {at:?} width {}", label.width);
    if let Some(line) = reissbrett_text::layout_cached(t, None, None).lines.first() {
        assert!((at.y + line.baseline - anchor.y).abs() < 1e-6, "first baseline on the anchor: {at:?} + {}", line.baseline);
    }
}

#[test]
fn xd_import_appends_its_page_and_damaged_files_fail_cleanly() {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).unwrap();
    let before = s.doc().unwrap().pages.len();
    let data = base64::engine::general_purpose::STANDARD.encode(xd(json!([centred_text()])));
    let r = s.execute("file.import", &json!({"data": data, "name": "more.xd"})).unwrap();
    assert!(r["summary"]["layers"].as_u64().unwrap() >= 2, "{r}");
    assert_eq!(s.doc().unwrap().pages.len(), before + 1);
}

fn text_in(family: &str) -> Value {
    let mut t = centred_text();
    t["style"]["font"]["family"] = json!(family);
    t
}

/// What an import leaves out is in the result (`warnings`, which the CLI, MCP and the desktop
/// app's import report read), and a font the machine lacks is named, as for any other format.
#[test]
fn xd_import_reports_what_it_left_out_and_the_fonts_it_lacks() {
    let mut s = Session::new();
    let layers = json!([text_in("Zzyzx Imaginary Sans"), {"type": "widget"}, {"type": "widget"}]);
    let r = open(&mut s, &xd(layers));
    let warnings = r["warnings"].as_array().unwrap_or_else(|| panic!("{r}"));
    assert!(warnings.iter().any(|w| w.as_str().is_some_and(|w| w.contains("widget"))), "{r}");
    assert!(r["missingFonts"].to_string().contains("Zzyzx Imaginary Sans"), "{r}");
    // A file that lost nothing has an empty report, not a missing one.
    let r = open(&mut Session::new(), &fixtures::sample());
    assert_eq!(r["warnings"], json!([]), "{r}");
    assert!(r["summary"]["images"].as_u64().unwrap() >= 1, "{r}");
}

/// Corrupt, bomb and nested archives given to the file commands fail with an ordinary error, not a
/// caught panic (the junk sweep skips file data).
#[test]
fn damaged_xd_data_fails_without_panicking() {
    let archives = [fixtures::truncated(), fixtures::bomb(24), fixtures::deeply_nested(1000), b"PK\x03\x04 and then nothing".to_vec(), Vec::new()];
    for bytes in archives {
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        for cmd in ["file.open", "file.import"] {
            let mut s = Session::new();
            let r = s.execute(cmd, &json!({"data": data, "name": "x.xd"}));
            assert!(matches!(r, Err(ref e) if !matches!(e, EngineError::Internal { .. })), "{cmd}: {r:?}");
        }
    }
    // A clip path that holds its own group still opens.
    let data = base64::engine::general_purpose::STANDARD.encode(fixtures::recursive_clip());
    assert!(Session::new().execute("file.open", &json!({"data": data, "name": "loop.xd"})).is_ok());
}

/// Opens every `.xd` file in `REISSBRETT_XD_SAMPLES` (a local folder; skipped when unset).
#[test]
fn local_xd_samples_open() {
    let Ok(dir) = std::env::var("REISSBRETT_XD_SAMPLES") else { return };
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "xd")).collect();
    assert!(!files.is_empty(), "no .xd files in {dir}");
    for path in files {
        let mut s = Session::new();
        let r = s.execute("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
        println!("{}: {} warnings {}", path.display(), r["summary"], r["warnings"]);
        assert!(r["summary"]["layers"].as_u64().unwrap() > 0);
    }
}
