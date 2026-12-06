//! Motion: clips, tracks and keyframes edited with commands, evaluated as a read-only overlay,
//! exported as still frames, and kept through undo, files, deleted layers and live sessions.

use reissbrett_collab::Limits;
use reissbrett_doc::NodeId;
use serde_json::{Value, json};

use crate::Session;
use crate::collab::EngineRecompute;
use crate::components::tests::{ex, idv};

fn rect(s: &mut Session, x: f64) -> NodeId {
    idv(&ex(s, "shape.rectangle", json!({"x": x, "y": 0, "width": 100, "height": 50})))
}

fn x_of(s: &mut Session, id: NodeId) -> f64 {
    ex(s, "node.get", json!({"id": id}))["x"].as_f64().unwrap()
}

fn clip(s: &mut Session, name: &str, duration: u32) -> u64 {
    ex(s, "motion.clip.create", json!({"name": name, "duration": duration}))["id"].as_u64().unwrap()
}

fn key(s: &mut Session, clip: u64, node: NodeId, prop: &str, time: u32, value: Value) {
    ex(s, "motion.keyframe.set", json!({"clip": clip, "node": node, "property": prop, "time": time, "value": value}));
}

fn value_at(s: &mut Session, clip: u64, time: f64, prop: &str) -> f64 {
    let r = ex(s, "motion.evaluate", json!({"clip": clip, "time": time}));
    r["values"].as_array().unwrap().iter().find(|v| v["property"] == prop).unwrap()["value"].as_f64().unwrap()
}

#[test]
fn keyframes_are_edited_with_commands_and_evaluated_between_and_at_their_ends() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    let c = clip(&mut s, "Slide in", 1000);
    key(&mut s, c, r, "x", 0, json!(0));
    key(&mut s, c, r, "x", 1000, json!(200));
    key(&mut s, c, r, "opacity", 0, json!(0));
    key(&mut s, c, r, "opacity", 500, json!(1));
    let (start, mid, end, past) =
        (value_at(&mut s, c, 0.0, "x"), value_at(&mut s, c, 500.0, "x"), value_at(&mut s, c, 1000.0, "x"), value_at(&mut s, c, 5000.0, "x"));
    assert!(start < mid && mid < end, "{start} {mid} {end}");
    assert_eq!((start, end, past), (0.0, 200.0, 200.0), "the ends are the keyframes' values and the clip holds its last value");
    assert_eq!(value_at(&mut s, c, 500.0, "opacity"), 1.0);
    // An easing shapes the segment that starts at its keyframe, and the ends stay exact.
    ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "x", "time": 0, "easing": "ease-in"}));
    let eased = value_at(&mut s, c, 500.0, "x");
    assert!(eased < mid, "ease-in lags behind linear: {eased} vs {mid}");
    assert_eq!((value_at(&mut s, c, 0.0, "x"), value_at(&mut s, c, 1000.0, "x")), (0.0, 200.0));
    // A keyframe moved changes the segment; the last one deleted takes its track with it.
    ex(&mut s, "motion.keyframe.move", json!({"clip": c, "node": r, "property": "x", "from": 1000, "to": 800}));
    assert_eq!(value_at(&mut s, c, 900.0, "x"), 200.0);
    ex(&mut s, "motion.keyframe.delete", json!({"clip": c, "node": r, "property": "opacity", "time": 0}));
    ex(&mut s, "motion.keyframe.delete", json!({"clip": c, "node": r, "property": "opacity", "time": 500}));
    let listed = ex(&mut s, "motion.list", json!({"clip": c}));
    assert_eq!(listed["clips"][0]["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(listed["clips"][0]["tracks"][0]["keyframes"][0]["easing"], "ease-in");
    // Easing forms: names, cubic-bezier text, an array and an object.
    for e in [json!("cubic-bezier(0.1, 0.2, 0.3, 1.4)"), json!([0.1, 0.2, 0.3, 1.0]), json!({"kind": "step", "steps": 4}), json!("steps(3, start)")] {
        ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "x", "time": 0, "easing": e}));
    }
    for bad in [json!("bounce"), json!("cubic-bezier(2, 0, 0, 1)"), json!([1, 2, 3]), json!({"kind": "step", "steps": 0}), json!(7)] {
        assert!(s.execute("motion.easing.set", &json!({"clip": c, "node": r, "property": "x", "time": 0, "easing": bad})).is_err(), "{bad}");
    }
}

