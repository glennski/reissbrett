//! The pointer's light on the dot grid: when it shows, where, and that it paints over nothing.

use egui::{Event, Pos2, Shape, pos2, vec2};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::{Value, json};

use super::*;
use crate::layers_drag_tests::Ui;

#[test]
fn a_move_lights_it_a_rest_fades_it_and_leaving_or_interacting_puts_it_out() {
    let mut g = Glow::default();
    let view = (1.0, 0.0, 0.0);
    let (a, b) = (pos2(10.0, 10.0), pos2(20.0, 10.0));
    let lit = |g: &mut Glow, now, at, interacting| follow(g, now, at, view, interacting).map(|l| l.1);
    // The first frame only learns the view.
    assert_eq!(lit(&mut g, 0.0, Some(a), false), None);
    assert_eq!(lit(&mut g, 0.01, Some(b), false), Some(1.0), "a move");
    assert_eq!(lit(&mut g, 0.15, Some(b), false), Some(1.0), "held 150 ms");
    let fading = lit(&mut g, 0.23, Some(b), false).unwrap();
    assert!(fading > 0.0 && fading < 1.0, "fading: {fading}");
    assert_eq!(lit(&mut g, 0.31, Some(b), false), None, "out after a further 140 ms");
    assert_eq!(lit(&mut g, 5.0, Some(b), false), None, "and stays out while the pointer rests");
    // Re-entry.
    assert_eq!(lit(&mut g, 6.0, Some(a), false), Some(1.0));
    assert_eq!(lit(&mut g, 6.01, None, false), None, "left the canvas");
    assert_eq!(lit(&mut g, 6.02, Some(a), false), Some(1.0), "came back");
    assert_eq!(lit(&mut g, 6.03, Some(b), true), None, "a button held");
    assert_eq!(lit(&mut g, 6.04, Some(b), false), None, "letting go without a move lights nothing");
    // A zoom or pan under a still pointer is no pointer movement.
    assert_eq!(lit(&mut g, 7.0, Some(a), false), Some(1.0));
    assert_eq!(follow(&mut g, 7.01, Some(a), (2.0, 0.0, 0.0), false), None);
}

/// The discs of the light in one frame's shapes.
fn discs(out: &egui::FullOutput) -> Vec<Pos2> {
    fn walk(s: &Shape, found: &mut Vec<Pos2>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, found)),
            Shape::Circle(c) if c.radius == 1.5 => found.push(c.center),
            _ => {}
        }
    }
    let mut found = Vec::new();
    out.shapes.iter().for_each(|s| walk(&s.shape, &mut found));
    found
}

/// One frame on a screen with `ppp` pixels per point.
fn frame(u: &mut Ui, ppp: f32, events: Vec<Event>) -> egui::FullOutput {
    let mut raw = egui::RawInput { events, ..Default::default() };
    raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
    u.frame_raw(raw)
}

/// A design file with a rectangle on it, rendered once.
fn canvas(ppp: f32) -> (Ui, egui::Rect) {
    let mut s = Session::new();
    let made = s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 96, "height": 96, "name": "Cover"})).unwrap();
    let id = NodeId(made["id"].as_u64().unwrap());
    s.execute("select.set", &json!({"ids": []})).unwrap();
    let mut u = Ui::new(s);
    u.app.session.execute("view.zoom100", &Value::Null).unwrap();
    settle(&mut u, ppp);
    let b = u.app.session.doc().unwrap().world_bounds(id).unwrap();
    let cover = egui::Rect::from_two_pos(u.app.to_screen(b.x0, b.y0), u.app.to_screen(b.x1, b.y1));
    (u, cover)
}

