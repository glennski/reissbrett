//! The redesigned shell and shared controls (RSB-140, RSB-144): a nested surface's radius is its
//! outer's less the inset, the workspace floats inside a gutter below the top bar and beside the
//! rail, a panel's surface sits inset in its pane, and the shared controls keep their one height
//! and do not paint past their edges at narrow widths. Relations, not exact pixel values.

use egui::{Pos2, RawInput, Rect, vec2};
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::theme::{self, WORKSPACE_INSET};
use crate::{layers, tabs, widgets};

#[test]
fn a_nested_radius_is_the_outer_less_the_inset_and_never_past_half_the_edge() {
    let outer = f32::from(theme::RADIUS_WORKSPACE);
    // The workspace's clip and its panels' surfaces share a centre of curvature.
    assert_eq!(theme::concentric_radius(outer, WORKSPACE_INSET, 1000.0), f32::from(theme::RADIUS_PANEL));
    // An inset past the radius leaves a square corner, never a negative radius.
    assert_eq!(theme::concentric_radius(8.0, 12.0, 1000.0), 0.0);
    // A short element keeps its ends round without overlapping them.
    assert!(theme::concentric_radius(outer, 0.0, 16.0) <= 8.0);
    // The outline and what it holds are one family: smaller inside, down to the control radius.
    const { assert!(theme::RADIUS_CONTROL < theme::RADIUS_PANEL && theme::RADIUS_PANEL < theme::RADIUS_WORKSPACE) };
}

/// The editor shell, English and mirrored: the canvas is in the workspace, which is below the top
/// bar and inside the gutter on the window's other sides.
#[test]
fn the_workspace_floats_inside_a_gutter_below_the_top_bar() {
    for mirrored in [false, true] {
        let mut s = Session::new();
        s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
        let mut u = Ui::new(s);
        u.app.ui.mirrored = mirrored;
        u.frame(vec![]);
        u.frame(vec![]);
        let canvas = u.app.canvas.rect;
        assert!(canvas.min.y >= tabs::HEIGHT, "mirrored {mirrored}: the canvas starts at {}", canvas.min.y);
        assert!(canvas.max.y <= u.screen.y - WORKSPACE_INSET, "mirrored {mirrored}: the canvas ends at {}", canvas.max.y);
        let (start, end) = (canvas.min.x, canvas.max.x);
        // The rail's width includes the gutter on its side.
        let rail = layers::RAIL_WIDTH - WORKSPACE_INSET;
        let (outer_start, outer_end) = if mirrored { (WORKSPACE_INSET, u.screen.x - rail) } else { (rail, u.screen.x) };
        assert!(start >= outer_start + WORKSPACE_INSET, "mirrored {mirrored}: the canvas starts at {start}");
        assert!(end <= outer_end - WORKSPACE_INSET, "mirrored {mirrored}: the canvas ends at {end}");
    }
}

/// A panel's visible surface is inset from its pane on every side but the one facing the canvas, so its rounded corners follow
/// the workspace's.
#[test]
fn a_panels_surface_is_inset_from_its_pane_except_where_it_meets_the_canvas() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
    let u = Ui::new(s);
    let canvas = u.app.canvas.rect;
    let surface = u.app.ui.right_panel_rect.expect("the Design panel shows");
    // No strip between them: it would lie over what the canvas shows there.
    assert!((surface.min.x - canvas.max.x).abs() < 0.5, "the surface starts {} past the canvas", surface.min.x - canvas.max.x);
    assert!(surface.max.x <= u.screen.x - 2.0 * WORKSPACE_INSET, "the surface ends at {}", surface.max.x);
    assert!(surface.min.y >= canvas.min.y + WORKSPACE_INSET && surface.max.y <= canvas.max.y - WORKSPACE_INSET);
}

/// With the interface hidden nothing of the shell is left: the canvas fills what the top bar leaves.
#[test]
fn hiding_the_interface_gives_the_canvas_the_whole_window_below_the_top_bar() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
    let mut u = Ui::new(s);
    let shown = u.app.canvas.rect;
    u.app.run("view.toggleUi", json!({"on": true}));
    u.frame(vec![]);
    u.frame(vec![]);
    let hidden = u.app.canvas.rect;
    assert!(hidden.contains_rect(shown), "the canvas only grows: {shown:?} → {hidden:?}");
    assert!(hidden.min.y < shown.min.y + 1.0 && hidden.max.x >= u.screen.x - 0.5, "it reaches the window's far edges: {hidden:?}");
}