#[test]
fn bad_input_is_refused_with_a_reason() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    let c = clip(&mut s, "A", 1000);
    let fails = |s: &mut Session, cmd: &str, p: Value| s.execute(cmd, &p).is_err();
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "x", "time": 1500, "value": 1})), "past the end");
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "x", "time": -1, "value": 1})));
    assert!(
        fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "strokeWeight", "time": 0, "value": 1})),
        "unknown property"
    );
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "fontSize", "time": 0, "value": 12})), "not a text layer");
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "x", "time": 0, "value": "red"})), "not a number");
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": r, "property": "fill", "time": 0, "value": 5})), "not a colour");
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": 999, "node": r, "property": "x", "time": 0, "value": 1})), "no such clip");
    assert!(fails(&mut s, "motion.keyframe.set", json!({"clip": c, "node": 99999, "property": "x", "time": 0, "value": 1})), "no such layer");
    assert!(fails(&mut s, "motion.clip.create", json!({"name": "a"})), "a name is unique ignoring case");
    assert!(fails(&mut s, "motion.clip.create", json!({"duration": 0})));
    assert!(fails(&mut s, "motion.clip.create", json!({"duration": 99999999})));
    assert!(fails(&mut s, "motion.track.add", json!({"clip": c, "node": r, "property": "fill", "time": 0})), "unknown parameter");
    // A clip is found by its name too, and a shorter clip than its last keyframe needs `trim`.
    key(&mut s, c, r, "x", 800, json!(5));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": "A"}))["clips"][0]["id"], c);
    assert!(fails(&mut s, "motion.clip.duration", json!({"clip": c, "duration": 500})));
    let r2 = ex(&mut s, "motion.clip.duration", json!({"clip": c, "duration": 500, "trim": true}));
    assert_eq!(r2["trimmed"], 1);
    assert!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["tracks"].as_array().unwrap().is_empty(), "the emptied track went too");
}

#[test]
fn evaluation_never_overwrites_the_layers_own_values() {
    let mut s = Session::new();
    let r = rect(&mut s, 10.0);
    ex(&mut s, "node.set", json!({"id": r, "props": {"fill": "#FF0000"}}));
    let c = clip(&mut s, "Move", 1000);
    key(&mut s, c, r, "x", 0, json!(10));
    key(&mut s, c, r, "x", 1000, json!(210));
    key(&mut s, c, r, "width", 0, json!(100));
    key(&mut s, c, r, "width", 1000, json!(300));
    key(&mut s, c, r, "fill", 0, json!("#FF0000"));
    key(&mut s, c, r, "fill", 1000, json!("#0000FF"));
    let before = s.doc().unwrap().clone();
    let row = ex(&mut s, "motion.evaluate", json!({"clip": c, "time": 500}));
    let x = row["values"].as_array().unwrap().iter().find(|v| v["property"] == "x").unwrap().clone();
    assert!(x["value"].as_f64().unwrap() > x["base"].as_f64().unwrap(), "the overlay is ahead of the base: {x}");
    assert_eq!(x["base"], 10.0, "the base is what the layer holds");
    assert_eq!(*s.doc().unwrap(), before, "evaluating changes nothing in the document");
    // The document as of a time has the values applied, and the original keeps its own.
    let at = crate::cmd::motion::document_at(s.doc().unwrap(), c, 500.0).unwrap();
    let n = at.node(r).unwrap();
    let (base_width, base_fills) = {
        let base = s.doc().unwrap().node(r).unwrap();
        (base.width, base.fills.clone())
    };
    assert!(n.width > base_width && n.width < 300.0, "{}", n.width);
    assert_ne!(n.fills, base_fills);
    assert_eq!(x_of(&mut s, r), 10.0);
    // At the start the overlay is the base; at the end it is the last keyframe.
    let start = crate::cmd::motion::document_at(s.doc().unwrap(), c, 0.0).unwrap();
    assert_eq!(start.node(r).unwrap().width, base_width);
    let end = crate::cmd::motion::document_at(s.doc().unwrap(), c, 1000.0).unwrap();
    assert_eq!(end.node(r).unwrap().width, 300.0);
    assert!(crate::cmd::motion::document_at(s.doc().unwrap(), 4242, 0.0).is_err());
}

