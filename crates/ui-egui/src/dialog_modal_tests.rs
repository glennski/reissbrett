//! Modal dialogs and tool windows, drawn headless: a dialog keeps the pointer and the keys from
//! the file behind it and keeps the keyboard inside until Escape; a tool window does neither
//! (RSB-38).

use egui::{Event, Key, Modifiers, Pos2};
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;

fn press(u: &mut Ui, key: Key) {
    for pressed in [true, false] {
        u.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
    }
}

fn click(u: &mut Ui, p: Pos2) {
    u.button(p, true);
    u.button(p, false);
    u.frame(vec![]);
}

/// One rectangle in the middle of the view, nothing selected; returns where it is on screen.
fn setup() -> (Ui, Pos2) {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 200, "height": 200})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
    let mut u = Ui::new(s);
    u.app.run("view.zoomToFit", json!({}));
    for _ in 0..5 {
        u.frame(vec![]);
    }
    let at = u.app.canvas.rect.center();
    (u, at)
}

fn selected(u: &Ui) -> usize {
    u.app.session.selection().len()
}

fn view(u: &Ui) -> (f64, f64, f64) {
    let v = &u.app.session.ds().unwrap().view;
    (v.cx, v.cy, v.zoom)
}

#[test]
fn a_dialog_keeps_the_pointer_and_keys_from_the_file_until_escape() {
    let (mut u, canvas) = setup();
    // Beside the About window, over the rectangle.
    click(&mut u, canvas);
    assert_eq!(selected(&u), 1, "the canvas takes a click");
    u.app.ui.about = true;
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let outside = Pos2::new(u.app.canvas.rect.min.x + 30.0, u.app.canvas.rect.min.y + 30.0);
    click(&mut u, outside);
    assert_eq!(selected(&u), 1, "a click beside the dialog doesn't reach the canvas");
    press(&mut u, Key::Delete);
    assert_eq!(u.app.session.doc().unwrap().node(u.app.session.page().unwrap()).unwrap().children.len(), 1, "nor do the keys");
    let before = view(&u);
    u.frame(vec![
        Event::PointerMoved(outside),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        },
    ]);
    for _ in 0..5 {
        u.frame(vec![]);
    }
    assert_eq!(view(&u), before, "nor the wheel");
    let mut reached = std::collections::HashSet::new();
    for _ in 0..30 {
        press(&mut u, Key::Tab);
        if let Some(r) = u.ctx.memory(|m| m.focused()).and_then(|id| u.ctx.read_response(id)) {
            assert!(r.layer_id.order != egui::Order::Background, "Tab stays in the dialog");
            reached.insert(r.id);
        }
    }
    assert!(reached.len() > 1, "Tab walks the dialog's controls: {}", reached.len());
    press(&mut u, Key::Escape);
    assert!(!u.app.ui.about, "Escape closes it");
    assert_eq!(selected(&u), 1, "and only it");
    u.frame(vec![]);
    press(&mut u, Key::Delete);
    assert_eq!(selected(&u), 0, "then the keys are the editor's again");
}

#[test]
fn a_tool_window_leaves_the_canvas_usable() {
    let (mut u, canvas) = setup();
    crate::menus::invoke(&mut u.app, "edit.findReplace");
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert!(u.app.ui.find.is_some());
    click(&mut u, canvas);
    assert_eq!(selected(&u), 1, "the canvas takes a click beside Find and replace");
}

#[test]
fn preferences_are_modal_and_escape_leaves_the_window_behind_open() {
    let (mut u, canvas) = setup();
    crate::menus::invoke(&mut u.app, "edit.findReplace");
    u.frame(vec![]);
    u.app.ui.preferences = true;
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let corner = Pos2::new(u.app.canvas.rect.min.x + 4.0, u.app.canvas.rect.max.y - 4.0);
    click(&mut u, corner);
    click(&mut u, canvas);
    assert_eq!(selected(&u), 0, "nothing behind Preferences is clicked");
    press(&mut u, Key::Escape);
    assert!(!u.app.ui.preferences, "the first Escape closes Preferences");
    assert!(u.app.ui.find.is_some(), "not the tool window behind it");
}
