//! The easing editor of the motion timeline (RSB-120): the easing of the selected keyframe as a preset
//! (linear, ease in, ease out, ease in-out, steps) or a cubic Bézier with two draggable handles and
//! four number fields. Every change is `motion.easing.set` (one undo step); while a handle is dragged
//! the curve shows a draft and the command runs once, when it is let go.

use egui::{Align2, CornerRadius, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use reissbrett_doc::NodeId;
use reissbrett_geom::Easing;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::motion_panel::take_key;
use crate::right::{menu_check, menu_popup};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{self, FieldEdit, Lead};

/// The keyframe whose easing is edited.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub clip: u64,
    pub node: NodeId,
    pub property: String,
    pub time: u32,
    /// What the editor's title says ("Opacity of Rectangle 1").
    pub name: String,
}

/// The editor's own state (in [`crate::motion_panel::MotionUi`]).
#[derive(Default)]
pub struct EasingUi {
    /// The curve while a handle or a field is being dragged: shown, not yet written.
    pub draft: Option<Easing>,
}

/// The kinds of easing the dropdown offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// A cubic Bézier of the user's own.
    Custom,
    Steps,
}

impl Preset {
    pub const ALL: [Preset; 6] = [Preset::Linear, Preset::EaseIn, Preset::EaseOut, Preset::EaseInOut, Preset::Custom, Preset::Steps];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Linear => tr("Linear"),
            Preset::EaseIn => tr("Ease in"),
            Preset::EaseOut => tr("Ease out"),
            Preset::EaseInOut => tr("Ease in-out"),
            Preset::Custom => tr("Custom curve"),
            Preset::Steps => tr("Steps"),
        }
    }

    /// The kind `e` is.
    pub fn of(e: Easing) -> Preset {
        match e {
            Easing::Linear => Preset::Linear,
            Easing::EaseIn => Preset::EaseIn,
            Easing::EaseOut => Preset::EaseOut,
            Easing::EaseInOut => Preset::EaseInOut,
            Easing::CubicBezier { .. } => Preset::Custom,
            Easing::Step { .. } => Preset::Steps,
        }
    }

    /// The easing to write when this kind is picked while the keyframe has `current`: a custom curve
    /// starts as the shape it replaces, steps keep their count.
    pub fn easing(self, current: Easing) -> Easing {
        match self {
            Preset::Linear => Easing::Linear,
            Preset::EaseIn => Easing::EaseIn,
            Preset::EaseOut => Easing::EaseOut,
            Preset::EaseInOut => Easing::EaseInOut,
            Preset::Custom => match current {
                Easing::CubicBezier { .. } => current,
                other => points(other).map_or(Easing::EaseInOut, |[x1, y1, x2, y2]| Easing::CubicBezier { x1, y1, x2, y2 }),
            },
            Preset::Steps => match current {
                Easing::Step { .. } => current,
                _ => Easing::Step { steps: 4, jump_start: false },
            },
        }
    }
}

/// The Bézier control points `[x1, y1, x2, y2]` of an easing (the presets' own), `None` for steps.
pub fn points(e: Easing) -> Option<[f64; 4]> {
    match e {
        Easing::Linear => Some([0.0, 0.0, 1.0, 1.0]),
        Easing::EaseIn => Some([0.42, 0.0, 1.0, 1.0]),
        Easing::EaseOut => Some([0.0, 0.0, 0.58, 1.0]),
        Easing::EaseInOut => Some([0.42, 0.0, 0.58, 1.0]),
        Easing::CubicBezier { x1, y1, x2, y2 } => Some([x1, y1, x2, y2]),
        Easing::Step { .. } => None,
    }
}

/// The lowest and highest `y` the plot shows and the handles can be dragged to (overshoot).
pub const PLOT_Y: (f64, f64) = (-0.5, 1.5);

