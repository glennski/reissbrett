//! The easing editor of the motion timeline (RSB-120, redesigned in RSB-161): the easing of the
//! transition into the selected keyframe, edited in a popover as a preset (linear, ease in, ease out,
//! ease in-out, steps) or a cubic Bézier with two draggable handles and four number fields.
//!
//! The popover edits a draft: dragging a handle or typing a coordinate only changes the curve it
//! shows. Apply writes it with `motion.easing.set` (one undo step), Reset goes back to the curve the
//! popover opened with, and closing it (the X, Escape or a press outside) writes nothing.

use egui::accesskit::Role;
use egui::{Context, CornerRadius, Id, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_doc::NodeId;
use reissbrett_geom::Easing;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::motion_panel::take_key;
use crate::popover::{Hold, Open, Popover};
use crate::right::{menu_check, menu_popup};
use crate::theme::{self, Tokens, regular};
use crate::widgets::{self, FieldEdit, Lead};

/// The popover's width (the design's easing popover is 336 wide).
pub const POPOVER_W: f32 = 336.0;
/// The curve plot's height: its 0 to 1 band is the middle half of it, the rest is room to overshoot.
const PLOT_H: f32 = 200.0;
/// The room the popover is assumed to need before it has been laid out once.
const POPOVER_H_GUESS: f32 = 420.0;

/// The transition whose easing is edited: the segment between two keyframes of a track. The easing
/// of a segment is stored on the keyframe it starts at (`time`); the keyframe the user selected is
/// the one it ends at (`to`).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub clip: u64,
    pub node: NodeId,
    pub property: String,
    /// The keyframe the segment starts at: where `motion.easing.set` writes.
    pub time: u32,
    /// The keyframe it ends at (the selected one).
    pub to: u32,
    /// What the editor's title says ("Rectangle 1 / Opacity").
    pub name: String,
}

/// The popover's editing session: the segment and the curve it had when the popover opened (what
/// Reset goes back to).
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub target: Target,
    pub start: Easing,
}

/// The editor's own state (in [`crate::motion_panel::MotionUi`]).
#[derive(Default)]
pub struct EasingUi {
    /// The curve being edited while the popover is open: shown on its plot, written only by Apply.
    pub draft: Option<Easing>,
    /// The popover is open for this segment.
    pub open: Option<Editing>,
    popover: Option<Popover>,
}

impl EasingUi {
    /// Close the popover and drop the draft: nothing was written.
    pub fn close(&mut self) {
        *self = Self::default();
    }
}

