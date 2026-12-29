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

/// The editor shell, English and mirrored: the canvas is below the top bar, reaches the window's
/// bottom edge (the page runs on behind the floating rail and panes) and never goes under the rail
/// or a panel.
#[test]
fn the_canvas_runs_to_the_windows_edge_between_the_rail_and_the_panels() {
    for mirrored in [false, true] {
        let mut s = Session::new();
        s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
        let mut u = Ui::new(s);
        u.app.ui.mirrored = mirrored;
        u.frame(vec![]);
        u.frame(vec![]);
        let canvas = u.app.canvas.rect;
        assert!(canvas.min.y >= tabs::HEIGHT, "mirrored {mirrored}: the canvas starts at {}", canvas.min.y);
        assert!((canvas.max.y - u.screen.y).abs() < 0.5, "mirrored {mirrored}: the canvas ends at {}", canvas.max.y);
        let panel = u.app.ui.right_panel_rect.expect("the Design panel shows");
        assert!(!canvas.shrink(0.5).intersects(panel), "mirrored {mirrored}: {canvas:?} runs under {panel:?}");
        let rail = layers::RAIL_WIDTH_EN;
        let clear = if mirrored { canvas.max.x <= u.screen.x - rail } else { canvas.min.x >= rail };
        assert!(clear, "mirrored {mirrored}: the canvas runs under the rail: {canvas:?}");
    }
}

/// A panel's visible surface is inset from its pane on every side but the one facing the canvas.
#[test]
fn a_panels_surface_is_inset_from_its_pane_except_where_it_meets_the_canvas() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
    let u = Ui::new(s);
    let canvas = u.app.canvas.rect;
    let surface = u.app.ui.right_panel_rect.expect("the Design panel shows");
    // No strip between them: it would lie over what the canvas shows there.
    assert!((surface.min.x - canvas.max.x).abs() < 0.5, "the surface starts {} past the canvas", surface.min.x - canvas.max.x);
    assert!((surface.max.x - (u.screen.x - WORKSPACE_INSET)).abs() < 0.5, "the surface ends at {}", surface.max.x);
    assert!(surface.min.y >= canvas.min.y + WORKSPACE_INSET && surface.max.y <= canvas.max.y - WORKSPACE_INSET);
}

/// All four combinations of the side panels: the canvas takes what they leave, the inspector's
/// toggle says what shows, and which panels are closed is kept in the preferences.
#[test]
fn every_panel_combination_reflows_the_canvas_and_is_remembered() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
    let mut u = Ui::new(s);
    let both = u.app.canvas.rect;
    for (left_closed, right_closed) in [(false, true), (true, true), (true, false), (false, false)] {
        if u.app.ui.left_collapsed != left_closed {
            u.app.run("view.leftSidebar", json!({}));
        }
        if u.app.ui.right_collapsed != right_closed {
            u.app.run("view.rightSidebar", json!({}));
        }
        u.frame(vec![]);
        u.frame(vec![]);
        let canvas = u.app.canvas.rect;
        let why = format!("left closed {left_closed}, right closed {right_closed}");
        assert_eq!(canvas.min.x > layers::RAIL_WIDTH_EN + 1.0, !left_closed, "{why}: {canvas:?}");
        assert_eq!(canvas.max.x < u.screen.x - 1.0, !right_closed, "{why}: {canvas:?}");
        assert_eq!(u.app.ui.right_panel_rect.is_some(), !right_closed, "{why}");
        assert_eq!(u.app.inspector_shown(), !right_closed, "{why}: the toggle says so");
        assert_eq!((u.app.session.prefs.left_collapsed, u.app.session.prefs.right_collapsed), (left_closed, right_closed), "{why}");
    }
    assert_eq!(u.app.canvas.rect, both, "back as it was, without a jump");
    // Closed panels stay closed at the next start; asking for an inspector tab opens it.
    u.app.run("view.rightSidebar", json!({}));
    u.frame(vec![]);
    let mut kept = Session::new();
    kept.prefs = u.app.session.prefs.clone();
    let mut u = Ui::new(kept);
    assert!(u.app.ui.right_collapsed && !u.app.ui.left_collapsed);
    u.app.run("view.designPrototype", json!({}));
    u.frame(vec![]);
    assert_eq!((u.app.ui.right_collapsed, u.app.ui.right_tab), (false, crate::RightTab::Prototype));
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

