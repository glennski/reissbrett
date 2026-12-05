//! The Context tab and the cards on the canvas, driven through egui headless: the rail tab lists
//! every entry with the state its icon stands for, an entry opens in the one editor, typing is one
//! undo step, Show on canvas switches the page and brings the card into view, a bound card follows
//! its layer, and Save a copy says what a copy without context leaves out.

use egui::{Event, Pos2};
use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::LeftTab;
use crate::layers_drag_tests::Ui;

fn ex(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap()
}

/// The accessibility tree's node named `label`: its centre and description, if drawn.
fn node(u: &mut Ui, label: &str) -> Option<(Pos2, String)> {
    let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
    let n = tree.into_iter().map(|(_, n)| n).find(|n| n.label() == Some(label))?;
    let b = n.bounds()?;
    Some((Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32), n.description().unwrap_or_default().to_string()))
}

fn click(u: &mut Ui, at: Pos2) {
    u.button(at, true);
    u.button(at, false);
    u.frame(vec![]);
}

fn ui_with_entries() -> (Ui, [u64; 3], u64) {
    let mut s = Session::new();
    let f = ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 100, "name": "Hero"}))["id"].as_u64().unwrap();
    let rail = ex(&mut s, "context.add", json!({"title": "Principles", "markdown": "# Calm"}))["id"].as_u64().unwrap();
    let free = ex(&mut s, "context.add", json!({"title": "Tone", "markdown": "friendly", "x": 40, "y": 160}))["id"].as_u64().unwrap();
    let bound = ex(&mut s, "context.add", json!({"title": "Note", "markdown": "on the hero", "target": f}))["id"].as_u64().unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    (u, [rail, free, bound], f)
}

#[test]
fn the_rail_tab_lists_every_entry_and_names_its_state() {
    let (mut u, _, _) = ui_with_entries();
    let (tab, _) = node(&mut u, "Context").expect("a Context tab on the rail");
    click(&mut u, tab);
    assert_eq!(u.app.ui.left_tab, LeftTab::Context);
    let states: Vec<String> = ["Principles", "Tone", "Note"].iter().map(|n| node(&mut u, n).unwrap_or_else(|| panic!("{n} is listed")).1).collect();
    assert!(states[0] != states[1] && states[1] != states[2] && states[0] != states[2], "the three states read differently: {states:?}");
    assert!(states[2].contains("Hero"), "a bound entry names its layer: {}", states[2]);
}

#[test]
fn an_entry_opens_in_the_editor_and_typing_is_one_undo_step() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(u.app.inspect()["context"]["selected"], json!(rail));
    let before = u.app.session.ds().unwrap().history.undo.len();
    u.frame(vec![Event::Text(" and quiet".into())]);
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), before, "typing waits in the editor, not in the document");
    crate::context_panel::flush(&mut u.app);
    let doc = u.app.session.doc().unwrap();
    assert!(doc.context_entry(rail).unwrap().markdown.contains(" and quiet"));
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), before + 1, "one burst of typing is one undo step");
    ex(&mut u.app.session, "edit.undo", json!({}));
    assert_eq!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown, "# Calm");
}

#[test]
fn show_on_canvas_switches_the_page_and_brings_the_card_into_view() {
    let mut s = Session::new();
    let first = s.page().unwrap();
    let second = ex(&mut s, "page.add", json!({"name": "Other"}))["id"].as_u64().unwrap();
    ex(&mut s, "page.select", json!({"id": second}));
    let id = ex(&mut s, "context.add", json!({"title": "Far", "markdown": "x", "x": 5000, "y": 4000}))["id"].as_u64().unwrap();
    ex(&mut s, "page.select", json!({"id": first.0}));
    let mut u = Ui::new(s);
    assert_eq!(u.app.session.page().unwrap(), first);
    let ctx = u.ctx.clone();
    crate::context_panel::show_on_canvas(&mut u.app, &ctx, id);
    u.frame(vec![]);
    assert_eq!(u.app.session.page().unwrap().0, second, "the page of the card is shown");
    let at = u.app.to_screen(5000.0, 4000.0);
    assert!(u.app.canvas.rect.contains(at), "the card's corner is on the canvas: {at:?} in {:?}", u.app.canvas.rect);
    assert!(u.app.ui.context.flash.is_some_and(|f| f.0 == id), "the card is outlined for a moment");
}

