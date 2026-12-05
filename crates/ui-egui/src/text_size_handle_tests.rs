//! The text size handle's keyboard and screen reader control (RSB-125), driven through egui
//! headless with the AccessKit tree on: a slider named "Font size" while one unlocked text is
//! selected, stepped by the arrows when it has the keyboard and by assistive increment and
//! decrement; every step is one undo step; none while the text is locked or among several.

use egui::accesskit::{Action, ActionRequest, NodeId as AkId, Role, TreeId};
use egui::{Event, Key, Modifiers};
use reissbrett_doc::{NodeId, NodeKind};
use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::layers_drag_tests::Ui;

fn scene() -> (Ui, NodeId) {
    let mut s = Session::new();
    let r = s.execute("text.create", &json!({"text": "Hello", "x": 100, "y": 100, "props": {"fontSize": 40, "lineHeight": 48}})).unwrap();
    let id = reissbrett_engine::params::id_of(&r["id"]).unwrap();
    s.execute("select.set", &json!({"ids": [id]})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    (u, id)
}

fn font_size(u: &Ui, id: NodeId) -> f64 {
    match &u.app.session.doc().unwrap().node(id).unwrap().kind {
        NodeKind::Text(t) => t.style.font_size,
        _ => panic!("text"),
    }
}

/// The "Font size" slider's node id and numeric value, if the tree has one.
fn slider(u: &mut Ui) -> Option<(AkId, f64)> {
    let tree = u.frame_output(vec![]).platform_output.accesskit_update?;
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Font size"))
        .map(|(i, n)| (*i, n.numeric_value().unwrap_or(f64::NAN)))
}

fn action(a: Action, target: AkId) -> Event {
    Event::AccessKitActionRequest(ActionRequest { action: a, target_tree: TreeId::ROOT, target_node: target, data: None })
}

fn key(k: Key, modifiers: Modifiers) -> Event {
    Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers }
}

#[test]
fn the_handle_is_a_slider_with_the_size_as_its_value() {
    let (mut u, id) = scene();
    let (_, v) = slider(&mut u).expect("a Font size slider while one text is selected");
    assert_eq!(v, font_size(&u, id));
}

#[test]
fn arrows_on_the_focused_handle_step_the_size_one_undo_step_each() {
    let (mut u, id) = scene();
    let (node, _) = slider(&mut u).unwrap();
    u.frame(vec![action(Action::Focus, node)]);
    u.frame(vec![key(Key::ArrowUp, Modifiers::NONE)]);
    assert!(font_size(&u, id) > 40.0, "up makes it bigger");
    let up = font_size(&u, id);
    u.frame(vec![key(Key::ArrowDown, Modifiers::SHIFT)]);
    assert!(font_size(&u, id) < up - 5.0, "Shift steps by more than one pixel");
    u.app.run("edit.undo", Value::Null);
    assert_eq!(font_size(&u, id), up, "one undo step takes back one key press");
}

#[test]
fn assistive_increment_and_decrement_step_the_size() {
    let (mut u, id) = scene();
    let (node, _) = slider(&mut u).unwrap();
    u.frame(vec![action(Action::Increment, node)]);
    let bigger = font_size(&u, id);
    assert!(bigger > 40.0);
    u.frame(vec![action(Action::Decrement, node)]);
    assert_eq!(font_size(&u, id), 40.0);
}

#[test]
fn no_slider_for_a_locked_text_or_several_texts() {
    let (mut u, id) = scene();
    u.app.run("node.set", json!({"ids": [id], "props": {"locked": true}}));
    u.frame(vec![]);
    assert!(slider(&mut u).is_none(), "a locked text has no size control");
    u.app.run("node.set", json!({"ids": [id], "props": {"locked": false}}));
    let r = u.app.run("text.create", json!({"text": "Two", "x": 100, "y": 300})).unwrap();
    let other = reissbrett_engine::params::id_of(&r["id"]).unwrap();
    u.app.run("select.set", json!({"ids": [id, other]}));
    u.frame(vec![]);
    assert!(slider(&mut u).is_none(), "nor a multi-selection");
}

#[test]
fn the_canvas_shortcuts_stay_on_while_the_handle_has_the_keyboard() {
    let (mut u, id) = scene();
    let (node, _) = slider(&mut u).unwrap();
    u.frame(vec![action(Action::Focus, node)]);
    u.frame(vec![key(Key::ArrowUp, Modifiers::NONE)]);
    u.frame(vec![key(Key::ArrowUp, Modifiers::NONE)]);
    assert_eq!(font_size(&u, id), 42.0);
    assert!(u.ctx.memory(|m| m.focused()).is_some(), "the slider has the keyboard");
    assert!(!crate::a11y::field_focused(&u.ctx), "and the canvas shortcuts are not switched off");
    // Undo from the control that made the step.
    u.frame(vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(font_size(&u, id), 41.0, "Cmd/Ctrl+Z undoes the last step from the slider");
}

#[test]
fn a_step_at_the_limit_says_so_instead_of_failing_in_the_log() {
    let (mut u, id) = scene();
    u.app.run("node.set", json!({"ids": [id], "props": {"fontSize": 1}}));
    let (node, _) = slider(&mut u).unwrap();
    u.app.ui.toast = None;
    u.frame(vec![action(Action::Decrement, node)]);
    let said = u.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(said.contains("smallest"), "the stop is shown: {said:?}");
    assert_eq!(font_size(&u, id), 1.0);
    assert!(u.app.ui.last_error.is_none(), "it is a notice, not a failed command");
}

#[test]
fn f6_on_the_canvas_moves_the_keyboard_onto_the_slider_and_shift_f6_back() {
    let (mut u, id) = scene();
    slider(&mut u).unwrap();
    let canvas = crate::a11y::canvas_id(&u.ctx).expect("the canvas was drawn");
    u.ctx.memory_mut(|m| m.request_focus(canvas));
    u.frame(vec![]);
    u.frame(vec![key(Key::F6, Modifiers::NONE)]);
    u.frame(vec![]);
    let (node, _) = slider(&mut u).unwrap();
    assert_ne!(u.ctx.memory(|m| m.focused()), Some(canvas), "F6 left the canvas");
    // The arrows now step the size, as with the assistive Focus action.
    u.frame(vec![key(Key::ArrowUp, Modifiers::NONE)]);
    assert!(font_size(&u, id) > 40.0, "the slider has the keyboard (node {node:?})");
    u.frame(vec![key(Key::F6, Modifiers::SHIFT)]);
    u.frame(vec![]);
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(canvas), "Shift+F6 gives the canvas the keyboard back");
}
