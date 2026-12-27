//! A paint whose colour is bound to a variable shows the variable's name in a chip; a click or the
//! keyboard on it opens a picker to change it: the only paint of a list the style picker (styles
//! and colour variables), one of several the variable picker for that paint. Either marks the
//! variable the paint uses now and opens scrolled to it.

use egui::accesskit::{Role, Toggled};
use egui::{Event, Key, Modifiers, Pos2, pos2};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;

/// A selected rectangle with `fills` solid fills, the top one bound to the colour variable
/// "text/secondary" (beside "text/primary").
fn bound_rect(fills: usize) -> (Ui, NodeId) {
    let mut s = Session::new();
    let r = NodeId(s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 40})).unwrap()["id"].as_u64().unwrap());
    for _ in 1..fills {
        s.execute("fill.add", &json!({"ids": [r]})).unwrap();
    }
    s.execute("variable.createCollection", &json!({"name": "Theme"})).unwrap();
    s.execute("variable.create", &json!({"collection": "Theme", "name": "text/primary", "type": "color", "value": "#000000"})).unwrap();
    let v = s.execute("variable.create", &json!({"collection": "Theme", "name": "text/secondary", "type": "color", "value": "#808080"})).unwrap();
    let key = if fills == 1 { "fill".to_string() } else { format!("fills/{}/color", fills - 1) };
    s.execute("variable.bind", &json!({"ids": [r], "field": key, "variable": v["id"]})).unwrap();
    s.execute("select.set", &json!({"ids": [r]})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    (u, r)
}

fn nodes(u: &mut Ui) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
    u.frame(vec![]);
    u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes
}

/// The middle of the chip showing the variable `name`: the Fill chip's value is the whole name, a
/// Selection colors chip's label is (it is named by the text it draws). Where both show the name,
/// the Fill chip is meant: the update lists its nodes in no order.
fn chip(u: &mut Ui, name: &str) -> Pos2 {
    let nodes = nodes(u);
    let chips = || nodes.iter().map(|(_, n)| n).filter(|n| n.role() == Role::ComboBox);
    let n = chips()
        .find(|n| n.value() == Some(name))
        .or_else(|| chips().find(|n| n.label() == Some(name)))
        .unwrap_or_else(|| panic!("no chip showing {name:?}"));
    let b = n.bounds().expect("bounds");
    pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
}

/// Whether the open picker's row of the variable `name` is marked as the one in use.
fn marked(u: &mut Ui, name: &str) -> bool {
    let nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let row = nodes.iter().map(|(_, n)| n).find(|n| n.role() == Role::RadioButton && n.label() == Some(name));
    row.unwrap_or_else(|| panic!("no picker row {name:?}")).toggled() == Some(Toggled::True)
}

/// The open picker's row of the variable `name` and the search field above its list, as
/// `(row top, row bottom, search bottom)`.
fn row_under_search(u: &mut Ui, name: &str) -> (f64, f64, f64) {
    let nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let row = nodes.iter().map(|(_, n)| n).find(|n| n.role() == Role::RadioButton && n.label() == Some(name)).expect("the row");
    let search = nodes.iter().map(|(_, n)| n).find(|n| n.role() == Role::TextInput).expect("the search field");
    let (r, s) = (row.bounds().expect("row bounds"), search.bounds().expect("search bounds"));
    (r.y0, r.y1, s.y1)
}

fn click(u: &mut Ui, p: Pos2) {
    u.button(p, true);
    u.button(p, false);
    u.frame(vec![]);
}

#[test]
fn the_chip_of_the_only_fill_opens_the_style_picker() {
    let (mut u, _) = bound_rect(1);
    let p = chip(&mut u, "text/secondary");
    click(&mut u, p);
    assert!(u.app.ui.style_picker.is_some(), "the style picker opens");
    assert!(!crate::variable_ui::picker_open(&u.ctx));
    assert!(marked(&mut u, "text/secondary"), "the variable in use is marked");
    assert!(!marked(&mut u, "text/primary"));
}