#[test]
fn every_edit_is_one_undo_step() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    let c = clip(&mut s, "Undoable", 1000);
    key(&mut s, c, r, "x", 0, json!(0));
    key(&mut s, c, r, "x", 1000, json!(100));
    ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "x", "time": 0, "easing": "ease-out"}));
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["tracks"][0]["keyframes"][0]["easing"], "linear");
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["keyframeCount"], 1, "the second keyframe is gone");
    ex(&mut s, "edit.redo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["keyframeCount"], 2);
    ex(&mut s, "motion.clip.delete", json!({"clip": c}));
    assert!(ex(&mut s, "motion.list", json!({}))["clips"].as_array().unwrap().is_empty());
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": "Undoable"}))["clips"][0]["keyframeCount"], 2, "a deleted clip comes back whole");
    // Setting what is already there is no edit, so it adds no undo step.
    let depth = s.ds().unwrap().history.undo.len();
    key(&mut s, c, r, "x", 1000, json!(100));
    ex(&mut s, "motion.clip.rename", json!({"clip": c, "name": "Undoable"}));
    assert_eq!(s.ds().unwrap().history.undo.len(), depth);
}

#[test]
fn the_track_of_a_deleted_layer_is_orphaned_until_the_delete_is_undone() {
    let mut s = Session::new();
    let (a, b) = (rect(&mut s, 0.0), rect(&mut s, 200.0));
    let c = clip(&mut s, "Pair", 1000);
    for n in [a, b] {
        key(&mut s, c, n, "x", 0, json!(0));
        key(&mut s, c, n, "x", 1000, json!(50));
    }
    ex(&mut s, "edit.delete", json!({"ids": [a]}));
    let listed = ex(&mut s, "motion.list", json!({"clip": c}));
    let states: Vec<&str> = listed["clips"][0]["tracks"].as_array().unwrap().iter().map(|t| t["state"].as_str().unwrap()).collect();
    assert_eq!(states.len(), 2, "the track is kept");
    assert!(states.contains(&"orphaned") && states.contains(&"live"), "{states:?}");
    assert_eq!(listed["orphanedTracks"], 1);
    // The overlay skips it and the other layer still animates.
    let at = crate::cmd::motion::document_at(s.doc().unwrap(), c, 1000.0).unwrap();
    assert!(at.node(a).is_none() && at.node(b).is_some());
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({}))["orphanedTracks"], 0, "undoing the delete brings the animation back");
    ex(&mut s, "edit.delete", json!({"ids": [a]}));
    assert_eq!(ex(&mut s, "motion.prune", json!({}))["removed"], 1);
    assert_eq!(ex(&mut s, "motion.list", json!({}))["orphanedTracks"], 0);
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["trackCount"], 1);
    // A track of a deleted layer can still be removed by hand.
    ex(&mut s, "edit.undo", json!({}));
    ex(&mut s, "edit.undo", json!({}));
    ex(&mut s, "edit.delete", json!({"ids": [a]}));
    ex(&mut s, "motion.track.remove", json!({"clip": c, "node": a, "property": "x"}));
    assert_eq!(ex(&mut s, "motion.list", json!({}))["orphanedTracks"], 0);
}

fn fill_of_page_svg(s: &mut Session, extra: Value) -> (Value, String) {
    let mut p = json!({"format": "svg"});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let r = ex(s, "file.export", p);
    let text = String::from_utf8(base64_decode(r["data"].as_str().unwrap())).unwrap();
    (r, text)
}