/// A value kept to two decimals.
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The curve with handle `h` (0 or 1) at (`x`, `y`): `x` kept in `0..=1`, `y` within the plot, both
/// to two decimals.
pub fn with_point(p: [f64; 4], h: usize, x: f64, y: f64) -> Easing {
    let x = round2(if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 });
    let y = round2(if y.is_finite() { y.clamp(PLOT_Y.0, PLOT_Y.1) } else { 0.0 });
    let [x1, y1, x2, y2] = p;
    if h == 0 { Easing::CubicBezier { x1: x, y1: y, x2, y2 } } else { Easing::CubicBezier { x1, y1, x2: x, y2: y } }
}

/// Where the point (`x`, `y`) of the curve is in `plot`.
pub fn to_plot(plot: Rect, x: f64, y: f64) -> egui::Pos2 {
    let fy = (y - PLOT_Y.0) / (PLOT_Y.1 - PLOT_Y.0);
    pos2(plot.min.x + x as f32 * plot.width(), plot.max.y - fy as f32 * plot.height())
}

/// The point of the curve at `pos` in `plot` (the inverse of [`to_plot`]).
pub fn from_plot(plot: Rect, pos: egui::Pos2) -> (f64, f64) {
    let x = f64::from((pos.x - plot.min.x) / plot.width().max(1.0));
    let fy = f64::from((plot.max.y - pos.y) / plot.height().max(1.0));
    (x, PLOT_Y.0 + fy * (PLOT_Y.1 - PLOT_Y.0))
}

/// Write `e` as the easing of `target`'s keyframe.
fn commit(app: &mut FigApp, target: &Target, e: Easing) {
    app.run(
        "motion.easing.set",
        json!({"clip": target.clip, "node": target.node, "property": target.property, "time": target.time, "easing": e.sanitized().name()}),
    );
}

/// Where the plot starts below the top of the editor: the title and the kind picker are above it.
const PLOT_TOP: f32 = 52.0;
/// What the curve's name under the plot needs.
const CURVE_NAME_H: f32 = 14.0;

/// The side of the plot in an editor `height` high: as large as fits above the name of the curve
/// (up to a comfortable size), never so small it cannot be dragged.
pub fn plot_side(height: f32) -> f32 {
    (height - PLOT_TOP - CURVE_NAME_H).clamp(48.0, 104.0)
}

/// The four number fields of a curve (`X1`, `Y1`, `X2`, `Y2`) in two columns in `col`.
fn curve_fields(app: &mut FigApp, ui: &mut Ui, col: Rect, base: &egui::Id, target: &Target, p: [f64; 4]) {
    let cell = ((col.width() - 4.0) / 2.0).max(40.0);
    for (i, label) in [tr("X1"), tr("Y1"), tr("X2"), tr("Y2")].into_iter().enumerate() {
        let at = col.min + vec2((i % 2) as f32 * (cell + 4.0), (i / 2) as f32 * (widgets::FIELD_H + 4.0));
        let edit = ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(cell, widgets::FIELD_H))), |ui| {
            widgets::number_field(ui, base.with(("field", i)), Lead::Text(label), Some(p[i]), "", cell, 0.01)
        });
        let apply = |v: f64| {
            let h = i / 2;
            let (x, y) = if i % 2 == 0 { (v, p[h * 2 + 1]) } else { (p[h * 2], v) };
            with_point(p, h, x, y)
        };
        match edit.inner {
            Some(FieldEdit::Set(v)) => {
                app.ui.motion.easing.draft = None;
                commit(app, target, apply(v));
            }
            Some(FieldEdit::Scrub(v, true)) => {
                app.ui.motion.easing.draft = None;
                commit(app, target, apply(v));
            }
            Some(FieldEdit::Scrub(v, false)) => app.ui.motion.easing.draft = Some(apply(v)),
            None => {}
        }
    }
}

