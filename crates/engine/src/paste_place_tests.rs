//! Where Paste puts layers copied from one frame into another, and Paste to replace with SVG from
//! another app.

use serde_json::{Value, json};

use crate::Session;
use crate::params::id_of;
use reissbrett_doc::NodeId;

fn id(v: &Value) -> NodeId {
    id_of(&v["id"]).unwrap()
}

fn frame(s: &mut Session, x: f64, size: f64) -> NodeId {
    id(&s.execute("frame.create", &json!({"x": x, "y": 0, "width": size, "height": size})).unwrap())
}

/// A 30 x 30 icon at (20, 30) in a frame at the origin, copied; then a `size` frame at x 1000 selected.
fn copy_icon_then_select_frame(s: &mut Session, size: f64) -> NodeId {
    let a = frame(s, 0.0, 200.0);
    let icon = id(&s.execute("shape.rectangle", &json!({"x": 20, "y": 30, "width": 30, "height": 30, "parent": a})).unwrap());
    s.execute("edit.copy", &json!({"ids": [icon]})).unwrap();
    let b = frame(s, 1000.0, size);
    s.set_selection(vec![b]);
    b
}

fn pasted_box(s: &mut Session) -> reissbrett_geom::Rect {
    let r = s.execute("edit.paste", &json!({})).unwrap();
    s.doc().unwrap().world_bounds(id_of(&r["ids"][0]).unwrap()).unwrap()
}

#[test]
fn a_copy_from_a_frame_pastes_at_the_same_place_in_another() {
    let mut s = Session::new();
    let b = copy_icon_then_select_frame(&mut s, 200.0);
    let at = pasted_box(&mut s);
    let fb = s.doc().unwrap().world_bounds(b).unwrap();
    // The offset from the frame's top-left is the one it had in the frame it came from.
    assert_eq!((at.x0 - fb.x0, at.y0 - fb.y0), (20.0, 30.0));
    assert_ne!(at.center(), fb.center(), "not the old rule: the middle");
}

#[test]
fn the_place_is_the_one_at_copy_time_when_the_source_frame_moved_since() {
    let mut s = Session::new();
    let b = copy_icon_then_select_frame(&mut s, 200.0);
    let a = s.doc().unwrap().node(s.page().unwrap()).unwrap().children[0];
    s.execute("node.set", &json!({"ids": [a], "props": {"x": -500, "y": 400}})).unwrap();
    assert_eq!(s.doc().unwrap().world_bounds(a).unwrap().x0, -500.0, "the source frame moved");
    s.set_selection(vec![b]);
    let at = pasted_box(&mut s);
    let fb = s.doc().unwrap().world_bounds(b).unwrap();
    assert_eq!((at.x0 - fb.x0, at.y0 - fb.y0), (20.0, 30.0));
}

#[test]
fn a_copy_that_would_stick_out_of_a_smaller_frame_pastes_in_its_middle() {
    let mut s = Session::new();
    let f = copy_icon_then_select_frame(&mut s, 40.0);
    let at = pasted_box(&mut s);
    let fb = s.doc().unwrap().world_bounds(f).unwrap();
    assert!(fb.contains(at.origin()) && fb.contains(reissbrett_geom::Point::new(at.x1, at.y1)), "inside the frame");
    assert_eq!(at.center(), fb.center());
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0H24V24Z" fill="#f00"/></svg>"##;

#[test]
fn svg_from_another_app_replaces_only_the_selection_and_our_copy_stays() {
    let mut s = Session::new();
    let page = s.page().unwrap();
    let kept = id(&s.execute("shape.ellipse", &json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap());
    s.execute("edit.copy", &json!({"ids": [kept]})).unwrap();
    let old = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 200, "width": 40, "height": 40})).unwrap());
    let other = id(&s.execute("shape.rectangle", &json!({"x": 600, "y": 200, "width": 40, "height": 40})).unwrap());
    let r = s.execute("edit.pasteReplace", &json!({"ids": [old], "svg": SVG})).unwrap();
    let new = id_of(&r["ids"][0]).unwrap();
    let doc = s.doc().unwrap();
    assert!(doc.node(old).is_none(), "the replaced layer is gone");
    assert!(doc.node(other).is_some() && doc.node(kept).is_some(), "other layers stay");
    let b = doc.world_bounds(new).unwrap();
    assert_eq!((b.x0, b.y0, doc.node(new).unwrap().parent), (300.0, 200.0, Some(page)), "the SVG takes its place");
    assert!(!doc.node(new).unwrap().children.is_empty(), "with the SVG's drawing");
    assert_eq!(s.clipboard.nodes[0].0, kept, "our own copy is still on the clipboard");
}