fn base64_decode(s: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

#[test]
fn a_still_frame_exports_the_document_as_of_a_time_and_other_exports_say_they_do_not_animate() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    ex(&mut s, "node.set", json!({"id": r, "props": {"fill": "#FF0000"}}));
    let c = clip(&mut s, "Fade colour", 1000);
    key(&mut s, c, r, "fill", 0, json!("#FF0000"));
    key(&mut s, c, r, "fill", 1000, json!("#0000FF"));
    // A plain export is the layers at rest, and says the motion is left out.
    let (plain, svg_rest) = fill_of_page_svg(&mut s, json!({}));
    assert_eq!(plain["motionLoss"]["count"], 1);
    assert!(plain["motionWarning"].as_str().unwrap().contains("motion clip"));
    assert!(plain.get("motion").is_none());
    // A frame is the same export of the document as of that time.
    let (first, svg_start) = fill_of_page_svg(&mut s, json!({"motionClip": c, "motionTime": 0}));
    let (last, svg_end) = fill_of_page_svg(&mut s, json!({"motionClip": "Fade colour", "motionTime": 1000}));
    assert_eq!(svg_start, svg_rest, "the first frame is the layers at rest");
    assert_ne!(svg_end, svg_start, "the last frame has the other colour");
    assert_eq!((first["motion"]["still"].clone(), last["motion"]["clip"].clone()), (json!(true), json!(c)));
    // The only clip is the default; a clip that is not there is refused; the layer itself is untouched.
    assert_eq!(fill_of_page_svg(&mut s, json!({"motionTime": 1000})).1, svg_end);
    assert!(s.execute("file.export", &json!({"format": "svg", "motionClip": 77})).is_err());
    assert_eq!(fill_of_page_svg(&mut s, json!({})).1, svg_rest);
    // A raster still works the same way, and a whole-file format refuses a frame it would not hold.
    assert!(ex(&mut s, "file.export", json!({"format": "png", "motionTime": 500}))["motion"]["still"].as_bool().unwrap());
    assert!(s.execute("file.export", &json!({"format": "fig", "motionTime": 500})).is_err());
    // .fig and Penpot say the animation is left out.
    for format in ["fig", "penpot"] {
        let r = ex(&mut s, "file.export", json!({"format": format}));
        assert_eq!(r["motionLoss"]["count"], 1, "{format}");
        assert!(r["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("motion clip")), "{format}: {r}");
    }
    assert_eq!(ex(&mut s, "motion.loss", json!({}))["count"], 1);
    // A file without motion has nothing to report.
    let mut plain = Session::new();
    rect(&mut plain, 0.0);
    assert!(ex(&mut plain, "file.export", json!({"format": "svg"})).get("motionLoss").is_none());
    assert_eq!(ex(&mut plain, "motion.loss", json!({}))["count"], 0);
}

fn temp(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("reissbrett-motion-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("doc.figcraft").to_string_lossy().to_string()
}

#[test]
fn clips_survive_save_and_open_and_the_compatibility_copy_leaves_them_out_and_says_so() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    let c = clip(&mut s, "Kept", 750);
    ex(&mut s, "motion.clip.loop", json!({"clip": c, "loop": true}));
    key(&mut s, c, r, "rotation", 0, json!(0));
    key(&mut s, c, r, "rotation", 750, json!(90));
    ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "rotation", "time": 0, "easing": "cubic-bezier(0.2, 0, 0.1, 1)"}));
    let full = temp("full");
    ex(&mut s, "file.saveCopy", json!({"path": full}));
    let (back, _) = crate::cmd::file::load(&full).unwrap();
    assert_eq!(back.motion, s.doc().unwrap().motion);
    let mut reopened = Session::with_document(back);
    // The clip loops, so 750 ms wraps to its start: the check is a time inside it, where the easing shows too.
    let (before, after) = (value_at(&mut s, c, 400.0, "rotation"), value_at(&mut reopened, c, 400.0, "rotation"));
    assert!(after > 0.0 && after < 90.0, "{after}");
    assert_eq!(before, after, "the reopened document evaluates like the saved one");
    // The compatibility copy has none, says which it left out, and the open file keeps them.
    let compat = temp("compat");
    let r2 = ex(&mut s, "file.saveCopy", json!({"path": compat, "compat": true}));
    assert_eq!(r2["motionLoss"]["count"], 1);
    assert!(r2["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("motion clips")), "{r2}");
    assert!(crate::cmd::file::load(&compat).unwrap().0.motion.is_empty());
    assert_eq!(s.doc().unwrap().motion.len(), 1);
}

#[test]
fn clips_sync_between_people_and_one_person_undoes_only_their_own_edit() {
    use reissbrett_collab::sim::Sim;
    let mut base = Session::new();
    let r = rect(&mut base, 0.0);
    let mut sim = Sim::with_limits(base.doc().unwrap().clone(), 2, 7, 5, Limits::default()).unwrap();
    // Person 0 makes a clip with keyframes; person 1 makes another.
    let mut a = Session::with_document(sim.document(0).unwrap().clone());
    let ca = clip(&mut a, "From A", 1000);
    key(&mut a, ca, r, "x", 0, json!(0));
    key(&mut a, ca, r, "x", 1000, json!(80));
    assert!(sim.edit(0, a.doc().unwrap()).unwrap());
    let mut b = Session::with_document(sim.document(1).unwrap().clone());
    let cb = clip(&mut b, "From B", 500);
    assert!(sim.edit(1, b.doc().unwrap()).unwrap());
    sim.settle(&EngineRecompute, 100_000).unwrap();
    sim.converged().unwrap();
    for i in 0..2 {
        let names: Vec<&str> = sim.document(i).unwrap().motion.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"From A") && names.contains(&"From B"), "person {i}: {names:?}");
    }
    assert_ne!(ca, cb, "two people never make the same clip id");
    // Person 1 edits a keyframe of A's clip and undoes it; A's own edits stay.
    let mut b = Session::with_document(sim.document(1).unwrap().clone());
    ex(&mut b, "motion.easing.set", json!({"clip": ca, "node": r, "property": "x", "time": 0, "easing": "ease-in"}));
    assert!(sim.edit(1, b.doc().unwrap()).unwrap());
    sim.settle(&EngineRecompute, 100_000).unwrap();
    assert_eq!(sim.document(0).unwrap().motion_clip(ca).unwrap().tracks[0].keyframes[0].easing.name(), "ease-in");
    assert!(sim.undo(1, &EngineRecompute).unwrap());
    sim.settle(&EngineRecompute, 100_000).unwrap();
    sim.converged().unwrap();
    let doc = sim.document(0).unwrap();
    assert_eq!(doc.motion_clip(ca).unwrap().tracks[0].keyframes[0].easing.name(), "linear", "the undo took back the edit");
    assert_eq!(doc.motion_clip(ca).unwrap().tracks[0].keyframes.len(), 2, "and nothing else of A's clip");
    assert!(doc.motion_clip(cb).is_some());
}

