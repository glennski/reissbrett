//! Reordering variables in the Local variables window by dragging a row's handle: dropping below the
//! last row moves the variable last, as one undo step, and Escape ends the drag with the order as it
//! was.

use egui::{Event, Key, Modifiers, Pos2};
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, text_center, texts};

fn window() -> Ui {
    let mut s = Session::new();
    s.execute("variable.createCollection", &json!({"name": "Theme"})).unwrap();
    for n in ["a", "b", "c"] {
        s.execute("variable.create", &json!({"collection": "Theme", "name": n, "type": "number", "value": 1})).unwrap();
    }
    let mut u = Ui::new(s);
    u.app.ui.variables = Some(Default::default());
    settle(&mut u);
    u
}

fn settle(u: &mut Ui) {
    for _ in 0..6 {
        u.frame(vec![]);
    }
}

/// The variables' names in their stored order.
fn order(u: &Ui) -> Vec<String> {
    u.app.session.doc().unwrap().variables.variables.iter().map(|v| v.name.clone()).collect()
}

/// The middle of the drag handle of the row naming `name`: its slot sits before the type marker,
/// 34 points left of where the names (and the header's Name) start.
fn handle(u: &mut Ui, name: &str) -> Pos2 {
    let shapes = flat(&u.frame_output(vec![]).shapes);
    let row = text_center(&shapes, name);
    let (_, at, _) = texts(&shapes).into_iter().find(|(t, ..)| t == "Name").expect("the table's header");
    Pos2::new(at.x - 34.0, row.y)
}

/// Where a drop lands below the last row.
fn below_the_rows(u: &mut Ui, from: Pos2) -> Pos2 {
    let last = text_center(&flat(&u.frame_output(vec![]).shapes), "c");
    Pos2::new(from.x + 100.0, last.y + 14.0)
}

#[test]
fn dragging_a_handle_below_the_last_row_moves_the_variable_last_in_one_undo_step() {
    let mut u = window();
    let from = handle(&mut u, "a");
    let to = below_the_rows(&mut u, from);
    u.frame(vec![Event::PointerMoved(from)]);
    u.drag_to(from, to);
    u.button(to, false);
    settle(&mut u);
    assert_eq!(order(&u), ["b", "c", "a"]);
    u.app.session.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(order(&u), ["a", "b", "c"]);
}

#[test]
fn escape_ends_a_drag_and_the_release_moves_nothing() {
    let mut u = window();
    let from = handle(&mut u, "a");
    let to = below_the_rows(&mut u, from);
    u.frame(vec![Event::PointerMoved(from)]);
    u.drag_to(from, to);
    u.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    u.button(to, false);
    settle(&mut u);
    assert_eq!(order(&u), ["a", "b", "c"]);
    assert!(u.app.ui.variables.is_some(), "Escape ended the drag and did not close the window");
}