#[test]
fn the_chip_of_one_of_several_fills_opens_the_variable_picker_and_changes_only_that_fill() {
    let (mut u, r) = bound_rect(2);
    let before = u.app.session.doc().unwrap().node(r).unwrap().clone();
    let p = chip(&mut u, "text/secondary");
    click(&mut u, p);
    assert!(crate::variable_ui::picker_open(&u.ctx), "the variable picker opens");
    assert!(u.app.ui.style_picker.is_none());
    assert_eq!(u.app.session.doc().unwrap().node(r).unwrap().bound, before.bound, "opening it changes nothing");
    assert!(marked(&mut u, "text/secondary"), "the variable in use is marked");
    assert!(!marked(&mut u, "text/primary"));
    // Picking another variable rebinds that paint and leaves the other one as it was.
    let other = nodes(&mut u)
        .iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::RadioButton && n.label() == Some("text/primary"))
        .and_then(|n| n.bounds())
        .map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
        .expect("the other variable's row");
    click(&mut u, other);
    let n = u.app.session.doc().unwrap().node(r).unwrap().clone();
    assert_eq!(n.bound.len(), 1, "one binding: {:?}", n.bound);
    assert_ne!(n.bound, before.bound, "the paint follows the picked variable");
    assert_eq!(n.fills[0], before.fills[0], "the fill below is left alone");
}

