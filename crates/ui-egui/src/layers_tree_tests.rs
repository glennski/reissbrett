//! The layer tree at depth and size (RSB-72), drawn headless: capped indentation, names that fade
//! instead of eliding, the one scroll of a cut name under a resting pointer, the path of a deeply
//! nested layer, folds kept per file, and a list of thousands of rows.

use egui::{Event, Pos2, Rect, Shape, epaint::TextShape};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::layers_wide_names_tests::named;

/// Each painted text starting with `prefix`, with the rect it is clipped to.
fn texts(u: &mut Ui, prefix: &str) -> Vec<(TextShape, Rect)> {
    let out = u.frame_output(vec![]);
    let mine = out.shapes.iter().filter_map(|c| match &c.shape {
        Shape::Text(t) if t.galley.text().starts_with(prefix) => Some((t.clone(), c.clip_rect)),
        _ => None,
    });
    mine.collect()
}

/// The layer list's painted name starting with `prefix` (the panel is at the left edge).
fn name(u: &mut Ui, prefix: &str) -> (TextShape, Rect) {
    texts(u, prefix).into_iter().find(|(t, _)| t.pos.x < 400.0).unwrap_or_else(|| panic!("no name {prefix:?}"))
}

/// `depth` frames inside each other, named "Level 00" outwards in, and a leaf named `leaf` in the
/// innermost, which is selected (so the rows above it are open and it is scrolled into view).
fn nested(s: &mut Session, depth: usize, leaf: &str) -> NodeId {
    let mut parent = None;
    for i in 0..depth {
        let p = json!({"x": 0, "y": 0, "width": 100, "height": 100, "parent": parent, "props": {"name": format!("Level {i:02}")}});
        parent = Some(NodeId(s.execute("frame.create", &p).unwrap()["id"].as_u64().unwrap()));
    }
    let leaf = named(s, leaf, parent);
    s.execute("select.set", &json!({"ids": [leaf]})).unwrap();
    leaf
}

fn leaf_x(depth: usize, panel: f32) -> (f32, f32) {
    let mut s = Session::new();
    nested(&mut s, depth, "Leaf");
    let mut u = Ui::new(s);
    u.app.run("view.panelWidths", json!({"left": panel}));
    // The list scrolls down to the selected leaf, over a few frames.
    for _ in 0..40 {
        u.frame(vec![]);
    }
    let (t, clip) = name(&mut u, "Leaf");
    (t.pos.x, clip.width())
}

#[test]
fn the_indent_stops_after_three_levels_and_a_name_keeps_its_room() {
    let top = leaf_x(0, 240.0).0;
    for (depth, indent) in [(1, 8.0), (3, 24.0), (12, 24.0), (50, 24.0)] {
        for panel in [200.0, 240.0] {
            let (x, room) = leaf_x(depth, panel);
            assert_eq!(x - top, indent, "depth {depth}, panel {panel}");
            assert!(room >= 100.0, "depth {depth}, panel {panel}: the name has {room} pt");
        }
    }
}

const LONG: &str = "Size=small, Type=primary, State=default, Icon=leading, Width=full";

/// Whether the name has a faded glyph at its cut.
fn fades(t: &TextShape) -> bool {
    t.galley.rows.iter().any(|r| r.visuals.mesh.vertices.iter().any(|v| v.color.a() < 40))
}

#[test]
fn a_cut_name_fades_and_scrolls_once_under_a_resting_pointer() {
    let mut s = Session::new();
    let long = named(&mut s, LONG, None);
    named(&mut s, "Short", None);
    let mut u = Ui::new(s);
    let (start, area) = name(&mut u, "Size=small");
    assert!(!start.galley.elided && fades(&start), "faded at the cut, no ellipsis");
    assert!(!fades(&name(&mut u, "Short").0), "a name that fits doesn't fade");

    let over = u.row_at(long);
    u.advance_clock(100.0);
    u.frame(vec![Event::PointerMoved(over)]);
    u.advance_clock(100.3);
    assert_eq!(name(&mut u, "Size=small").0.pos.x, start.pos.x, "it waits half a second");
    u.advance_clock(160.0);
    // The hovered row shows its padlock and eye, so the name's room is shorter than at rest.
    let (end, hovered) = name(&mut u, "Size=small");
    assert!(hovered.max.x < area.max.x, "the name ends before the row's buttons");
    assert!((end.pos.x + end.galley.size().x - hovered.max.x).abs() < 1.0, "it moved to its end: {}", end.pos.x);
    u.advance_clock(220.0);
    assert_eq!(name(&mut u, "Size=small").0.pos.x, end.pos.x, "and stays there");
    assert_eq!(name(&mut u, "Short").0.pos.x, area.min.x, "only that name moved");

    u.frame(vec![Event::PointerMoved(Pos2::new(800.0, 400.0))]);
    assert_eq!(name(&mut u, "Size=small").0.pos.x, start.pos.x, "leaving puts it back");
}

