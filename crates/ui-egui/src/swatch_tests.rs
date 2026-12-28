//! The round colour swatch in the app (RSB-64): its size and hit area, the gradient stops, the ring
//! on the colour in use, the binding mark, and the keyboard coming back from the picker.

use egui::accesskit::{Action, ActionRequest, Node, NodeId as AccessId, Role, TreeId};
use egui::{Event, Key, Modifiers, Rect, Shape, pos2};
use reissbrett_color::{Color, Gradient, GradientKind, Paint, PaintKind};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::theme::Tokens;

/// Two rectangles, the first selected: red, so "On this page" offers the colour in use.
fn setup() -> (Ui, NodeId) {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).expect("a file");
    let mut make = |x: i32, fill: &str| {
        let v = s.execute("shape.rectangle", &json!({"x": x, "y": 0, "width": 40, "height": 40, "props": {"fill": fill}})).expect("a layer");
        NodeId(v["id"].as_u64().expect("an id"))
    };
    let a = make(0, "#FF0000");
    make(60, "#0000FF");
    s.execute("select.set", &json!({"ids": [a]})).expect("selected");
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    settle(&mut u);
    (u, a)
}

fn settle(u: &mut Ui) {
    for _ in 0..4 {
        u.frame(vec![]);
    }
}

fn tree(u: &mut Ui) -> (Vec<(AccessId, Node)>, AccessId) {
    let update = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
    (update.nodes, update.focus)
}

/// The colour wells named `label`, with their bounds.
fn wells(u: &mut Ui, label: &str) -> Vec<(AccessId, Rect)> {
    tree(u)
        .0
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ColorWell && n.label() == Some(label))
        .map(|(id, n)| {
            let b = n.bounds().expect("bounds");
            (id, Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32)))
        })
        .collect()
}

fn key(u: &mut Ui, key: Key) {
    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    u.frame(vec![event(true), event(false)]);
    settle(u);
}

fn shapes(u: &mut Ui) -> Vec<Shape> {
    let out = u.frame_output(vec![]);
    crate::live_tests::flat(&out.shapes)
}

/// The small filled dots of the binding mark.
fn marks(u: &mut Ui, within: Rect) -> usize {
    let t = Tokens::get(&u.ctx);
    shapes(u).iter().filter(|s| matches!(s, Shape::Circle(c) if c.radius == 3.0 && c.fill == t.text && within.contains(c.center))).count()
}

#[test]
fn a_swatch_opens_the_picker_from_the_keyboard_and_escape_gives_it_the_keyboard_back() {
    let (mut u, _) = setup();
    let (swatch, bounds) = *wells(&mut u, "Edit colour").first().expect("the fill row's swatch");
    assert!(bounds.width() >= 28.0 && bounds.height() >= 28.0, "hit area {bounds:?}");
    u.frame(vec![Event::AccessKitActionRequest(ActionRequest { action: Action::Focus, target_tree: TreeId::ROOT, target_node: swatch, data: None })]);
    settle(&mut u);
    key(&mut u, Key::Enter);
    assert!(u.app.ui.picker.is_some(), "Enter opens the picker");
    // The colours of the page: round swatches that answer to more than they show.
    let page = wells(&mut u, "Color");
    assert!(page.len() >= 2, "both colours of the page are offered: {page:?}");
    assert!(page.iter().all(|(_, r)| r.width() >= 28.0 && r.height() >= 28.0), "{page:?}");
    // One ring, around the red in use (read once the popover has faded in).
    for _ in 0..30 {
        u.frame(vec![]);
    }
    let t = Tokens::get(&u.ctx);
    let rings = shapes(&mut u).iter().filter(|s| matches!(s, Shape::Circle(c) if c.radius == 14.5 && c.stroke.color == t.text)).count();
    assert!(rings >= 1, "the colour in use is ringed");
    key(&mut u, Key::Escape);
    assert!(u.app.ui.picker.is_none(), "Escape closes it");
    assert_eq!(tree(&mut u).1, swatch, "and the swatch that opened it has the keyboard again");
}

#[test]
fn gradient_stops_are_named_swatches_on_the_bar() {
    let (mut u, a) = setup();
    let gradient = PaintKind::Gradient(Gradient::default_for(GradientKind::Linear, Color::BLACK));
    let paint = Paint { kind: gradient, ..Paint::solid(Color::BLACK) };
    u.app.set_props(&[a], json!({"fills": [paint]}));
    u.app.ui.picker = Some(crate::colorpicker::PickerTarget::Paint { fills: true, index: 0, ids: vec![a] });
    settle(&mut u);
    let (first, second) = (wells(&mut u, "Stop 1"), wells(&mut u, "Stop 2"));
    assert_eq!((first.len(), second.len()), (1, 1));
    assert!(first[0].1.width() >= 28.0 && first[0].1.center().x < second[0].1.center().x, "{first:?} {second:?}");
}

#[test]
fn a_swatch_bound_to_a_variable_or_a_style_carries_a_mark() {
    let (mut u, a) = setup();
    let (_, swatch) = wells(&mut u, "Edit colour")[0];
    assert_eq!(marks(&mut u, swatch), 0, "a plain colour has none");
    u.app.run("variable.createCollection", json!({"name": "Theme"}));
    let v = u.app.run("variable.create", json!({"collection": "Theme", "name": "brand", "type": "color", "value": "#00FF00"})).expect("a variable");
    u.app.run("variable.bind", json!({"ids": [a], "field": "fill", "variable": v["id"]}));
    settle(&mut u);
    let (_, swatch) = wells(&mut u, "Edit colour")[0];
    assert_eq!(marks(&mut u, swatch), 1, "the variable");

    let (mut u, a) = setup();
    u.app.run("style.create", json!({"type": "paint", "name": "Brand", "from": a}));
    let style = u.app.session.doc().expect("a file").node(a).expect("the layer").styles.fill.clone();
    assert!(style.is_some(), "a style created from a layer is applied to it");
    settle(&mut u);
    let (_, swatch) = wells(&mut u, "Edit colour")[0];
    assert_eq!(marks(&mut u, swatch), 1, "the style");
}