#[test]
fn a_keyframe_is_duplicated_with_its_value_and_easing_in_one_undo_step() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    let c = clip(&mut s, "Copy", 1000);
    key(&mut s, c, r, "x", 100, json!(40));
    key(&mut s, c, r, "x", 900, json!(200));
    ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "x", "time": 100, "easing": "ease-out"}));
    let depth = s.ds().unwrap().history.undo.len();
    let copy = ex(&mut s, "motion.keyframe.duplicate", json!({"clip": c, "node": r, "property": "x", "time": 100, "to": 500}));
    assert_eq!((copy["value"].as_f64(), copy["easing"].as_str()), (Some(40.0), Some("ease-out")));
    let keys = ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["tracks"][0]["keyframes"].clone();
    let times: Vec<u64> = keys.as_array().unwrap().iter().map(|k| k["time"].as_u64().unwrap()).collect();
    assert_eq!(times, [100, 500, 900], "the copy sits between, in time order, and the original stays");
    assert_eq!(s.ds().unwrap().history.undo.len(), depth + 1);
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "motion.list", json!({"clip": c}))["clips"][0]["keyframeCount"], 2);
    for bad in [json!({"time": 300, "to": 400}), json!({"time": 100, "to": 1500}), json!({"time": 100})] {
        let mut p = json!({"clip": c, "node": r, "property": "x"});
        p.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        assert!(s.execute("motion.keyframe.duplicate", &p).is_err(), "{p}");
    }
}