#[test]
fn the_keyboard_opens_the_picker_from_the_chip() {
    let (mut u, _) = bound_rect(1);
    let press = |u: &mut Ui, key| {
        let ev = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        u.frame(vec![ev(true), ev(false)]);
    };
    // F6 goes to the Design panel, Tab walks its controls to the chip (named by its text), Enter opens it.
    u.frame(vec![Event::Key { key: Key::F6, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    let mut reached = false;
    for _ in 0..200 {
        if crate::a11y::focused_name(&u.ctx) == "secondary" {
            reached = true;
            break;
        }
        press(&mut u, Key::Tab);
    }
    assert!(reached, "Tab reaches the chip");
    press(&mut u, Key::Enter);
    u.frame(vec![]);
    assert!(u.app.ui.style_picker.is_some(), "Enter on the chip opens the style picker");
    assert!(marked(&mut u, "text/secondary"));
}

#[test]
fn the_picker_opens_scrolled_to_the_variable_in_use() {
    let (mut u, _) = bound_rect(1);
    for i in 0..40 {
        u.app.run("style.create", json!({"type": "paint", "name": format!("Swatch {i:02}"), "value": "#00ff00"}));
    }
    let p = chip(&mut u, "text/secondary");
    click(&mut u, p);
    u.frame(vec![]);
    let (top, bottom, search) = row_under_search(&mut u, "text/secondary");
    assert!(top > search && bottom < search + 360.0, "the row in use is in view below the search field: {top}..{bottom}, search ends at {search}");
    assert!(marked(&mut u, "text/secondary"));
}

#[test]
fn the_chip_of_the_page_background_opens_the_variable_picker() {
    let mut s = Session::new();
    s.execute("variable.createCollection", &json!({"name": "Theme"})).unwrap();
    s.execute("variable.create", &json!({"collection": "Theme", "name": "canvas/base", "type": "color", "value": "#101010"})).unwrap();
    let v = s.execute("variable.create", &json!({"collection": "Theme", "name": "canvas/alt", "type": "color", "value": "#202020"})).unwrap();
    let page = s.page().unwrap();
    s.execute("variable.bind", &json!({"ids": [page], "field": "background", "variable": v["id"]})).unwrap();
    s.execute("select.set", &json!({"ids": []})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let p = chip(&mut u, "canvas/alt");
    click(&mut u, p);
    assert!(crate::variable_ui::picker_open(&u.ctx), "the variable picker opens");
    assert!(marked(&mut u, "canvas/alt"));
    assert!(!marked(&mut u, "canvas/base"));
}

#[test]
fn a_selection_colors_chip_opens_the_picker_and_changes_only_its_own_rows_paints() {
    let mut s = Session::new();
    let mut ids = Vec::new();
    for color in ["#ff0000", "#0000ff"] {
        let v = s.execute("shape.rectangle", &json!({"width": 40, "height": 40, "props": {"fill": color}})).unwrap();
        ids.push(NodeId(v["id"].as_u64().unwrap()));
    }
    s.execute("variable.createCollection", &json!({"name": "Theme"})).unwrap();
    s.execute("variable.create", &json!({"collection": "Theme", "name": "text/primary", "type": "color", "value": "#000000"})).unwrap();
    let v = s.execute("variable.create", &json!({"collection": "Theme", "name": "text/secondary", "type": "color", "value": "#808080"})).unwrap();
    s.execute("variable.bind", &json!({"ids": [ids[1]], "field": "fill", "variable": v["id"]})).unwrap();
    s.execute("select.set", &json!({"ids": ids})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let (red, blue) = (u.app.session.doc().unwrap().node(ids[0]).unwrap().clone(), u.app.session.doc().unwrap().node(ids[1]).unwrap().clone());
    let p = chip(&mut u, "text/secondary");
    click(&mut u, p);
    assert!(u.app.ui.style_picker.is_some(), "the chip of a row bound to a variable opens the picker");
    assert!(marked(&mut u, "text/secondary"), "the variable in use is marked");
    assert!(!marked(&mut u, "text/primary"));
    let other = nodes(&mut u)
        .iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::RadioButton && n.label() == Some("text/primary"))
        .and_then(|n| n.bounds())
        .map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
        .expect("the other variable's row");
    click(&mut u, other);
    let doc = u.app.session.doc().unwrap();
    assert_ne!(doc.node(ids[1]).unwrap().bound, blue.bound, "the row's paints follow the picked variable");
    assert_eq!(doc.node(ids[0]).unwrap().bound, red.bound, "the other row keeps what it had");
    assert_eq!(doc.node(ids[0]).unwrap().fills, red.fills);
}

/// The texts a frame painted, one galley each.
fn painted(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, usize)> {
    fn walk(s: &egui::epaint::Shape, out: &mut Vec<(String, usize)>) {
        match s {
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::epaint::Shape::Text(t) => out.push((t.galley.text().to_owned(), t.galley.rows.len())),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out
}

/// A name no chip or picker row holds, even on the wide test screen.
fn long_name() -> String {
    format!("brand/primary-200-{}the-end", "with-a-much-longer-name-than-a-row-has-room-for-".repeat(5))
}

/// The two-fill rectangle of [`bound_rect`] with its top fill moved onto the variable [`long_name`].
fn long_name_rect() -> Ui {
    let (mut u, r) = bound_rect(2);
    let v = u.app.run("variable.create", json!({"collection": "Theme", "name": long_name(), "type": "color", "value": "#ff0000"})).unwrap();
    u.app.run("variable.bind", json!({"ids": [r], "field": "fills/1/color", "variable": v["id"]}));
    u.frame(vec![]);
    u
}

#[test]
fn a_long_variable_name_in_the_chip_takes_two_lines_and_keeps_both_ends() {
    let mut u = long_name_rect();
    let shown = painted(&u.frame_output(vec![]).shapes);
    let chip = shown
        .iter()
        .find(|(t, _)| t.starts_with("primar") && t.contains('…'))
        .unwrap_or_else(|| panic!("the chip's name is shortened with an ellipsis: {shown:?}"));
    assert!(chip.0.ends_with("end"), "the end of the name stays: {}", chip.0);
    assert!(chip.1 > 1, "the name uses a second line before it is cut: {}", chip.0);
}

#[test]
fn a_long_variable_name_in_the_picker_is_shortened_in_the_middle_and_shown_whole_on_hover() {
    let mut u = long_name_rect();
    let long = long_name();
    let p = chip(&mut u, &long);
    click(&mut u, p);
    assert!(crate::variable_ui::picker_open(&u.ctx));
    let shown = painted(&u.frame_output(vec![]).shapes);
    let row = shown.iter().find(|(t, _)| t.starts_with("brand/") && t.contains('…')).expect("the picker row's name is shortened with an ellipsis");
    assert!(row.0.ends_with("end"), "both ends stay: {}", row.0);
    // The row is the radio button of the whole name; hovering it names the variable in full.
    let at = nodes(&mut u)
        .iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::RadioButton && n.label() == Some(long.as_str()))
        .and_then(|n| n.bounds())
        .map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
        .expect("the long name's row");
    u.frame(vec![Event::PointerMoved(at)]);
    let mut hovered = Vec::new();
    for _ in 0..90 {
        hovered = painted(&u.frame_output(vec![]).shapes);
    }
    assert!(hovered.iter().any(|(t, _)| *t == long), "the tooltip carries the whole name");
}
