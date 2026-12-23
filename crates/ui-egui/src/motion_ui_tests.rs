//! The motion timeline, driven through egui headless: opening it with `view.motion`, the preview
//! that overlays the clip's values without touching the layers' own, the keyboard on the playhead and
//! on keyframes, the keyframe button, and the panel with no clip, an empty clip or a deleted layer.

use egui::{Event, Key, Modifiers};
use reissbrett_doc::{MotionProp, MotionValue, NodeId};
use reissbrett_engine::Session;
use reissbrett_engine::cmd::motion as engine;
use serde_json::{Value, json};

use crate::layers_drag_tests::Ui;
use crate::motion_panel::{KeyAction, KeyRef, key_action, toggle_key};

fn id(v: Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

fn press(u: &mut Ui, key: Key, modifiers: Modifiers) {
    u.frame(vec![
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers },
        Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers },
    ]);
}

fn settle(u: &mut Ui) {
    for _ in 0..3 {
        u.frame(vec![]);
    }
}

/// A rectangle at x = 0 and a one-second clip that moves it to x = 200.
fn setup() -> (Ui, NodeId, u64) {
    let mut s = Session::new();
    let r = id(s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 30})).unwrap());
    let c = s.execute("motion.clip.create", &json!({"name": "Slide", "duration": 1000})).unwrap()["id"].as_u64().unwrap();
    s.execute("motion.keyframe.set", &json!({"clip": c, "node": r, "property": "x", "time": 0, "value": 0})).unwrap();
    s.execute("motion.keyframe.set", &json!({"clip": c, "node": r, "property": "x", "time": 1000, "value": 200})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
    (Ui::new(s), r, c)
}

fn own_x(u: &Ui, r: NodeId) -> f64 {
    match engine::base_value(u.app.session.doc().unwrap(), r, MotionProp::X) {
        Some(MotionValue::Number(n)) => n,
        other => panic!("no x: {other:?}"),
    }
}

fn key_times(u: &Ui, c: u64, r: NodeId) -> Vec<u32> {
    let doc = u.app.session.doc().unwrap();
    doc.motion_clip(c).and_then(|c| c.track(r, "x")).map(|t| t.keyframes.iter().map(|k| k.time).collect()).unwrap_or_default()
}

fn open(u: &mut Ui, params: Value) {
    u.app.run("view.motion", params);
    settle(u);
}

#[test]
fn the_preview_shows_the_clip_at_the_playhead_and_stopping_leaves_the_layers_as_they_were() {
    let (mut u, r, c) = setup();
    let before = u.app.session.execute("node.get", &json!({"id": r})).unwrap();
    let clips_before = u.app.session.execute("motion.list", &json!({})).unwrap();
    open(&mut u, json!({"on": true, "clip": c, "time": 500}));
    assert!(u.app.ui.motion.open && u.app.ui.motion.preview);
    let base = u.app.session.ds().unwrap().doc.clone();
    let shown = u.app.ui.motion.preview_doc(&base).expect("the preview has a copy of the document as of the playhead");
    let animated = match engine::base_value(&shown, r, MotionProp::X) {
        Some(MotionValue::Number(n)) => n,
        other => panic!("no x in the preview: {other:?}"),
    };
    assert!(animated > own_x(&u, r), "the preview is ahead of the layer's own value: {animated}");
    assert_eq!(u.app.session.execute("node.get", &json!({"id": r})).unwrap(), before, "the preview never writes to the layers");
    // Playing moves the playhead and still leaves the layers alone.
    press(&mut u, Key::Space, Modifiers::NONE);
    assert!(u.app.ui.motion.playing);
    u.advance_clock(1.0);
    u.frame(vec![]);
    u.frame(vec![]);
    assert_eq!(u.app.session.execute("node.get", &json!({"id": r})).unwrap(), before);
    // Closing returns to the layers' own values: no preview copy, and the properties compare equal.
    open(&mut u, json!({"on": false}));
    let base = u.app.session.ds().unwrap().doc.clone();
    assert!(u.app.ui.motion.preview_doc(&base).is_none());
    assert!(!u.app.ui.motion.playing && !u.app.ui.motion.preview);
    assert_eq!(u.app.session.execute("node.get", &json!({"id": r})).unwrap(), before);
    assert_eq!(u.app.session.execute("motion.list", &json!({})).unwrap(), clips_before, "the clip is as it was");
}

