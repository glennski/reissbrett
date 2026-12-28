//! Paste into several frames: with several frames selected, or `targets` given, each frame gets a
//! copy where a paste into it alone puts it; several copied layers are spread over them.

use reissbrett_doc::NodeId;
use serde_json::{Value, json};

use crate::Session;
use crate::params::id_of;

fn ex(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"))
}

fn frame(s: &mut Session, x: f64) -> NodeId {
    id_of(&ex(s, "frame.create", json!({"x": x, "y": 0, "width": 200, "height": 200}))["id"]).unwrap()
}

fn rect(s: &mut Session, parent: NodeId, x: f64, size: f64) -> NodeId {
    id_of(&ex(s, "shape.rectangle", json!({"x": x, "y": 30, "width": size, "height": size, "parent": parent}))["id"]).unwrap()
}

fn ids(v: &Value) -> Vec<NodeId> {
    v["ids"].as_array().unwrap().iter().filter_map(id_of).collect()
}

/// The pasted layer's parent frame, its top-left relative to it, and its width.
fn placed(s: &Session, i: NodeId) -> (NodeId, f64, f64, f64) {
    let doc = s.doc().unwrap();
    let parent = doc.node(i).unwrap().parent.unwrap();
    let (b, f) = (doc.world_bounds(i).unwrap(), doc.world_bounds(parent).unwrap());
    (parent, b.x0 - f.x0, b.y0 - f.y0, b.width())
}

fn children(s: &Session, i: NodeId) -> usize {
    s.doc().unwrap().node(i).unwrap().children.len()
}

/// A source frame with a 30-wide layer at x 20 and a 10-wide one at x 100, and three empty frames.
fn setup(s: &mut Session) -> (NodeId, NodeId, [NodeId; 3]) {
    let src = frame(s, 0.0);
    let (a, b) = (rect(s, src, 20.0, 30.0), rect(s, src, 100.0, 10.0));
    (a, b, [frame(s, 1000.0), frame(s, 1300.0), frame(s, 1600.0)])
}

#[test]
fn one_copy_goes_into_each_selected_frame_where_a_single_frame_paste_puts_it() {
    let mut s = Session::new();
    let (a, _, frames) = setup(&mut s);
    ex(&mut s, "edit.copy", json!({"ids": [a]}));
    s.set_selection(vec![frames[0]]);
    let single = ids(&ex(&mut s, "edit.paste", json!({})));
    let want = placed(&s, single[0]);
    assert!(s.undo().unwrap());
    s.set_selection(frames.to_vec());
    let pasted = ids(&ex(&mut s, "edit.paste", json!({})));
    assert_eq!(pasted.len(), 3);
    for (i, f) in pasted.iter().zip(frames) {
        assert_eq!(placed(&s, *i), (f, want.1, want.2, want.3), "each frame's copy sits as the single-frame paste does");
    }
    assert_eq!(s.selection(), pasted, "the copies are selected");
    assert!(s.undo().unwrap(), "one undo step");
    assert!(pasted.iter().all(|i| !s.doc().unwrap().contains(*i)) && frames.iter().all(|f| children(&s, *f) == 0));
}

#[test]
fn several_copied_layers_are_spread_over_the_frames_in_order() {
    let mut s = Session::new();
    let (a, b, frames) = setup(&mut s);
    ex(&mut s, "edit.copy", json!({"ids": [a, b]}));
    s.set_selection(frames.to_vec());
    let pasted = ids(&ex(&mut s, "edit.paste", json!({})));
    let got: Vec<(NodeId, f64)> = pasted.iter().map(|i| placed(&s, *i)).map(|(f, _, _, w)| (f, w)).collect();
    // More frames than layers: the order repeats.
    assert_eq!(got, vec![(frames[0], 30.0), (frames[1], 10.0), (frames[2], 30.0)]);
    // Each keeps its place from the copied frame, as if copied alone.
    assert_eq!(placed(&s, pasted[1]).1, 100.0);
    // The clipboard still holds both.
    let again = ids(&ex(&mut s, "edit.paste", json!({"targets": [frames[2]]})));
    assert_eq!(again.len(), 2);
}