/// The canvas runs behind the top bar and the panes: its image covers the whole window and is
/// painted under everything else, while input, rulers and zoom keep to the canvas's own rect.
#[test]
fn the_canvas_is_painted_behind_the_top_bar_and_the_panels() {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap();
    let mut u = Ui::new(s);
    let window = Rect::from_min_size(Pos2::ZERO, u.screen);
    let start = std::time::Instant::now();
    loop {
        let out = u.frame_output(vec![]);
        let canvas = out.shapes.iter().enumerate().find_map(|(at, c)| match &c.shape {
            egui::Shape::Vec(under) => Some((at, c.clip_rect, under)),
            _ => None,
        });
        let (at, clip, under) = canvas.expect("the canvas's list of shapes");
        // Only egui's own empty frame comes before it.
        assert!(
            out.shapes[..at].iter().all(|c| match &c.shape {
                egui::Shape::Noop => true,
                egui::Shape::Rect(r) => r.fill == egui::Color32::TRANSPARENT && r.stroke.is_empty(),
                _ => false,
            }),
            "the canvas is painted under everything else"
        );
        assert_eq!(clip, window);
        if under.iter().any(|s| matches!(s, egui::Shape::Mesh(_)) && s.visual_bounding_rect().contains_rect(window)) {
            break;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "no image of the whole window");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(u.app.canvas.rect.min.y >= tabs::HEIGHT, "input and rulers stay below the bar");
    // Home has no canvas behind its bar, and no place for one is left over from the editor.
    u.app.ui.home = true;
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(u.app.canvas.backdrop.is_none());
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

/// At its least width (200) the inspector keeps the controls of an auto layout frame, the
/// densest of its usual contents, inside its surface.
#[test]
fn the_narrowest_inspector_keeps_its_controls_inside() {
    let mut s = Session::new();
    let frame = s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 300, "height": 200})).unwrap()["id"].clone();
    s.execute("layout.add", &json!({"ids": [frame]})).unwrap();
    s.execute("select.set", &json!({"ids": [frame]})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.app.run("view.panelWidths", json!({"right": *crate::RIGHT_PANEL.start()}));
    u.frame(vec![]);
    let out = u.frame_output(vec![]);
    let panel = u.app.ui.right_panel_rect.expect("the Design panel shows");
    assert_eq!(u.app.ui.right_width, *crate::RIGHT_PANEL.start());
    let mut controls = 0;
    for (_, n) in out.platform_output.accesskit_update.expect("an AccessKit update").nodes {
        let Some(b) = n.bounds() else { continue };
        if b.x0 < f64::from(panel.min.x) || b.y0 < f64::from(panel.min.y) {
            continue;
        }
        controls += 1;
        assert!(b.x1 <= f64::from(panel.max.x) + 0.5, "{:?} ends at {} past {}", n.label(), b.x1, panel.max.x);
    }
    assert!(controls > 20, "only {controls} controls found");
}

#[test]
fn the_rails_last_label_clears_the_cards_rounded_foot() {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).unwrap();
    let mut u = Ui::new(s);
    u.frame(vec![]);
    let shapes = u.frame_output(vec![]).shapes;
    // The rail clips what it draws to its card.
    let gap = shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Variables" && s.clip_rect.width() <= layers::RAIL_WIDTH => {
            Some(s.clip_rect.max.y - t.visual_bounding_rect().max.y)
        }
        _ => None,
    });
    let gap = gap.expect("the Variables label on the rail");
    assert!(gap >= f32::from(theme::RADIUS_PANEL) * 0.6, "{gap}");
}

/// The inspector's toggle keeps the keyboard when closing moves it to the canvas's edge and when
/// opening moves it back into the header (RSB-74).
#[test]
fn the_inspector_toggle_keeps_the_keyboard_where_it_moves() {
    let mut u = Ui::new(Session::new());
    u.frame(vec![]);
    let toggle = egui::Id::unique("inspector_toggle");
    u.ctx.memory_mut(|m| m.request_focus(toggle));
    u.frame(vec![]);
    for closed in [true, false] {
        for pressed in [true, false] {
            u.frame(vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
        }
        u.frame(vec![]);
        u.frame(vec![]);
        assert_eq!(u.app.ui.right_collapsed, closed);
        assert_eq!(u.ctx.memory(|m| m.focused()), Some(toggle), "closed {closed}");
    }
}