#[test]
fn every_preview_copy_has_a_number_of_its_own_for_the_canvas_to_tell_them_apart() {
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c, "time": 200}));
    let base = u.app.session.ds().unwrap().doc.clone();
    let (_, first) = u.app.ui.motion.preview_copy(&base).expect("a copy at 200 ms");
    open(&mut u, json!({"on": true, "clip": c, "time": 700}));
    let (_, second) = u.app.ui.motion.preview_copy(&base).expect("a copy at 700 ms");
    assert_ne!(first, second, "a new copy must not look like the old one to the canvas, whatever its address");
    let ds = u.app.session.ds().unwrap();
    assert_eq!(u.app.canvas_document(ds).2, Some(second), "the canvas's render key carries the number");
}

#[test]
fn an_edit_while_previewing_is_not_drawn_from_a_stale_copy() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c, "time": 500}));
    u.app.session.execute("node.set", &json!({"ids": [r], "y": 77})).unwrap();
    let base = u.app.session.ds().unwrap().doc.clone();
    // Either there is no copy yet or it was made from this very document; never one from before the edit.
    if let Some(copy) = u.app.ui.motion.preview_doc(&base) {
        assert_eq!(engine::base_value(&copy, r, MotionProp::Y), engine::base_value(&base, r, MotionProp::Y));
    }
    settle(&mut u);
    let base = u.app.session.ds().unwrap().doc.clone();
    let copy = u.app.ui.motion.preview_doc(&base).expect("the copy is made again from the edited document");
    assert_eq!(engine::base_value(&copy, r, MotionProp::Y), engine::base_value(&base, r, MotionProp::Y));
}

#[test]
fn the_keyboard_moves_the_playhead_and_the_time_is_read_out() {
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    assert!(u.app.ui.motion.has_focus, "the shortcut puts the keyboard on the playhead");
    let start = u.app.ui.motion.time;
    press(&mut u, Key::ArrowRight, Modifiers::NONE);
    let one = u.app.ui.motion.time;
    assert!(one > start, "an arrow moves the playhead on: {start} -> {one}");
    assert!(u.app.ui.motion.live, "a move from the keyboard is announced");
    press(&mut u, Key::ArrowRight, Modifiers::SHIFT);
    assert!(u.app.ui.motion.time - one > one - start, "Shift takes a bigger step");
    press(&mut u, Key::ArrowRight, Modifiers::COMMAND);
    assert_eq!(u.app.ui.motion.time, 1000.0, "Cmd/Ctrl jumps to the next keyframe");
    press(&mut u, Key::Home, Modifiers::NONE);
    assert_eq!(u.app.ui.motion.time, 0.0);
    press(&mut u, Key::End, Modifiers::NONE);
    assert_eq!(u.app.ui.motion.time, 1000.0);
}

#[test]
fn the_keyframe_button_adds_updates_and_removes_a_keyframe_at_the_playhead() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c, "time": 400}));
    let doc = u.app.session.ds().unwrap().doc.clone();
    assert_eq!(key_action(&doc, doc.motion_clip(c).unwrap(), r, "x", 400), KeyAction::Add);
    toggle_key(&mut u.app, c, r, "x");
    assert_eq!(key_times(&u, c, r), vec![0, 400, 1000]);
    assert_eq!(u.app.ui.motion.selected, Some(KeyRef { node: r, property: "x".into(), time: 400 }));
    // The new key holds the layer's own value, so the same button takes it away again.
    toggle_key(&mut u.app, c, r, "x");
    assert_eq!(key_times(&u, c, r), vec![0, 1000]);
    // A key that differs from the layer's own value is updated, not removed.
    u.app.session.execute("motion.keyframe.set", &json!({"clip": c, "node": r, "property": "x", "time": 400, "value": 90})).unwrap();
    let doc = u.app.session.ds().unwrap().doc.clone();
    assert_eq!(key_action(&doc, doc.motion_clip(c).unwrap(), r, "x", 400), KeyAction::Update);
    toggle_key(&mut u.app, c, r, "x");
    assert_eq!(key_times(&u, c, r), vec![0, 400, 1000]);
    let doc = u.app.session.ds().unwrap().doc.clone();
    assert_eq!(key_action(&doc, doc.motion_clip(c).unwrap(), r, "x", 400), KeyAction::Remove);
    assert_eq!(own_x(&u, r), 0.0, "the layer's own value was not touched by any of it");
}