#[test]
fn layers_left_over_go_into_the_last_frame() {
    let mut s = Session::new();
    let (a, b, frames) = setup(&mut s);
    ex(&mut s, "edit.copy", json!({"ids": [a, b]}));
    s.set_selection(vec![frames[0]]);
    let pasted = ids(&ex(&mut s, "edit.paste", json!({"targets": [frames[1], frames[2]]})));
    assert_eq!(pasted.len(), 2);
    assert_eq!((children(&s, frames[0]), children(&s, frames[1]), children(&s, frames[2])), (0, 1, 1), "the selection isn't a target");

    let c = rect(&mut s, frames[0], 150.0, 5.0);
    ex(&mut s, "edit.copy", json!({"ids": [a, b, c]}));
    let pasted = ids(&ex(&mut s, "edit.paste", json!({"targets": [frames[1], frames[2]]})));
    let parents: Vec<NodeId> = pasted.iter().map(|i| placed(&s, *i).0).collect();
    assert_eq!(parents, vec![frames[1], frames[2], frames[2]]);
}

#[test]
fn auto_layout_and_nested_frames_take_a_copy_each() {
    let mut s = Session::new();
    let (a, _, frames) = setup(&mut s);
    let inner = id_of(&ex(&mut s, "frame.create", json!({"x": 50, "y": 50, "width": 100, "height": 100, "parent": frames[0]}))["id"]).unwrap();
    ex(&mut s, "layout.add", json!({"ids": [frames[1]]}));
    ex(&mut s, "edit.copy", json!({"ids": [a]}));
    let pasted = ids(&ex(&mut s, "edit.paste", json!({"targets": [inner, frames[1]]})));
    let parents: Vec<NodeId> = pasted.iter().map(|i| placed(&s, *i).0).collect();
    assert_eq!(parents, vec![inner, frames[1]]);
}

#[test]
fn invalid_targets_or_clipboard_change_nothing() {
    let mut s = Session::new();
    let (a, _, frames) = setup(&mut s);
    assert!(s.execute("edit.paste", &json!({"targets": [frames[0]]})).is_err(), "nothing is copied yet");
    let component = id_of(&ex(&mut s, "frame.create", json!({"x": 2000, "y": 0, "width": 100, "height": 100}))["id"]).unwrap();
    ex(&mut s, "component.create", json!({"ids": [component]}));
    let instance = id_of(&ex(&mut s, "instance.create", json!({"component": component, "x": 2200, "y": 0}))["id"]).unwrap();
    ex(&mut s, "edit.copy", json!({"ids": [a]}));
    for p in [
        json!({"targets": [frames[0], a]}),
        json!({"targets": [frames[0], instance]}),
        json!({"targets": []}),
        json!({"targets": frames[0]}),
        json!({"targets": [frames[0], frames[0]]}),
        json!({"targets": [frames[0]], "x": 0, "y": 0}),
        json!({"targets": [frames[0]], "parent": frames[1]}),
        json!({"targets": [999_999]}),
    ] {
        assert!(s.execute("edit.paste", &p).is_err(), "{p}");
    }
    assert!(frames.iter().all(|f| children(&s, *f) == 0), "nothing was pasted");
}

#[test]
fn a_selection_that_is_not_all_frames_pastes_once_as_before() {
    let mut s = Session::new();
    let (a, b, frames) = setup(&mut s);
    ex(&mut s, "edit.copy", json!({"ids": [a]}));
    s.set_selection(vec![frames[0], b]);
    let pasted = ids(&ex(&mut s, "edit.paste", json!({})));
    assert_eq!(pasted.len(), 1);
    assert_eq!(s.doc().unwrap().node(pasted[0]).unwrap().parent, Some(s.page().unwrap()));
}