#[test]
fn a_bound_card_follows_its_layer_and_the_entry_stays_when_the_layer_goes() {
    let (mut u, _, f) = ui_with_entries();
    let (before, _) = node(&mut u, "Note").expect("the bound card is on the canvas");
    ex(&mut u.app.session, "node.set", json!({"id": f, "props": {"x": 300}}));
    u.frame(vec![]);
    let (after, _) = node(&mut u, "Note").expect("still there");
    assert!(after.x > before.x + 50.0, "the card moved with its layer: {before:?} to {after:?}");
    ex(&mut u.app.session, "edit.delete", json!({"ids": [f]}));
    u.frame(vec![]);
    assert!(node(&mut u, "Note").is_none(), "the card left the canvas with its layer");
    u.app.ui.left_tab = LeftTab::Context;
    u.frame(vec![]);
    assert!(node(&mut u, "Note").is_some(), "the entry is still in the list");
    assert_eq!(u.app.session.doc().unwrap().context.len(), 3);
}

#[test]
fn the_menu_entry_adds_an_entry_and_opens_it_in_the_tab() {
    let mut u = Ui::new(Session::new());
    crate::menus::invoke(&mut u.app, "context.add");
    u.frame(vec![]);
    let doc = u.app.session.doc().unwrap();
    assert_eq!(doc.context.len(), 1);
    assert_eq!(u.app.ui.left_tab, LeftTab::Context);
    assert_eq!(u.app.inspect()["context"]["selected"], json!(doc.context[0].id));
}

#[test]
fn save_a_copy_asks_first_only_when_the_file_has_context() {
    let mut u = Ui::new(Session::new());
    u.app.save_copy_dialog();
    assert!(u.app.ui.context.copy.is_none(), "a file without context entries goes straight to the file picker");
    ex(&mut u.app.session, "context.add", json!({"title": "Tone"}));
    u.app.save_copy_dialog();
    assert!(u.app.ui.context.copy.is_some(), "with entries the dialog says what a copy leaves out first");
}

#[test]
fn typing_waiting_in_the_editor_lands_before_the_next_command() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u.frame(vec![Event::Text(" and quiet".into())]);
    assert_eq!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown, "# Calm", "still waiting in the editor");
    // Any other command (a save, an undo) goes through the app and sees the typing first.
    u.app.run("view.zoomIn", json!({}));
    assert!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown.contains(" and quiet"));
    assert_eq!(u.app.inspect()["context"]["pending"], json!(false));
}

#[test]
fn a_card_at_the_canvas_edge_stays_inside_the_canvas() {
    let mut s = Session::new();
    ex(&mut s, "context.add", json!({"title": "Edge", "markdown": "x", "x": 0, "y": 0}));
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let canvas = u.app.canvas.rect;
    // Pan so that the card's corner sits 100 points inside the right edge, so that its 232 point width would cross it of the canvas.
    let p = u.app.to_page(egui::pos2(canvas.max.x - 100.0, canvas.min.y + 60.0));
    let id = u.app.session.doc().unwrap().context[0].id;
    ex(&mut u.app.session, "context.move", json!({"id": id, "x": p.x, "y": p.y}));
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(node(&mut u, "Edge").is_some(), "the card is drawn");
    let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
    let n = tree.into_iter().map(|(_, n)| n).find(|n| n.label() == Some("Edge")).unwrap();
    let b = n.bounds().unwrap();
    assert!(b.x1 as f32 <= canvas.max.x + 1.0, "the card ends inside the canvas: {b:?} in {canvas:?}");
}