#[test]
fn a_keyframe_is_moved_duplicated_and_deleted_with_the_keyboard() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c, "time": 0}));
    let key = KeyRef { node: r, property: "x".into(), time: 1000 };
    u.app.ui.motion.selected = Some(key.clone());
    u.app.ui.motion.focus_key = Some(key);
    settle(&mut u);
    press(&mut u, Key::ArrowLeft, Modifiers::ALT);
    let moved = key_times(&u, c, r);
    assert_eq!(moved.len(), 2, "a move keeps both keys: {moved:?}");
    assert!(moved[1] < 1000, "Alt+arrow moves the keyframe earlier: {moved:?}");
    settle(&mut u);
    u.app.session.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(key_times(&u, c, r), vec![0, 1000], "a move is one undo step");
    // Duplicate to the playhead, then delete it again.
    u.app.ui.motion.selected = Some(KeyRef { node: r, property: "x".into(), time: 1000 });
    u.app.ui.motion.focus_key = u.app.ui.motion.selected.clone();
    u.app.ui.motion.time = 500.0;
    settle(&mut u);
    press(&mut u, Key::D, Modifiers::COMMAND);
    assert_eq!(key_times(&u, c, r), vec![0, 500, 1000], "Cmd/Ctrl+D copies the key to the playhead");
    settle(&mut u);
    press(&mut u, Key::Delete, Modifiers::NONE);
    assert!(key_times(&u, c, r).len() < 3, "Delete takes the focused keyframe away");
}

#[test]
fn a_file_without_a_clip_an_empty_clip_and_a_deleted_layer_each_draw_without_failing() {
    // No clip: the panel opens, shows its empty state and has nothing to preview.
    let mut s = Session::new();
    let r = id(s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 30})).unwrap());
    let mut u = Ui::new(s);
    open(&mut u, json!({"on": true}));
    assert!(u.app.ui.motion.open && u.app.ui.motion.clip.is_none());
    let base = u.app.session.ds().unwrap().doc.clone();
    assert!(u.app.ui.motion.preview_doc(&base).is_none());
    // A clip with no keyframes: it is picked, the playhead moves, and the preview equals the layers.
    let c = u.app.session.execute("motion.clip.create", &json!({"name": "Empty", "duration": 800})).unwrap()["id"].as_u64().unwrap();
    settle(&mut u);
    assert_eq!(u.app.ui.motion.clip, Some(c));
    press(&mut u, Key::ArrowRight, Modifiers::NONE);
    assert!(u.app.ui.motion.time > 0.0);
    u.app.session.execute("motion.keyframe.set", &json!({"clip": c, "node": r, "property": "x", "time": 0, "value": 5})).unwrap();
    u.app.session.execute("motion.keyframe.set", &json!({"clip": c, "node": r, "property": "x", "time": 800, "value": 50})).unwrap();
    settle(&mut u);
    // The layer goes away: its track is orphaned, still listed, and the panel keeps drawing.
    u.app.session.execute("select.set", &json!({"ids": [r]})).unwrap();
    u.app.run("edit.delete", json!({}));
    settle(&mut u);
    let doc = u.app.session.ds().unwrap().doc.clone();
    let track = doc.motion_clip(c).and_then(|c| c.track(r, "x")).expect("the track is kept");
    assert_ne!(doc.motion_track_state(track), reissbrett_doc::MotionTrackState::Live);
    u.app.run("edit.undo", json!({}));
    settle(&mut u);
    let doc = u.app.session.ds().unwrap().doc.clone();
    let track = doc.motion_clip(c).and_then(|c| c.track(r, "x")).expect("the track survives the undo");
    assert_eq!(doc.motion_track_state(track), reissbrett_doc::MotionTrackState::Live);
}

#[test]
fn the_timeline_follows_the_file_it_is_shown_for() {
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c, "time": 300}));
    assert_eq!(u.app.ui.motion.clip, Some(c));
    // Deleting the clip leaves the panel with no clip to name, and no preview.
    u.app.session.execute("motion.clip.delete", &json!({"clip": c})).unwrap();
    settle(&mut u);
    assert_eq!(u.app.ui.motion.clip, None);
    let base = u.app.session.ds().unwrap().doc.clone();
    assert!(u.app.ui.motion.preview_doc(&base).is_none());
    assert!(!u.app.ui.motion.playing);
}

/// The labels of the AccessKit tree a screen reader would get now.
fn labels(u: &mut Ui) -> Vec<String> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
    nodes.into_iter().filter_map(|(_, n)| n.label().map(str::to_string)).collect()
}