#[test]
fn the_timeline_command_asks_the_window_for_the_clip_and_time_and_refuses_junk() {
    let mut s = Session::new();
    let c = clip(&mut s, "Shown", 2000);
    s.ui_requests.clear();
    ex(&mut s, "view.motion", json!({"clip": "shown", "time": 750}));
    let ask = s.ui_requests.iter().find(|r| r.kind == "panel.motion").expect("the window is asked for the timeline");
    assert_eq!((ask.data["clip"].as_u64(), ask.data["time"].as_f64()), (Some(c), Some(750.0)));
    ex(&mut s, "view.motion", json!({"on": false}));
    assert!(s.ui_requests.iter().any(|r| r.kind == "panel.motion" && r.data["on"] == false));
    assert!(s.execute("view.motion", &json!({"clip": "nope"})).is_err());
    assert!(s.execute("view.motion", &json!({"time": -5})).is_err());
    assert!(s.execute("view.motion", &json!({"time": "later"})).is_err());
}

fn first_solid(doc: &reissbrett_doc::Document, id: NodeId) -> reissbrett_color::Color {
    doc.node(id).unwrap().fills.iter().find_map(|p| p.solid_color()).unwrap()
}

#[test]
fn an_animated_value_wins_over_the_variable_bound_to_the_same_property() {
    let mut s = Session::new();
    let r = rect(&mut s, 0.0);
    ex(&mut s, "variable.createCollection", json!({"name": "T"}));
    for (name, kind, value) in [("brand", "color", json!("#FF0000")), ("wide", "number", json!(100)), ("see", "number", json!(100))] {
        ex(&mut s, "variable.create", json!({"collection": "T", "name": name, "type": kind, "value": value}));
    }
    for (field, variable) in [("fill", "brand"), ("width", "wide"), ("opacity", "see")] {
        ex(&mut s, "variable.bind", json!({"ids": [r], "field": field, "variable": variable}));
    }
    let c = clip(&mut s, "Tokens", 1000);
    key(&mut s, c, r, "fill", 0, json!("#FF0000"));
    key(&mut s, c, r, "fill", 1000, json!("#0000FF"));
    key(&mut s, c, r, "width", 0, json!(100));
    key(&mut s, c, r, "width", 1000, json!(300));
    key(&mut s, c, r, "opacity", 0, json!(1));
    key(&mut s, c, r, "opacity", 1000, json!(0.25));
    let rest = s.doc().unwrap().clone();
    let at = crate::cmd::motion::document_at(&rest, c, 1000.0).unwrap();
    assert_ne!(first_solid(&at, r), first_solid(&rest, r), "the bound fill is animated, not written back");
    assert!(at.node(r).unwrap().width > rest.node(r).unwrap().width);
    assert!(at.node(r).unwrap().opacity < rest.node(r).unwrap().opacity);
    // The layer itself keeps its binding and its own value.
    assert_eq!(*s.doc().unwrap(), rest);
    assert_eq!(rest.node(r).unwrap().bound.len(), 3);
}

#[test]
fn an_animated_fill_of_an_instance_layer_is_not_reset_by_the_sync_from_the_main() {
    let mut s = Session::new();
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 100, "height": 50})));
    let inner = idv(&ex(&mut s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 100, "height": 50, "parent": f, "props": {"fill": "#FF0000"}})));
    let card = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    let inst = idv(&ex(&mut s, "instance.create", json!({"component": card, "x": 300, "y": 0})));
    let copy = s.doc().unwrap().node(inst).unwrap().children[0];
    let c = clip(&mut s, "Tint", 1000);
    key(&mut s, c, copy, "fill", 0, json!("#FF0000"));
    key(&mut s, c, copy, "fill", 1000, json!("#0000FF"));
    let rest = s.doc().unwrap().clone();
    let at = crate::cmd::motion::document_at(&rest, c, 1000.0).unwrap();
    assert_ne!(first_solid(&at, copy), first_solid(&rest, copy));
    assert_eq!(first_solid(&at, inner), first_solid(&rest, inner), "the main is not touched");
}