/// Every text painted in `shapes`, with the rectangle it covers.
fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), Rect::from_min_size(t.pos, t.galley.size()))),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out
}

/// One frame of `add` in a window `width` wide.
fn frame_of(width: f32, add: impl FnOnce(&mut egui::Ui)) -> Vec<egui::epaint::ClippedShape> {
    let ctx = egui::Context::default();
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width + 40.0, 200.0))), ..Default::default() };
    let mut add = Some(add);
    let mut out = ctx.run_ui(input, |ui| {
        if let Some(add) = add.take() {
            add(ui);
        }
    });
    out.textures_delta.clear();
    out.shapes
}

/// A dropdown's label never reaches past the field, however long and however narrow: it ends in
/// an ellipsis before the chevron's slot.
#[test]
fn a_dropdown_label_stays_inside_the_field_at_every_width() {
    let label = "A very long label that no narrow column can hold";
    for width in [48.0, 64.0, 88.0, 120.0, 184.0] {
        let mut field = Rect::NOTHING;
        let shapes = frame_of(width, |ui| {
            field = widgets::dropdown(ui, label, width, None).rect;
        });
        assert_eq!(field.height(), widgets::FIELD_H, "{width}: the shared control height");
        for (text, at) in texts(&shapes) {
            assert!(at.max.x <= field.max.x - widgets::INSET_TIGHT, "{width}: {text:?} reaches {} in a field ending at {}", at.max.x, field.max.x);
            assert!(at.min.y >= field.min.y && at.max.y <= field.max.y, "{width}: {text:?} leaves the field vertically");
        }
    }
}

/// A text button is as high as any field, at least as wide as its label and 24 more, and a
/// multiple of 4 wide.
#[test]
fn a_text_button_fits_its_label_and_is_as_high_as_a_field() {
    for label in ["OK", "Export", "Resize to fit", "A rather long button label"] {
        let mut resp = None;
        let mut label_w = 0.0;
        frame_of(400.0, |ui| {
            label_w = ui.painter().layout_no_wrap(label.to_string(), crate::theme::regular(widgets::CONTROL_FONT), egui::Color32::WHITE).size().x;
            resp = Some(widgets::button(ui, label, false, true));
        });
        let rect = resp.expect("the button").rect;
        assert_eq!(rect.height(), widgets::FIELD_H);
        assert!(rect.width() >= label_w + 2.0 * widgets::INSET, "{label}: {} wide for a label {label_w} wide", rect.width());
        assert_eq!(rect.width() % 4.0, 0.0, "{label}: rounded up to a multiple of 4");
    }
}

/// A field narrower than the dense column takes the tight text inset; a wider one the normal.
#[test]
fn narrow_fields_take_the_tight_inset() {
    assert!(widgets::content_inset(widgets::TIGHT_BELOW - 1.0) < widgets::content_inset(widgets::TIGHT_BELOW));
    const { assert!(widgets::INSET_TIGHT < widgets::INSET && widgets::INSET < widgets::INSET_SEARCH) };
}

/// A search field is a pill: its ends are as round as half its height, unlike the 8 pt fields.
#[test]
fn the_search_field_is_a_pill() {
    let field = Rect::from_min_size(Pos2::new(10.0, 10.0), vec2(160.0, widgets::FIELD_H));
    let mut q = String::new();
    let shapes = frame_of(200.0, |ui| {
        widgets::search_box(ui, field, egui::Id::unique("shell_search"), &mut q, "Search");
    });
    fn pill(shape: &egui::Shape, field: Rect) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.rect == field && f32::from(r.corner_radius.nw) >= field.height() / 2.0 - 0.5,
            egui::Shape::Vec(v) => v.iter().any(|s| pill(s, field)),
            _ => false,
        }
    }
    assert!(shapes.iter().any(|c| pill(&c.shape, field)), "the field is drawn with ends as round as half its height");
}