#[test]
fn text_that_is_no_svg_replaces_nothing() {
    let mut s = Session::new();
    let old = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 200, "width": 40, "height": 40})).unwrap());
    let err = s.execute("edit.pasteReplace", &json!({"ids": [old], "svg": "not an svg"}));
    assert!(err.is_err());
    assert!(s.doc().unwrap().node(old).is_some(), "the layer is still there");
}

fn rect_at(s: &mut Session, x: f64) -> NodeId {
    id(&s.execute("shape.rectangle", &json!({"x": x, "y": 200, "width": 40, "height": 40})).unwrap())
}

fn page_children(s: &Session) -> Vec<NodeId> {
    s.doc().unwrap().node(s.page().unwrap()).unwrap().children.clone()
}

#[test]
fn svg_replaces_each_chosen_layer_in_its_place_and_no_other() {
    let mut s = Session::new();
    let (a, b, c) = (rect_at(&mut s, 0.0), rect_at(&mut s, 300.0), rect_at(&mut s, 600.0));
    let r = s.execute("edit.pasteReplace", &json!({"ids": [a, c], "svg": SVG})).unwrap();
    let new: Vec<NodeId> = r["ids"].as_array().unwrap().iter().filter_map(id_of).collect();
    assert_eq!(new.len(), 2, "one drawing for each chosen layer");
    assert_eq!(page_children(&s), vec![new[0], b, new[1]], "each takes the place in the stack of the layer it replaced; the one not chosen stays");
    assert_eq!(s.selection(), new, "the new layers are selected");
}

#[test]
fn markup_that_cannot_be_read_replaces_nothing() {
    let mut s = Session::new();
    let (a, b) = (rect_at(&mut s, 0.0), rect_at(&mut s, 300.0));
    s.set_selection(vec![a]);
    let before = page_children(&s);
    // Starts like an SVG, so the app would offer it, but it is cut off.
    let cut = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0H24V24Z" fill="#f00""##;
    assert!(s.execute("edit.pasteReplace", &json!({"ids": [a, b], "svg": cut})).is_err());
    assert_eq!(page_children(&s), before, "no layer was replaced, not even the first");
    assert_eq!(s.selection(), vec![a], "and the selection is as it was");
}

#[test]
fn a_chosen_layer_that_is_gone_replaces_nothing() {
    let mut s = Session::new();
    let (a, b) = (rect_at(&mut s, 0.0), rect_at(&mut s, 300.0));
    s.execute("edit.delete", &json!({"ids": [b]})).unwrap();
    let before = page_children(&s);
    assert!(s.execute("edit.pasteReplace", &json!({"ids": [a, b], "svg": SVG})).is_err(), "a layer deleted while the clipboard was read");
    assert_eq!(page_children(&s), before, "the other chosen layer is left alone");
}

#[test]
fn a_copy_from_a_nested_frame_keeps_its_place_in_its_own_frame() {
    let mut s = Session::new();
    let outer = frame(&mut s, 0.0, 400.0);
    let inner = id(&s.execute("frame.create", &json!({"x": 50, "y": 50, "width": 200, "height": 200, "parent": outer})).unwrap());
    let icon = id(&s.execute("shape.rectangle", &json!({"x": 20, "y": 30, "width": 30, "height": 30, "parent": inner})).unwrap());
    s.execute("edit.copy", &json!({"ids": [icon]})).unwrap();
    let target = frame(&mut s, 1000.0, 200.0);
    s.set_selection(vec![target]);
    let at = pasted_box(&mut s);
    let fb = s.doc().unwrap().world_bounds(target).unwrap();
    assert_eq!((at.x0 - fb.x0, at.y0 - fb.y0), (20.0, 30.0), "the offset in the frame it sat in, not in the outer one");
}