/// Open the popover for `target`, whose segment has `current`.
pub fn open(app: &mut FigApp, target: Target, current: Easing) {
    app.ui.motion.easing = EasingUi { draft: Some(current), open: Some(Editing { target, start: current }), popover: None };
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

/// Write `e` as the easing of the segment `target` names.
fn commit(app: &mut FigApp, target: &Target, e: Easing) {
    app.run(
        "motion.easing.set",
        json!({"clip": target.clip, "node": target.node, "property": target.property, "time": target.time, "easing": e.sanitized().name()}),
    );
}

/// Write `e` as the easing of the segment `target` names, from outside the popover (the
/// inspector's kind picker).
pub fn set(app: &mut FigApp, target: &Target, e: Easing) {
    commit(app, target, e);
}

/// The popover's slot: the segment, the kind of easing, the curve with its handles, the four
/// coordinate fields (or the step count), and Reset and Apply. Returns the curve Apply was
/// pressed with.
fn body(app: &mut FigApp, ui: &mut Ui, target: &Target, start: Easing) -> Option<Easing> {
    a11y::container(ui, Role::Group, tr("Edit transition"));
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let base = Id::unique(("motion_easing", target.node, target.property.as_str(), target.time));
    let shown = app.ui.motion.easing.draft.unwrap_or(start);
    ui.spacing_mut().item_spacing.y = 8.0;
    // Which transition it is: the layer and property, and the two times it runs between.
    let segment = trf("{name} · {from}–{to} ms", &[("name", &target.name), ("from", &target.time.to_string()), ("to", &target.to.to_string())]);
    ui.add(egui::Label::new(RichText::new(segment).font(regular(11.0)).color(t.text_secondary)).truncate());
    // The kind of easing.
    let mut picked = None;
    let kind = widgets::dropdown(ui, Preset::of(shown).label(), ui.available_width(), None);
    // Named for what it sets; the dropdown alone goes by the kind it shows.
    a11y::combo(&kind, tr("Easing"), Preset::of(shown).label(), a11y::menu_open(&kind));
    menu_popup(&kind).show(|ui| {
        for p in Preset::ALL {
            if menu_check(ui, p == Preset::of(shown), p.label(), "") {
                picked = Some(p);
                ui.close();
            }
        }
    });
    if let Some(p) = picked {
        app.ui.motion.easing.draft = Some(p.easing(shown));
        return None;
    }
    // The curve.
    let (plot, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLOT_H), Sense::hover());
    let radius = CornerRadius::same(theme::RADIUS_CONTROL);
    ui.painter().rect_filled(plot, radius, t.field);
    ui.painter().rect_stroke(plot, radius, Stroke::new(1.0, t.border), StrokeKind::Inside);
    for y in [0.0, 1.0] {
        let p = to_plot(plot, 0.0, y);
        ui.painter().hline(plot.x_range(), p.y, Stroke::new(1.0, t.border_strong));
    }
    let curve: Vec<egui::Pos2> = (0..=64).map(|i| f64::from(i) / 64.0).map(|x| to_plot(plot, x, shown.apply(x))).collect();
    let pts = points(shown);
    if let Some([x1, y1, x2, y2]) = pts {
        ui.painter().line_segment([to_plot(plot, 0.0, 0.0), to_plot(plot, x1, y1)], Stroke::new(1.0, t.border_strong));
        ui.painter().line_segment([to_plot(plot, 1.0, 1.0), to_plot(plot, x2, y2)], Stroke::new(1.0, t.border_strong));
    }
    ui.painter().add(Shape::line(curve, Stroke::new(2.0, t.component)));
    // The two ends of the curve: always visible, never draggable.
    for end in [to_plot(plot, 0.0, 0.0), to_plot(plot, 1.0, 1.0)] {
        ui.painter().circle_filled(end, 4.0, t.icon);
        ui.painter().circle_stroke(end, 4.5, Stroke::new(1.0, t.panel));
    }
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
                        let now = app.ui.motion.easing.draft.and_then(points).unwrap_or(p);
                        app.ui.motion.easing.draft = Some(with_point(now, h, now[h * 2] + dx * step, now[h * 2 + 1] + dy * step));
                    }
                }
            }
            let ring = if resp.hovered() || resp.dragged() || resp.has_focus() { t.text } else { t.panel };
            ui.painter().circle_filled(c, 6.0, t.component);
            ui.painter().circle_stroke(c, 6.5, Stroke::new(1.5, ring));
            a11y::ring_around(ui, Rect::from_center_size(c, vec2(18.0, 18.0)), &resp);
        }
    }
    // The numbers: the four of a curve in a row (8 pt inset, they are narrow), or the steps.
    match (pts, shown) {
        (Some(p), _) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let cell = ((ui.available_width() - 3.0 * 8.0) / 4.0).max(40.0);
                for (i, label) in [tr("X1"), tr("Y1"), tr("X2"), tr("Y2")].into_iter().enumerate() {
                    let edit = widgets::number_field(ui, base.with(("field", i)), Lead::Text(label), Some(p[i]), "", cell, 0.01);
                    if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, _)) = edit {
                        let h = i / 2;
                        let (x, y) = if i % 2 == 0 { (v, p[h * 2 + 1]) } else { (p[h * 2], v) };
                        app.ui.motion.easing.draft = Some(with_point(p, h, x, y));
                    }
                }
            });
        }
        (None, Easing::Step { steps, jump_start }) => {
            let edit = widgets::number_field(ui, base.with("steps"), Lead::Text(tr("Steps")), Some(f64::from(steps)), "", ui.available_width(), 1.0);
            if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, _)) = edit {
                app.ui.motion.easing.draft = Some(Easing::Step { steps: v.round().clamp(1.0, 1024.0) as u32, jump_start });
            }
            if widgets::checkbox(ui, jump_start, tr("Jump at start")) {
                app.ui.motion.easing.draft = Some(Easing::Step { steps, jump_start: !jump_start });
            }
        }
        (None, _) => {}
    }
    // What the curve is, and how to change it.
    let name = shown.sanitized().name();
    ui.add(egui::Label::new(RichText::new(trf("Curve: {name}", &[("name", &name)])).font(regular(11.0)).color(t.text_secondary)).truncate());
    ui.add(egui::Label::new(RichText::new(tr("Drag the handles or enter the coordinates.")).font(regular(11.0)).color(t.text_secondary)));
    // Reset goes back to the curve the popover opened with; Apply writes the draft.
    let changed = shown != start;
    let mut apply = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let reset = widgets::button(ui, tr("Reset"), false, changed);
        if !changed {
            a11y::disabled(&reset);
        }
        if reset.clicked() {
            app.ui.motion.easing.draft = Some(start);
        }
        let done = widgets::button(ui, tr("Apply"), true, changed);
        if !changed {
            a11y::disabled(&done);
        }
        if done.clicked() {
            apply = Some(shown);
        }
    });
    apply
}

/// Draw the popover while one is open, above `dock` (the timeline's panel), for the segment the
/// selected keyframe ends.
pub fn show(app: &mut FigApp, ctx: &Context, dock: Rect) {
    let Some(Editing { target, start }) = app.ui.motion.easing.open.clone() else { return };
    let mut pop =
        app.ui.motion.easing.popover.take().unwrap_or_else(|| Popover::new("motion_easing_popover", tr("Edit transition")).width(POPOVER_W));
    // Its right edge in line with the dock's, its bottom just above the dock.
    let height = if pop.rect.is_positive() { pop.rect.height() } else { POPOVER_H_GUESS };
    let at = pos2(dock.max.x - POPOVER_W - 12.0, dock.min.y - 8.0 - height);
    let mut applied = None;
    let closed = pop.show(ctx, Open::At(at), Hold::default(), |ui| applied = body(app, ui, &target, start));
    if let Some(e) = applied {
        // Nothing to write when it is the curve the segment already has.
        if e != start {
            commit(app, &target, e);
        }
        app.ui.motion.easing.close();
    } else if closed {
        app.ui.motion.easing.close();
    } else {
        app.ui.motion.easing.popover = Some(pop);
    }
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