#[test]
fn reduced_motion_shows_the_whole_name_and_path_instead_of_moving_it() {
    let mut s = Session::new();
    let leaf = nested(&mut s, 6, LONG);
    let mut u = Ui::new(s);
    u.app.run("pref.reduceMotion", json!({"on": true}));
    u.frame(vec![]);
    let (start, _) = name(&mut u, "Size=small");
    let over = u.row_at(leaf);
    u.advance_clock(100.0);
    u.frame(vec![Event::PointerMoved(over)]);
    u.advance_clock(160.0);
    u.frame(vec![]);
    let shown = texts(&mut u, "Size=small");
    assert_eq!(shown.len(), 2, "the row's name and the tooltip's");
    assert!(shown.iter().any(|(t, _)| t.pos == start.pos), "the row's name hasn't moved");
    let path = "Level 00 \u{203a} Level 01";
    assert!(!texts(&mut u, path).is_empty(), "the path of a layer deeper than its indent shows");
}

#[test]
fn a_right_to_left_name_starts_at_the_right_and_fades_on_the_left() {
    let mut s = Session::new();
    named(&mut s, &"\u{05e9}\u{05dc}\u{05d5}\u{05dd} ".repeat(30), None);
    let mut u = Ui::new(s);
    let (t, area) = name(&mut u, "\u{05e9}");
    assert!(t.pos.x < area.min.x, "it runs past the left edge: {} in {area:?}", t.pos.x);
    assert!((t.pos.x + t.galley.size().x - area.max.x).abs() < 1.0, "its right end shows first");
    assert!(fades(&t));
}

#[test]
fn each_file_keeps_its_own_open_rows() {
    let mut s = Session::new();
    let frame = |s: &mut Session| {
        let f = s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 100, "height": 100})).unwrap();
        NodeId(f["id"].as_u64().unwrap())
    };
    let first = frame(&mut s);
    named(&mut s, "Inside the first", Some(first));
    // Nothing selected in either file: a selection opens the rows above it.
    s.execute("select.none", &json!({})).unwrap();
    s.execute("file.new", &json!({})).unwrap();
    let second = frame(&mut s);
    named(&mut s, "Inside the second", Some(second));
    s.execute("select.none", &json!({})).unwrap();
    let mut u = Ui::new(s);
    u.app.ui.expanded.clear();
    u.app.ui.expanded.insert(second);
    u.frame(vec![]);
    u.app.run("doc.switch", json!({"index": 0}));
    u.frame(vec![]);
    assert!(texts(&mut u, "Inside").is_empty(), "the first file's frame is closed, whatever the second's is");
    u.app.run("doc.switch", json!({"index": 1}));
    u.frame(vec![]);
    assert!(!texts(&mut u, "Inside the second").is_empty(), "and the second's is as it was left");
}

#[test]
fn ten_thousand_layers_paint_only_the_rows_in_view() {
    let mut s = Session::new();
    named(&mut s, "Row", None);
    for _ in 0..14 {
        s.execute("select.all", &json!({})).unwrap();
        s.execute("edit.duplicate", &json!({})).unwrap();
    }
    s.execute("select.none", &json!({})).unwrap();
    let page = s.page().unwrap();
    let count = s.doc().unwrap().node(page).unwrap().children.len();
    assert!(count >= 10_000, "{count} layers");
    let mut u = Ui::new(s);
    let shown = texts(&mut u, "Row").into_iter().filter(|(t, _)| t.pos.x < 400.0).count();
    assert!((10..40).contains(&shown), "{shown} of {count} rows painted");
}

#[test]
fn a_page_without_layers_draws() {
    let mut u = Ui::new(Session::new());
    u.frame(vec![]);
    assert!(!texts(&mut u, "Layers").is_empty());
}