#[test]
fn the_guidance_of_an_empty_timeline_is_in_the_accessibility_tree() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 30})).unwrap();
    let mut u = Ui::new(s);
    open(&mut u, json!({"on": true}));
    assert!(labels(&mut u).iter().any(|l| l.contains("no motion clip yet")), "the painted guidance is read out");
    let c = u.app.session.execute("motion.clip.create", &json!({"name": "Empty", "duration": 800})).unwrap()["id"].as_u64().unwrap();
    open(&mut u, json!({"on": true, "clip": c}));
    assert!(labels(&mut u).iter().any(|l| l.contains("no keyframes yet")), "the empty clip's guidance is read out");
}

#[test]
fn what_the_exports_leave_out_is_in_the_timeline_without_a_hover() {
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    let note = labels(&mut u).into_iter().find(|l| l.contains("do not animate")).expect("the footer names what exports leave out");
    assert!(note.contains("motion clip"), "with the engine's note in full: {note}");
}

/// The AccessKit nodes a screen reader would get now: name, role and where each is drawn.
fn nodes(u: &mut Ui) -> Vec<(String, egui::accesskit::Role, egui::Rect)> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let update = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
    update
        .nodes
        .into_iter()
        .filter_map(|(_, n)| {
            let b = n.bounds()?;
            let rect = egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32));
            Some((n.label().or(n.value())?.to_string(), n.role(), rect))
        })
        .collect()
}

fn bounds_named(u: &mut Ui, name: &str) -> egui::Rect {
    nodes(u).into_iter().find(|(l, ..)| l.starts_with(name)).unwrap_or_else(|| panic!("no node named {name}")).2
}

/// Select the keyframe of the rectangle's x track at `time` the way a click on it does.
fn select_key(u: &mut Ui, r: NodeId, time: u32) {
    u.app.ui.motion.selected = Some(KeyRef { node: r, property: "x".into(), time });
    settle(u);
}

#[test]
fn selecting_a_keyframe_leaves_the_time_axis_where_it_was() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    let before = bounds_named(&mut u, "Playhead");
    select_key(&mut u, r, 1000);
    let after = bounds_named(&mut u, "Playhead");
    assert_eq!(before, after, "a keyframe that moves under the pointer cannot be dragged to the time it is dragged to");
}

#[test]
fn a_dragged_keyframe_lands_at_the_time_under_the_pointer() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    let ruler = bounds_named(&mut u, "Playhead");
    let key = bounds_named(&mut u, "Rectangle · X, keyframe at 1.000 s");
    // The axis is the ruler without the 16 points at each end; half a second is in its middle.
    let axis_x = |ms: f32| ruler.min.x + 16.0 + (ruler.width() - 32.0) * ms / 1000.0;
    let (from, to) = (key.center(), egui::pos2(axis_x(500.0), key.center().y));
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    u.frame(vec![Event::PointerMoved(from)]);
    u.frame(vec![button(from, true)]);
    u.frame(vec![Event::PointerMoved(egui::pos2((from.x + to.x) / 2.0, from.y))]);
    u.frame(vec![Event::PointerMoved(to)]);
    u.frame(vec![button(to, false)]);
    settle(&mut u);
    let times = key_times(&u, c, r);
    assert_eq!(times.len(), 2, "the key moved, none was added or lost: {times:?}");
    assert!(times[1].abs_diff(500) <= 40, "the key lands under the pointer at 500 ms: {times:?}");
}

/// The easing of the keyframe of the rectangle's x track at `time`.
fn easing_at(u: &Ui, c: u64, r: NodeId, time: u32) -> reissbrett_geom::Easing {
    let doc = u.app.session.doc().unwrap();
    doc.motion_clip(c).and_then(|c| c.track(r, "x")).and_then(|t| t.key_at(time)).map(|k| k.easing).expect("the keyframe is there")
}

fn segment_into_1000(c: u64, r: NodeId) -> crate::motion_easing::Target {
    crate::motion_easing::Target { clip: c, node: r, property: "x".into(), time: 0, to: 1000, name: "Rectangle / X".into() }
}