/// Draw the editor in `area` (the right part of the timeline) for `target`, whose keyframe has
/// `current`.
pub fn show(app: &mut FigApp, ui: &mut Ui, area: Rect, target: &Target, current: Easing) {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let base = egui::Id::unique(("motion_easing", target.node, target.property.as_str(), target.time));
    let shown = app.ui.motion.easing.draft.unwrap_or(current);
    let title = trf("Easing of {name}", &[("name", &target.name)]);
    let title = widgets::elide_font(ui, &title, area.width() - 16.0, semibold(11.0));
    let title_rect = ui.painter().text(pos2(area.min.x + 8.0, area.min.y + 3.0), Align2::LEFT_TOP, &title, semibold(11.0), t.text);
    // The painted title and curve name have nodes of their own, so a screen reader reads them.
    let title_resp = ui.interact(title_rect, base.with("title"), Sense::hover());
    a11y::label(&title_resp, &title);
    // The kind of easing.
    let picker = Rect::from_min_size(area.min + vec2(8.0, 20.0), vec2(area.width() - 16.0, widgets::FIELD_H));
    let mut picked = None;
    ui.scope_builder(UiBuilder::new().max_rect(picker), |ui| {
        let resp = widgets::dropdown(ui, Preset::of(shown).label(), picker.width(), None);
        // Named for what it sets; the dropdown alone goes by the kind it shows.
        a11y::combo(&resp, tr("Easing"), Preset::of(shown).label(), a11y::menu_open(&resp));
        menu_popup(&resp).show(|ui| {
            for p in Preset::ALL {
                if menu_check(ui, p == Preset::of(shown), p.label(), "") {
                    picked = Some(p);
                    ui.close();
                }
            }
        });
    });
    if let Some(p) = picked {
        app.ui.motion.easing.draft = None;
        let e = p.easing(current);
        if e != current {
            commit(app, target, e);
        }
        return;
    }
    // The curve.
    let side = plot_side(area.height());
    let plot = Rect::from_min_size(area.min + vec2(8.0, PLOT_TOP), vec2(side, side));
    ui.painter().rect_filled(plot, CornerRadius::same(4), t.field);
    ui.painter().rect_stroke(plot, CornerRadius::same(4), Stroke::new(1.0, t.border), StrokeKind::Inside);
    for y in [0.0, 1.0] {
        let p = to_plot(plot, 0.0, y);
        ui.painter().hline(plot.x_range(), p.y, Stroke::new(1.0, t.border_strong));
    }
    let curve: Vec<egui::Pos2> = (0..=48).map(|i| f64::from(i) / 48.0).map(|x| to_plot(plot, x, shown.apply(x))).collect();
    let pts = points(shown);
    if let Some([x1, y1, x2, y2]) = pts {
        ui.painter().line_segment([to_plot(plot, 0.0, 0.0), to_plot(plot, x1, y1)], Stroke::new(1.0, t.border_strong));
        ui.painter().line_segment([to_plot(plot, 1.0, 1.0), to_plot(plot, x2, y2)], Stroke::new(1.0, t.border_strong));
    }
    ui.painter().add(Shape::line(curve, Stroke::new(1.5, t.text)));
    // The handles.
    if let Some(p) = pts {
        for h in 0..2 {
            let (x, y) = (p[h * 2], p[h * 2 + 1]);
            let c = to_plot(plot, x, y);
            let resp = ui.interact(Rect::from_center_size(c, vec2(24.0, 24.0)), base.with(("handle", h)), Sense::click_and_drag());
            let name = if h == 0 { tr("Curve handle 1") } else { tr("Curve handle 2") };
            a11y::slider(&resp, name, Some(x), 0.0, 1.0);
            a11y::describe(&resp, &trf("y {value}", &[("value", &widgets::fmt_num(y))]));
            if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let (px, py) = from_plot(plot, pos);
                app.ui.motion.easing.draft = Some(with_point(p, h, px, py));
            }
            if resp.drag_stopped()
                && let Some(e) = app.ui.motion.easing.draft.take()
            {
                commit(app, target, e);
            }
            if resp.has_focus() {
                let moves = [
                    (egui::Key::ArrowLeft, -1.0, 0.0),
                    (egui::Key::ArrowRight, 1.0, 0.0),
                    (egui::Key::ArrowUp, 0.0, 1.0),
                    (egui::Key::ArrowDown, 0.0, -1.0),
                ];
                for (key, dx, dy) in moves {
                    while let Some(m) = take_key(&ctx, key) {
                        let step = if m.shift { 0.1 } else { 0.01 };
                        commit(app, target, with_point(p, h, x + dx * step, y + dy * step));
                    }
                }
            }
            let ring = if resp.hovered() || resp.dragged() || resp.has_focus() { t.accent_text } else { t.panel };
            ui.painter().circle_filled(c, 5.0, t.accent);
            ui.painter().circle_stroke(c, 5.5, Stroke::new(1.5, ring));
            a11y::ring_around(ui, Rect::from_center_size(c, vec2(16.0, 16.0)), &resp);
        }
    }
    // The numbers: the four of a curve in two columns, or the steps.
    let col = Rect::from_min_size(pos2(plot.max.x + 12.0, plot.min.y), vec2((area.max.x - plot.max.x - 20.0).max(60.0), side));
    match (pts, shown) {
        (Some(p), _) => curve_fields(app, ui, col, &base, target, p),
        (None, Easing::Step { steps, jump_start }) => {
            ui.scope_builder(UiBuilder::new().max_rect(col), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let edit = widgets::number_field(ui, base.with("steps"), Lead::Text(tr("Steps")), Some(f64::from(steps)), "", col.width(), 1.0);
                if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, true)) = edit {
                    commit(app, target, Easing::Step { steps: v.round().clamp(1.0, 1024.0) as u32, jump_start });
                }
                if widgets::checkbox(ui, jump_start, tr("Jump at start")) {
                    commit(app, target, Easing::Step { steps, jump_start: !jump_start });
                }
            });
        }
        (None, _) => {}
    }
    // What the curve is, for reading.
    let curve = shown.sanitized().name();
    let curve_rect = ui.painter().text(pos2(area.min.x + 8.0, plot.max.y + 2.0), Align2::LEFT_TOP, &curve, regular(10.0), t.text_secondary);
    let curve_resp = ui.interact(curve_rect, base.with("curve"), Sense::hover());
    a11y::label(&curve_resp, &trf("Curve: {name}", &[("name", &curve)]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_stays_where_a_timing_function_may_be_and_the_other_is_kept() {
        let start = [0.42, 0.0, 0.58, 1.0];
        let Easing::CubicBezier { x1, y1, x2, y2 } = with_point(start, 0, 7.0, -9.0) else { panic!("a curve") };
        assert!((0.0..=1.0).contains(&x1), "x stays in 0..=1: {x1}");
        assert!(y1 >= PLOT_Y.0 && y1 < 0.0, "y may overshoot, within the plot: {y1}");
        assert_eq!((x2, y2), (0.58, 1.0), "the other handle is not moved");
        assert!(with_point(start, 1, f64::NAN, f64::INFINITY).is_valid());
    }

    #[test]
    fn the_plot_maps_both_ways() {
        let plot = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 100.0));
        let (x, y) = from_plot(plot, to_plot(plot, 0.3, 0.8));
        assert!((x - 0.3).abs() < 1e-4 && (y - 0.8).abs() < 1e-4, "{x} {y}");
        assert!(to_plot(plot, 0.5, 1.0).y < to_plot(plot, 0.5, 0.0).y, "a higher value is higher on the screen");
    }

    #[test]
    fn picking_a_kind_keeps_the_shape_and_the_step_count() {
        let Easing::CubicBezier { x1, .. } = Preset::Custom.easing(Easing::EaseIn) else { panic!("a curve") };
        assert!(x1 > 0.0, "a custom curve starts as the preset it replaces");
        let steps = Easing::Step { steps: 7, jump_start: true };
        assert_eq!(Preset::Steps.easing(steps), steps);
        for e in [Easing::Linear, Easing::EaseIn, steps, Easing::CubicBezier { x1: 0.1, y1: 0.2, x2: 0.3, y2: 0.4 }] {
            assert_eq!(Preset::of(Preset::of(e).easing(e)), Preset::of(e));
        }
    }
}