fn settle(u: &mut Ui, ppp: f32) {
    for _ in 0..200 {
        frame(u, ppp, vec![]);
        let scale = u.app.session.ds().unwrap().view.zoom * f64::from(ppp);
        if u.app.canvas.tex_view.as_ref().is_some_and(|v| v.scale == scale) && !u.app.canvas.tex_coarse {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for _ in 0..3 {
        frame(u, ppp, vec![]);
    }
}

#[test]
fn only_bare_dots_near_the_pointer_are_lit_and_nothing_is_rendered_again() {
    for ppp in [1.0, 2.0] {
        let (mut u, cover) = canvas(ppp);
        let at = cover.right_bottom() + vec2(10.0, 10.0);
        frame(&mut u, ppp, vec![Event::PointerMoved(at - vec2(5.0, 0.0))]);
        let seq = u.app.canvas.tex_seq;
        let lit = discs(&frame(&mut u, ppp, vec![Event::PointerMoved(at)]));
        assert!(lit.len() > 20, "{ppp}x: dots light up: {}", lit.len());
        assert!(lit.iter().all(|p| p.distance(at) < RADIUS + 1.0), "{ppp}x: within the radius only");
        assert!(lit.iter().all(|p| !cover.shrink(2.0).contains(*p)), "{ppp}x: no dot under the layer: {cover:?}");
        assert_eq!(u.app.canvas.tex_seq, seq, "{ppp}x: the canvas was not rendered again");
        // Resting: it goes out, and then no frame is asked for by it.
        for _ in 0..25 {
            frame(&mut u, ppp, vec![]);
        }
        assert!(discs(&frame(&mut u, ppp, vec![])).is_empty(), "{ppp}x: faded");
        assert!(u.app.canvas.glow.moved.is_none());
        // Over the panel on the left there is nothing.
        let left = u.app.canvas.rect.min.x;
        frame(&mut u, ppp, vec![Event::PointerMoved(pos2(left - 30.0, at.y))]);
        assert!(discs(&frame(&mut u, ppp, vec![Event::PointerMoved(pos2(left - 40.0, at.y))])).is_empty());
    }
}

#[test]
fn reduced_motion_the_preference_and_the_grid_off_keep_it_dark() {
    for command in ["pref.reduceMotion", "pref.dotHighlight", "pref.canvasDots"] {
        let (mut u, cover) = canvas(1.0);
        let on = command == "pref.reduceMotion";
        u.app.session.execute(command, &json!({"on": on})).unwrap();
        settle(&mut u, 1.0);
        let at = cover.right_bottom() + vec2(10.0, 10.0);
        u.frame(vec![Event::PointerMoved(at - vec2(5.0, 0.0))]);
        assert!(discs(&u.frame_output(vec![Event::PointerMoved(at)])).is_empty(), "{command}");
    }
}

#[test]
fn the_grid_keeps_about_24_points_between_its_dots_and_holds_a_level_around_the_boundary() {
    use crate::board_bar::dot_level;
    let mut level = None;
    let mut z = 0.02;
    while z < 64.0 {
        let (l, step, fade) = dot_level(z, level).unwrap();
        let gap = step * z;
        assert!((17.0..=36.0).contains(&gap), "{z}: {gap}");
        assert!((0.0..=1.0).contains(&fade));
        level = Some(l);
        z *= 1.03;
    }
    assert_eq!(dot_level(1.0, None).map(|d| (d.0, d.1, d.2)), Some((0, 24.0, 1.0)));
    assert_eq!(dot_level(4.0, None).map(|d| d.1), Some(6.0), "finer zoomed in");
    assert_eq!(dot_level(0.25, None).map(|d| d.1), Some(96.0), "coarser zoomed out");
    // Around the boundary the level that was shown stays.
    assert_eq!(dot_level(0.74, Some(0)).map(|d| d.0), Some(0));
    assert_eq!(dot_level(0.74, Some(1)).map(|d| d.0), Some(1));
    // Both sides of a change show the same dots: the ones in between are gone at the lower edge.
    assert_eq!(dot_level(17.5 / 24.0, Some(0)).map(|d| d.2), Some(0.0));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(dot_level(bad, None), None);
    }
}