#[test]
fn the_inspector_names_the_transition_picker_and_the_popover_keeps_its_parts_in_the_window() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    select_key(&mut u, r, 1000);
    let all = nodes(&mut u);
    let picker = all.iter().find(|(l, role, _)| *role == egui::accesskit::Role::ComboBox && l.starts_with("Easing"));
    assert!(picker.is_some(), "the kind picker is named by what it sets: {:?}", all.iter().map(|(l, ..)| l.as_str()).collect::<Vec<_>>());
    crate::motion_easing::open(&mut u.app, segment_into_1000(c, r), reissbrett_geom::Easing::Linear);
    settle(&mut u);
    let window = u.ctx.content_rect();
    let all = nodes(&mut u);
    for part in ["Curve handle 1", "Curve handle 2", "X1", "Y1", "X2", "Y2", "Curve:", "Apply", "Reset"] {
        let b = all.iter().find(|(l, ..)| l.starts_with(part)).unwrap_or_else(|| panic!("no {part} in the tree")).2;
        assert!(window.contains_rect(b), "{part} at {b:?} is outside the window {window:?}");
    }
}

#[test]
fn a_curve_in_the_popover_is_written_by_apply_and_by_nothing_else() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    select_key(&mut u, r, 1000);
    crate::motion_easing::open(&mut u.app, segment_into_1000(c, r), reissbrett_geom::Easing::Linear);
    u.app.ui.motion.easing.draft = Some(reissbrett_geom::Easing::EaseOut);
    settle(&mut u);
    assert_eq!(easing_at(&u, c, r, 0), reissbrett_geom::Easing::Linear, "a draft is only drawn, not written");
    // Closing drops the draft.
    u.app.ui.motion.easing.close();
    settle(&mut u);
    assert_eq!(easing_at(&u, c, r, 0), reissbrett_geom::Easing::Linear);
    // Apply writes it, to the segment's start (the keyframe before the selected one), as one undo step.
    crate::motion_easing::open(&mut u.app, segment_into_1000(c, r), reissbrett_geom::Easing::Linear);
    u.app.ui.motion.easing.draft = Some(reissbrett_geom::Easing::EaseOut);
    settle(&mut u);
    let at = bounds_named(&mut u, "Apply").center();
    let button = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    u.frame(vec![Event::PointerMoved(at)]);
    u.frame(vec![button(true)]);
    u.frame(vec![button(false)]);
    settle(&mut u);
    assert_eq!(easing_at(&u, c, r, 0), reissbrett_geom::Easing::EaseOut, "Apply wrote the draft to the keyframe the segment starts at");
    assert_eq!(easing_at(&u, c, r, 1000), reissbrett_geom::Easing::Linear, "the selected keyframe's own easing is the next segment's");
    assert!(u.app.ui.motion.easing.open.is_none(), "Apply closes the popover");
    u.app.session.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(easing_at(&u, c, r, 0), reissbrett_geom::Easing::Linear, "one undo takes it back");
}

/// The vertical lines drawn in the violet of the playhead at its width, as their lengths.
fn playhead_lines(u: &mut Ui) -> Vec<f32> {
    fn walk(shape: &egui::Shape, accent: egui::Color32, out: &mut Vec<f32>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, accent, out)),
            egui::Shape::LineSegment { points, stroke } if stroke.color == accent && stroke.width == 1.5 && points[0].x == points[1].x => {
                out.push((points[1].y - points[0].y).abs());
            }
            _ => {}
        }
    }
    let accent = crate::theme::Tokens::get(&u.ctx).motion;
    let out = u.frame_output(vec![]);
    let mut lines = Vec::new();
    out.shapes.iter().for_each(|s| walk(&s.shape, accent, &mut lines));
    lines
}

#[test]
fn the_playhead_does_not_run_through_the_guidance_of_a_clip_without_tracks() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 30})).unwrap();
    let c = s.execute("motion.clip.create", &json!({"name": "Empty", "duration": 800})).unwrap()["id"].as_u64().unwrap();
    let mut u = Ui::new(s);
    open(&mut u, json!({"on": true, "clip": c}));
    let empty = playhead_lines(&mut u);
    assert!(!empty.is_empty(), "the playhead is drawn on the ruler");
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    let with_tracks = playhead_lines(&mut u);
    assert!(empty.iter().all(|e| with_tracks.iter().all(|t| e < t)), "it is shorter than over tracks: {empty:?} against {with_tracks:?}");
}

#[test]
fn a_keyframe_picked_with_the_pointer_takes_the_keyboard() {
    let (mut u, r, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    let at = bounds_named(&mut u, "Rectangle · X, keyframe at 1.000 s").center();
    let button = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    u.frame(vec![Event::PointerMoved(at)]);
    u.frame(vec![button(true)]);
    u.frame(vec![button(false)]);
    settle(&mut u);
    assert_eq!(u.app.ui.motion.selected.as_ref().map(|k| k.time), Some(1000), "the click selected it");
    press(&mut u, Key::ArrowLeft, Modifiers::ALT);
    let times = key_times(&u, c, r);
    assert!(times[1] < 1000, "Alt+arrow moves the keyframe that was clicked: {times:?}");
}

/// Whether the time display of the header is a live region now.
fn time_is_live(u: &mut Ui) -> bool {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let (_, time) = nodes.into_iter().find(|(_, n)| n.label().is_some_and(|l| l.contains(" of 1.000 s"))).expect("the time display is in the tree");
    time.live().is_some_and(|l| l != egui::accesskit::Live::Off)
}

#[test]
fn a_move_of_the_playhead_from_the_keyboard_is_a_live_region_and_one_from_the_pointer_is_not() {
    let (mut u, _, c) = setup();
    open(&mut u, json!({"on": true, "clip": c}));
    press(&mut u, Key::ArrowRight, Modifiers::NONE);
    assert!(time_is_live(&mut u), "a keyboard jump is read out");
    u.app.ui.motion.time = 700.0;
    u.app.ui.motion.live = false;
    assert!(!time_is_live(&mut u), "a scrub or playback does not make the display chatter");
}

/// A save dialog that answers with a path in a folder of the test's own.
struct SaveInto(std::path::PathBuf);

impl crate::Services for SaveInto {
    fn pick_save(&mut self, _title: &str, name: &str, _exts: &[&str]) -> crate::DialogFuture {
        Box::pin(std::future::ready(Some(self.0.join(name))))
    }
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reissbrett-motion-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_gif_is_written_off_the_ui_thread_and_said_when_done() {
    let (mut u, _, c) = setup();
    let dir = folder("dialog");
    u.app.services = Box::new(SaveInto(dir.clone()));
    crate::motion_export::save(&mut u.app, serde_json::json!({"format": "gif", "clip": c, "fps": 10}), "Slide.gif".into());
    for _ in 0..500 {
        u.frame(vec![]);
        if u.app.ui.toast.as_ref().is_some_and(|t| t.0.contains("Slide.gif")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let said = u.app.ui.toast.as_ref().map(|t| t.0.clone());
    assert!(said.as_deref().is_some_and(|t| t.contains("Slide.gif")), "{said:?}");
    assert!(std::fs::read(dir.join("Slide.gif")).unwrap().starts_with(b"GIF89a"));
    assert!(u.app.ui.motion_export.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_control_request_for_a_video_is_answered_when_the_file_is_written() {
    use crate::control::ControlRequest;
    let (mut u, _, _) = setup();
    let (inside, outside) = (folder("inside"), folder("outside"));
    let roots =
        std::sync::Arc::new(reissbrett_engine::file_access::Roots::new(&[inside.display().to_string()], &[inside.display().to_string()]).unwrap());
    let request = |u: &mut Ui, path: &std::path::Path| {
        let (reply, rx) = std::sync::mpsc::channel();
        let params = serde_json::json!({"command": "motion.export", "params": {"path": path.to_string_lossy(), "fps": 10}});
        let roots = Some(roots.clone());
        u.app.control_queue.push(ControlRequest { id: 1.into(), method: "engine.execute".into(), params, reply, state: Default::default(), roots });
        // The window's own frame routes a request for it, after that frame's tick.
        u.frame(vec![]);
        rx
    };
    let rx = request(&mut u, &outside.join("no.mp4"));
    assert!(rx.try_recv().unwrap().result.is_err(), "outside the request's folders: refused at once");
    assert!(u.app.ui.motion_export.is_none());

    let rx = request(&mut u, &inside.join("slide.mp4"));
    // Taken on, not answered: the frames are drawn on a thread of their own.
    assert!(u.app.ui.motion_export.is_some() && rx.try_recv().is_err());
    let mut reply = None;
    for _ in 0..500 {
        u.frame(vec![]);
        if let Ok(r) = rx.try_recv() {
            reply = Some(r.result);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(reply.unwrap().unwrap()["frames"], 10);
    assert!(inside.join("slide.mp4").exists() && !outside.join("no.mp4").exists());
    for dir in [inside, outside] {
        std::fs::remove_dir_all(dir).unwrap();
    }
}
