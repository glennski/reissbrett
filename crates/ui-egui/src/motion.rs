//! The shared motion of the interface (RSB-56): one place for the durations, the curves, the
//! transitions and the transforms of everything Reißbrett draws around a document. The animation a
//! person designs in a document (the Motion timeline) is a different thing and is not touched.
//!
//! The rules (design context "0.23 UI motion", RSB-51): nothing runs longer than [`MAX_MS`],
//! nothing bounces or overshoots, nothing starts when a view merely appears, a new target goes on
//! from the value on screen, input and hit testing never wait, and with reduced motion (the system
//! setting or Preferences, which make [`crate::theme::apply_with`] set egui's `animation_time` to
//! 0) everything is at its end at once. Frames are asked for only while something moves.
//!
//! Three layers, smallest first:
//! - [`Transition`]: one value over time, a pure function of the clock (tests sample it).
//! - [`value`] / [`presence`]: a [`Transition`] kept in the context under a stable id.
//! - [`Tracks`] and [`Pivot`]: opacity, travel and scale around an anchor point. [`overlay`] applies
//!   them to menus, popovers, dialogs and tooltips, entering and leaving, without their code having
//!   to know; [`keep`] does the leaving of a panel.
//!
//! See `docs/ui-architecture.md` for how a feature (or a plugin panel) uses it.

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::epaint::ClippedShape;
use egui::{Context, Id, LayerId, Order, Pos2, Rect, Vec2, vec2};

// ---------------------------------------------------------------- tokens

/// Selection, direct manipulation, everything that must not be eased.
pub const IMMEDIATE_MS: f32 = 0.0;
/// Press feedback.
pub const PRESS_MS: f32 = 60.0;
/// Hover and focus, in and out.
pub const HOVER_MS: f32 = 90.0;
/// A chip, a tab, a segmented control's indicator, a chevron, a section.
pub const CHIP_MS: f32 = 120.0;
pub const TOOLTIP_IN_MS: f32 = 100.0;
pub const TOOLTIP_OUT_MS: f32 = 80.0;
/// Menus, flyouts and popovers.
pub const MENU_IN_MS: f32 = 140.0;
pub const MENU_OUT_MS: f32 = 100.0;
pub const DIALOG_IN_MS: f32 = 180.0;
pub const DIALOG_OUT_MS: f32 = 120.0;
/// A panel coming or going, content reflowing.
pub const PANEL_IN_MS: f32 = 200.0;
pub const PANEL_OUT_MS: f32 = 160.0;
/// The longest any transition of the interface may take, combined tracks and delays included.
pub const MAX_MS: f32 = 240.0;

/// A `cubic-bezier(x1, y1, x2, y2)` curve from (0, 0) to (1, 1), as CSS evaluates it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Easing(pub f32, pub f32, pub f32, pub f32);

impl Easing {
    pub const LINEAR: Easing = Easing(0.0, 0.0, 1.0, 1.0);
    /// Things appearing: quick at the start, soft at the end.
    pub const ENTER: Easing = Easing(0.2, 0.0, 0.0, 1.0);
    /// Things leaving: slow at the start, gone quickly.
    pub const EXIT: Easing = Easing(0.4, 0.0, 1.0, 1.0);
    /// Things moving to a new place.
    pub const REFLOW: Easing = Easing(0.2, 0.0, 0.0, 1.0);

    /// The output for the input `x` in 0 to 1 (clamped). The ends are exact.
    pub fn at(self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let Easing(x1, y1, x2, y2) = self;
        let curve = |a: f32, b: f32, u: f32| {
            let v = 1.0 - u;
            3.0 * a * u * v * v + 3.0 * b * u * u * v + u * u * u
        };
        // x grows with u, so bisect for the u of this x.
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if curve(x1, x2, mid) < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        curve(y1, y2, 0.5 * (lo + hi)).clamp(0.0, 1.0)
    }
}

/// How a thing comes and goes: how long each way takes and on which curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub in_ms: f32,
    pub out_ms: f32,
    pub enter: Easing,
    pub exit: Easing,
}

impl Timing {
    pub const PRESS: Timing = Timing::new(PRESS_MS, HOVER_MS);
    pub const HOVER: Timing = Timing::new(HOVER_MS, HOVER_MS);
    pub const CHIP: Timing = Timing::new(CHIP_MS, HOVER_MS);
    pub const TOOLTIP: Timing = Timing::new(TOOLTIP_IN_MS, TOOLTIP_OUT_MS);
    pub const MENU: Timing = Timing::new(MENU_IN_MS, MENU_OUT_MS);
    pub const DIALOG: Timing = Timing::new(DIALOG_IN_MS, DIALOG_OUT_MS);
    pub const PANEL: Timing = Timing::new(PANEL_IN_MS, PANEL_OUT_MS);

    /// `in_ms` in and `out_ms` out on the interface's curves, neither past [`MAX_MS`].
    pub const fn new(in_ms: f32, out_ms: f32) -> Timing {
        Timing { in_ms: in_ms.min(MAX_MS), out_ms: out_ms.min(MAX_MS), enter: Easing::ENTER, exit: Easing::EXIT }
    }

    /// Both ways over `ms` on the reflow curve: a thing moving from one place to another.
    pub const fn moving(ms: f32) -> Timing {
        Timing { in_ms: ms.min(MAX_MS), out_ms: ms.min(MAX_MS), enter: Easing::REFLOW, exit: Easing::REFLOW }
    }

    /// The time and curve of a move from `from` to `to`: upward is coming, downward is going.
    fn toward(&self, from: f32, to: f32) -> (f32, Easing) {
        if to >= from { (self.in_ms, self.enter) } else { (self.out_ms, self.exit) }
    }
}

// ---------------------------------------------------------------- transitions

/// One value on its way from `from` to `to`, started at `start` seconds of the UI clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub from: f32,
    pub to: f32,
    pub start: f64,
    pub ms: f32,
    pub easing: Easing,
}

impl Transition {
    /// At `value` and staying there.
    pub fn rest(value: f32) -> Transition {
        Transition { from: value, to: value, start: 0.0, ms: 0.0, easing: Easing::LINEAR }
    }

    /// How far along it is at `now`, 0 to 1, before the curve.
    fn progress(&self, now: f64) -> f32 {
        if self.ms <= 0.0 { 1.0 } else { (((now - self.start) * 1000.0 / f64::from(self.ms)) as f32).clamp(0.0, 1.0) }
    }

    pub fn value(&self, now: f64) -> f32 {
        let p = self.progress(now);
        if p >= 1.0 { self.to } else { self.from + (self.to - self.from) * self.easing.at(p) }
    }

    pub fn running(&self, now: f64) -> bool {
        self.from != self.to && self.progress(now) < 1.0
    }

    /// Turned to `to`, going on from the value shown at `at` (never a jump), with the time and
    /// curve `timing` gives for that direction.
    pub fn toward(&self, at: f64, to: f32, timing: Timing) -> Transition {
        let from = self.value(at);
        let (ms, easing) = timing.toward(from, to);
        Transition { from, to, start: at, ms, easing }
    }
}

/// Whether the interface moves as little as possible: egui's animation time is 0.
pub fn reduced(ctx: &Context) -> bool {
    ctx.global_style().animation_time <= 0.0
}

fn hosted_id() -> Id {
    Id::unique("motion-hosted")
}

/// The app that hosts a window someone looks at says so, once. Only then do things travel, scale
/// and leave as pictures; an offscreen context (tests, rendering) shows them at rest.
pub fn enable(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(hosted_id(), true));
}

/// Whether overlays and panels move here: in a hosted window, without reduced motion.
pub fn spatial(ctx: &Context) -> bool {
    !reduced(ctx) && ctx.data(|d| d.get_temp::<bool>(hosted_id())).unwrap_or(false)
}

/// The most one frame counts for, when a transition starts after the interface rested: the first
/// frame already shows one frame's worth of movement, never the whole of it.
const FIRST_STEP: f64 = 1.0 / 60.0;

/// Passes a value may go unasked before it counts as gone (a widget unmounted, a view left).
const GONE_PASSES: u64 = 2;

#[derive(Clone, Copy)]
struct Kept {
    transition: Transition,
    seen: f64,
    pass: u64,
}

/// The value kept under `id`, on its way to `target`. The first time it is asked (and again after
/// it went unasked: its widget was gone) it is at the target at once, so nothing moves just because
/// a view appears. It asks for frames only while it moves. Instant under reduced motion and once
/// the window loses focus.
pub fn value(ctx: &Context, id: Id, target: f32, timing: Timing) -> f32 {
    let key = id.with("motion");
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let kept = ctx.data(|d| d.get_temp::<Kept>(key)).filter(|k| pass.saturating_sub(k.pass) <= GONE_PASSES);
    let instant = reduced(ctx) || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
    let transition = match kept {
        Some(k) if !instant && k.transition.to == target => k.transition,
        Some(k) if !instant => k.transition.toward(now - (now - k.seen).clamp(0.0, FIRST_STEP), target, timing),
        _ => Transition::rest(target),
    };
    ctx.data_mut(|d| d.insert_temp(key, Kept { transition, seen: now, pass }));
    if transition.running(now) {
        ctx.request_repaint();
    }
    transition.value(now)
}

/// 0 (absent) to 1 (there): how much of the thing `id` shows while it is `on`.
pub fn presence(ctx: &Context, id: Id, on: bool, timing: Timing) -> f32 {
    value(ctx, id, if on { 1.0 } else { 0.0 }, timing)
}

// ---------------------------------------------------------------- transforms

/// The point a thing grows from and shrinks to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
    Center,
    /// A point of the thing's rectangle, `(0, 0)` its top left and `(1, 1)` its bottom right.
    Norm(f32, f32),
    /// The point of the thing's rectangle nearest to what opened it (the trigger, the pointer),
    /// so a popup placed, flipped or pushed back on screen still grows out of its anchor.
    Anchor(Pos2),
}

impl Pivot {
    pub fn resolve(self, rect: Rect) -> Pos2 {
        match self {
            Pivot::Center => rect.center(),
            Pivot::Norm(x, y) => rect.min + rect.size() * vec2(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)),
            Pivot::Anchor(p) => p.clamp(rect.min, rect.max),
        }
    }
}

/// What a thing starts from when it comes (and ends at when it goes): its opacity, its scale
/// around the pivot, and how many points it travels away from the pivot's side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tracks {
    pub opacity: f32,
    pub scale: f32,
    pub travel: f32,
}

impl Tracks {
    pub const MENU: Tracks = Tracks { opacity: 0.0, scale: 0.96, travel: 6.0 };
    pub const DIALOG: Tracks = Tracks { opacity: 0.0, scale: 0.98, travel: 0.0 };
    pub const TOOLTIP: Tracks = Tracks { opacity: 0.0, scale: 1.0, travel: 4.0 };
    pub const PANEL: Tracks = Tracks { opacity: 0.0, scale: 1.0, travel: 16.0 };

    /// The opacity and the screen transform at presence `p` (0 gone, 1 there) of a thing in
    /// `rect` with `pivot`. It travels from its pivot's side toward its place; the pivot itself
    /// does not move under the scale.
    pub fn sample(&self, p: f32, rect: Rect, pivot: Pivot) -> (f32, TSTransform) {
        let p = p.clamp(0.0, 1.0);
        let at = pivot.resolve(rect);
        let away = rect.center() - at;
        // Along the axis the pivot's side faces: down from an anchor above, and so on.
        let dir = if away.length() < 0.5 {
            Vec2::ZERO
        } else if (away.x / rect.width().max(1.0)).abs() > (away.y / rect.height().max(1.0)).abs() {
            vec2(away.x.signum(), 0.0)
        } else {
            vec2(0.0, away.y.signum())
        };
        let scale = self.scale + (1.0 - self.scale) * p;
        let offset = -dir * self.travel * (1.0 - p);
        let transform = TSTransform { scaling: scale, translation: at.to_vec2() * (1.0 - scale) + offset };
        (self.opacity + (1.0 - self.opacity) * p, transform)
    }
}

// ---------------------------------------------------------------- overlays

/// What kind of floating thing is shown: it decides its time and its tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Menu,
    Dialog,
    /// A dialog that blocks everything under it. Its layer holds the backdrop too, so it only
    /// fades: scaled, the backdrop would show its edges.
    Modal,
    Tooltip,
    /// A side panel or the dock.
    Panel,
}

impl Kind {
    pub fn timing(self) -> Timing {
        match self {
            Kind::Menu => Timing::MENU,
            Kind::Dialog | Kind::Modal => Timing::DIALOG,
            Kind::Tooltip => Timing::TOOLTIP,
            Kind::Panel => Timing::PANEL,
        }
    }

    pub fn tracks(self) -> Tracks {
        match self {
            Kind::Menu => Tracks::MENU,
            Kind::Dialog => Tracks::DIALOG,
            Kind::Modal => Tracks { scale: 1.0, ..Tracks::DIALOG },
            Kind::Tooltip => Tracks::TOOLTIP,
            Kind::Panel => Tracks::PANEL,
        }
    }
}

/// How long a menu's surface takes to open from its anchor edge to its full height (RSB-79). Its
/// rows follow ([`crate::anim::menu_row_in`]), so a menu's whole opening is longer than [`MAX_MS`].
pub const MENU_REVEAL_MS: f32 = 220.0;
/// How far past its rectangle a menu's shadow reaches.
const MENU_SHADOW: f32 = 40.0;

/// What a menu's rows need to know of its opening: the surface's rectangle and whether it opens
/// upward, its anchor below it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Opening {
    pub rect: Rect,
    pub upward: bool,
    /// Opened from the keyboard.
    pub instant: bool,
}

/// Whether a key is down or was pressed this pass: what the keyboard opens shows at once.
pub(crate) fn by_key(ctx: &Context) -> bool {
    ctx.input(|i| !i.keys_down.is_empty() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })))
}

/// Draws the menu on `layer` with `show`, without egui's own fade when the keyboard opened it.
pub(crate) fn unfaded_by_key<R>(ctx: &Context, layer: LayerId, show: impl FnOnce() -> R) -> R {
    if !by_key(ctx) && !opening(ctx, layer).is_some_and(|o| o.instant) {
        return show();
    }
    let time = ctx.global_style().animation_time;
    ctx.global_style_mut(|s| s.animation_time = 0.0);
    let out = show();
    ctx.global_style_mut(|s| s.animation_time = time);
    out
}

/// The opening of the menu on `layer`, once it has been drawn.
pub(crate) fn opening(ctx: &Context, layer: LayerId) -> Option<Opening> {
    let id = overlays_id(ctx);
    let shown =
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Overlays>(id).shown.iter().find(|s| s.key == layer.id).map(|s| (s.rect, s.pivot, s.instant)));
    shown.map(|(rect, pivot, instant)| Opening { rect, upward: opens_upward(rect, pivot), instant })
}

fn opens_upward(rect: Rect, pivot: Pivot) -> bool {
    pivot.resolve(rect).y > rect.max.y - 1.0
}

/// Clips what `layer` painted to the part of its menu in `rect` that has opened `p` (0 to 1) of
/// the way from its anchor edge. Text and icons keep their size: nothing is scaled.
fn reveal(ctx: &Context, layer: LayerId, rect: Rect, upward: bool, p: f32) {
    let height = rect.height() * p;
    let mut open = rect.expand(MENU_SHADOW);
    if upward {
        open.min.y = rect.max.y - height;
    } else {
        open.max.y = rect.min.y + height;
    }
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let count = list.all_entries().len();
        for i in 0..count {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| s.clip_rect = s.clip_rect.intersect(open));
        }
    });
}

/// A thing as it was last drawn: enough to show it leaving after its code stopped drawing it.
#[derive(Clone)]
struct Shown {
    key: Id,
    /// The layer it has to itself, whose transform is this module's; none for a part of a layer.
    layer: Option<LayerId>,
    /// Where its leaving picture is painted.
    order: Order,
    rect: Rect,
    kind: Kind,
    pivot: Pivot,
    opened: f64,
    /// Opened from the keyboard: a menu then shows whole at once.
    instant: bool,
    /// The pass it was last registered in.
    pass: u64,
    shapes: Arc<Vec<ClippedShape>>,
}

#[derive(Clone)]
struct Leaving {
    shown: Shown,
    since: f64,
}

#[derive(Clone, Default)]
struct Overlays {
    shown: Vec<Shown>,
    leaving: Vec<Leaving>,
}

fn overlays_id(ctx: &Context) -> Id {
    Id::unique(("motion-overlays", ctx.viewport_id()))
}

/// Keeps `shown` for this pass and returns when it opened and the pivot it opened with, which it
/// keeps wherever the pointer goes meanwhile.
fn register(ctx: &Context, shown: Shown) -> (f64, Pivot, bool) {
    // Before the lock below: it reads the context too.
    let id = overlays_id(ctx);
    ctx.data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Overlays>(id);
        all.leaving.retain(|l| l.shown.key != shown.key);
        match all.shown.iter_mut().find(|s| s.key == shown.key) {
            Some(s) => {
                let (opened, pivot, instant) = (s.opened, s.pivot, s.instant);
                *s = Shown { opened, pivot, instant, ..shown };
                (opened, pivot, instant)
            }
            None => {
                let first = (shown.opened, shown.pivot, shown.instant);
                all.shown.push(shown);
                first
            }
        }
    })
}

/// What `layer` has painted this pass, from its shape `first` on.
fn painted(ctx: &Context, layer: LayerId, first: usize) -> Vec<ClippedShape> {
    ctx.graphics(|g| g.get(layer).map(|list| list.all_entries().skip(first).cloned().collect()).unwrap_or_default())
}

/// Where [`keep`] starts its picture: how many shapes `layer` holds now.
pub fn mark(ctx: &Context, layer: LayerId) -> usize {
    ctx.graphics(|g| g.get(layer).map_or(0, |list| list.all_entries().len()))
}

/// Says that `layer` showed an overlay of `kind` in `rect` this pass; call it right after the
/// overlay drew. It comes with its kind's scale and travel out of `pivot` (egui's own fade is the
/// opacity of an entrance), and once a pass no longer calls this it is shown leaving: a picture of
/// it fading out, which takes no input.
pub fn overlay(ctx: &Context, layer: LayerId, rect: Rect, kind: Kind, pivot: Pivot) {
    if !spatial(ctx) {
        return;
    }
    let shapes = Arc::new(painted(ctx, layer, 0));
    if shapes.is_empty() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let instant = by_key(ctx);
    let shown = Shown { key: layer.id, layer: Some(layer), order: layer.order, rect, kind, pivot, opened: now, instant, pass, shapes };
    let (opened, pivot, instant) = register(ctx, shown);
    if kind == Kind::Menu {
        let age = ((now - opened) * 1000.0) as f32 + FIRST_STEP as f32 * 1000.0;
        if !instant && age < MENU_REVEAL_MS {
            reveal(ctx, layer, rect, opens_upward(rect, pivot), crate::anim::ease_out(age / MENU_REVEAL_MS));
            ctx.request_repaint();
        }
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
        return;
    }
    let timing = kind.timing();
    let t = Transition { from: 0.0, to: 1.0, start: opened - FIRST_STEP, ms: timing.in_ms, easing: timing.enter };
    let (_, transform) = kind.tracks().sample(t.value(now), rect, pivot);
    let transform = if t.running(now) {
        ctx.request_repaint();
        transform
    } else {
        TSTransform::IDENTITY
    };
    ctx.set_transform_layer(layer, transform);
}

/// [`overlay`] for a menu, flyout or popup drawn as `response`: it grows out of where the pointer
/// was as it opened.
pub fn menu(response: &egui::Response) {
    let at = response.ctx.input(|i| i.pointer.latest_pos()).unwrap_or(response.rect.min);
    overlay(&response.ctx, response.layer_id, response.rect, Kind::Menu, Pivot::Anchor(at));
}

/// [`overlay`] for a dialog window drawn as `response`: it grows from its centre.
pub fn dialog(response: &egui::Response) {
    overlay(&response.ctx, response.layer_id, response.rect, Kind::Dialog, Pivot::Center);
}

/// [`overlay`] for a blocking dialog drawn as `response`.
pub fn modal(response: &egui::Response) {
    overlay(&response.ctx, response.layer_id, response.rect, Kind::Modal, Pivot::Center);
}

/// Says that the part of `layer` painted since `first` (see [`mark`]) showed the thing `key` in
/// `rect` this pass, so that it is shown leaving once a pass no longer calls this. Its entrance is
/// the caller's (see [`presence`]).
pub fn keep(ctx: &Context, key: Id, layer: LayerId, first: usize, rect: Rect, kind: Kind, pivot: Pivot) {
    if !spatial(ctx) {
        return;
    }
    let shapes = Arc::new(painted(ctx, layer, first));
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    register(ctx, Shown { key, layer: None, order: Order::Middle, rect, kind, pivot, opened: now, instant: false, pass, shapes });
}

/// Once per pass of each window, after everything drew: tooltips get their motion, and whatever no
/// one registered this pass is leaving and is painted fading out until its time is up.
pub fn end_pass(ctx: &Context) {
    // Every tooltip is one, wherever it was asked for.
    let tooltips: Vec<LayerId> = ctx.memory(|m| m.areas().visible_layer_ids().into_iter().filter(|l| l.order == Order::Tooltip).collect());
    for layer in tooltips {
        if let Some(rect) = ctx.memory(|m| m.area_rect(layer.id)) {
            let at = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(rect.min);
            overlay(ctx, layer, rect, Kind::Tooltip, Pivot::Anchor(at));
        }
    }
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let instant = reduced(ctx) || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
    let key = overlays_id(ctx);
    let (gone, leaving) = ctx.data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Overlays>(key);
        let (kept, gone): (Vec<Shown>, Vec<Shown>) = std::mem::take(&mut all.shown).into_iter().partition(|s| s.pass == pass);
        all.shown = kept;
        all.leaving.extend(gone.iter().map(|shown| Leaving { shown: shown.clone(), since: now - FIRST_STEP }));
        all.leaving.retain(|l| !instant && now - l.since < f64::from(l.shown.kind.timing().out_ms) / 1000.0);
        (gone, all.leaving.clone())
    });
    for layer in gone.iter().filter_map(|s| s.layer) {
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
    }
    for l in &leaving {
        let timing = l.shown.kind.timing();
        let there = 1.0 - Transition { from: 0.0, to: 1.0, start: l.since, ms: timing.out_ms, easing: timing.exit }.value(now);
        let (opacity, transform) = l.shown.kind.tracks().sample(there, l.shown.rect, l.shown.pivot);
        let mut painter = ctx.layer_painter(LayerId::new(l.shown.order, l.shown.key.with("motion-leaving")));
        painter.set_opacity(opacity);
        for clipped in l.shown.shapes.iter() {
            let mut shape = clipped.shape.clone();
            shape.transform(transform);
            painter.with_clip_rect(transform.mul_rect(clipped.clip_rect)).add(shape);
        }
    }
    if !leaving.is_empty() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, pos2};

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_curves_start_and_end_exactly_and_never_overshoot() {
        for e in [Easing::ENTER, Easing::EXIT, Easing::REFLOW, Easing::LINEAR] {
            assert_eq!((e.at(0.0), e.at(1.0), e.at(-1.0), e.at(2.0)), (0.0, 1.0, 0.0, 1.0));
            let mut last = 0.0;
            for k in 0..=50 {
                let v = e.at(k as f32 / 50.0);
                assert!(v >= last - 1e-5 && v <= 1.0, "{e:?} is monotone without overshoot: {v}");
                last = v;
            }
        }
        assert!(Easing::ENTER.at(0.25) > 0.5, "an entrance is quick at first");
        assert!(Easing::EXIT.at(0.25) < 0.25, "an exit is slow at first");
    }

    #[test]
    fn no_token_is_longer_than_the_cap() {
        for t in [Timing::PRESS, Timing::HOVER, Timing::CHIP, Timing::TOOLTIP, Timing::MENU, Timing::DIALOG, Timing::PANEL] {
            assert!(t.in_ms <= MAX_MS && t.out_ms <= MAX_MS, "{t:?}");
        }
        assert_eq!((Timing::MENU.in_ms, Timing::MENU.out_ms), (140.0, 100.0));
        assert_eq!((Timing::DIALOG.in_ms, Timing::DIALOG.out_ms), (180.0, 120.0));
        assert_eq!((Timing::PANEL.in_ms, Timing::PANEL.out_ms), (200.0, 160.0));
        assert_eq!(Timing::new(900.0, 900.0).in_ms, MAX_MS);
    }

    #[test]
    fn a_transition_reverses_from_the_value_it_shows() {
        let up = Transition::rest(0.0).toward(1.0, 1.0, Timing::PANEL);
        assert_eq!(up.value(1.0), 0.0);
        let mid = up.value(1.05);
        assert!(mid > 0.0 && mid < 1.0);
        let down = up.toward(1.05, 0.0, Timing::PANEL);
        assert!(close(down.value(1.05), mid), "no jump");
        assert_eq!((down.ms, down.easing), (PANEL_OUT_MS, Easing::EXIT));
        assert!(down.value(1.1) < mid);
        assert!(down.running(1.1) && !down.running(2.0));
        assert_eq!(down.value(2.0), 0.0);
    }

    fn pass(ctx: &Context, time: f64, events: Vec<egui::Event>, add: impl FnOnce(&Context)) -> egui::FullOutput {
        let input =
            RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0))), events, ..Default::default() };
        let mut add = Some(add);
        let mut out = ctx.run_ui(input, |ui| {
            if let Some(add) = add.take() {
                add(ui.ctx());
            }
        });
        out.textures_delta.clear();
        out
    }

    fn ask(ctx: &Context, time: f64, on: bool) -> (f32, bool) {
        let mut v = 0.0;
        let out = pass(ctx, time, vec![], |ctx| v = presence(ctx, Id::unique("p"), on, Timing::PANEL));
        (v, out.viewport_output.values().any(|o| o.repaint_delay.is_zero()))
    }

    /// Settle the context's own first-frame repaints.
    fn settled() -> Context {
        let ctx = Context::default();
        for k in 0..4 {
            pass(&ctx, f64::from(k) * 0.01, vec![], |_| {});
        }
        ctx
    }

    #[test]
    fn nothing_moves_on_first_sight_and_an_idle_window_stays_idle() {
        let ctx = settled();
        assert_eq!(ask(&ctx, 1.0, true).0, 1.0, "there at once");
        for k in 1..4 {
            let (v, repaint) = ask(&ctx, 1.0 + f64::from(k) * 0.016, true);
            assert_eq!(v, 1.0);
            assert!(!repaint || k == 1, "no frame is asked for at rest");
        }
    }

    #[test]
    fn a_change_moves_asks_for_frames_and_stops() {
        let ctx = settled();
        ask(&ctx, 1.0, false);
        let (first, repaint) = ask(&ctx, 1.016, true);
        assert!(first > 0.0 && first < 1.0 && repaint, "moving from the first frame: {first}");
        let (mid, _) = ask(&ctx, 1.08, true);
        assert!(mid > first);
        let (back, _) = ask(&ctx, 1.096, false);
        assert!(back > 0.0 && back <= mid + 0.05, "interrupted: goes on from where it was: {mid} -> {back}");
        ask(&ctx, 2.0, false);
        let (end, repaint) = ask(&ctx, 2.016, false);
        assert_eq!(end, 0.0);
        assert!(!repaint, "no frames once it is done");
    }

    #[test]
    fn reduced_motion_focus_loss_and_unmounting_end_at_once() {
        let ctx = settled();
        ask(&ctx, 1.0, false);
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        assert_eq!(ask(&ctx, 1.016, true).0, 1.0);
        let ctx = settled();
        ask(&ctx, 1.0, false);
        ask(&ctx, 1.016, true);
        let mut v = 0.0;
        pass(&ctx, 1.03, vec![egui::Event::WindowFocused(false)], |ctx| v = presence(ctx, Id::unique("p"), true, Timing::PANEL));
        assert_eq!(v, 1.0, "a window out of focus does not keep animating");
        // Unasked for a few passes: gone. Asked again, it is where it should be.
        let ctx = settled();
        ask(&ctx, 1.0, false);
        for k in 0..4 {
            pass(&ctx, 1.1 + f64::from(k) * 0.016, vec![], |_| {});
        }
        assert_eq!(ask(&ctx, 1.3, true).0, 1.0);
    }

    #[test]
    fn the_pivot_stays_put_at_every_placement() {
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 120.0));
        // Anchors above, below, left and right of the popup, and one pushed past its corner.
        let anchors = [pos2(200.0, 90.0), pos2(200.0, 240.0), pos2(90.0, 160.0), pos2(320.0, 160.0), pos2(400.0, 0.0)];
        for anchor in anchors {
            let at = Pivot::Anchor(anchor).resolve(rect);
            assert!(rect.contains(at), "{anchor:?} is held to the popup");
            for p in [0.0, 0.25, 0.5, 1.0] {
                let (opacity, t) = Tracks { travel: 0.0, ..Tracks::MENU }.sample(p, rect, Pivot::Anchor(anchor));
                assert!((t * at - at).length() < 1e-2, "{anchor:?} at {p}: the pivot moved");
                assert!(close(opacity, p));
                assert!(close(t.scaling, 0.96 + 0.04 * p));
            }
            assert_eq!(Tracks::MENU.sample(1.0, rect, Pivot::Anchor(anchor)).1, TSTransform::IDENTITY);
        }
        // It comes from its anchor's side: an anchor above means starting higher.
        let (_, from_above) = Tracks::MENU.sample(0.0, rect, Pivot::Anchor(pos2(200.0, 90.0)));
        assert!((from_above * rect.center()).y < rect.center().y);
        let (_, from_right) = Tracks::MENU.sample(0.0, rect, Pivot::Anchor(pos2(320.0, 160.0)));
        assert!((from_right * rect.center()).x > rect.center().x);
        assert_eq!(Pivot::Norm(0.0, 1.0).resolve(rect), rect.left_bottom());
        assert_eq!(Pivot::Center.resolve(rect), rect.center());
    }

    /// The popup's rectangle in a frame: at its size, or a little smaller while it moves (and
    /// then a little see-through).
    fn painted(out: &egui::FullOutput) -> usize {
        out.shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if (90.0..101.0).contains(&r.rect.width()))).count()
    }

    fn popup(ctx: &Context) {
        popup_of(ctx, Kind::Dialog);
    }

    fn popup_of(ctx: &Context, kind: Kind) {
        let area = egui::Area::new(Id::unique("popup")).order(Order::Foreground).fixed_pos(pos2(50.0, 50.0)).fade_in(false).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(100.0, 60.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(1, 2, 3));
        });
        overlay(ctx, area.response.layer_id, area.response.rect, kind, Pivot::Norm(0.0, 0.0));
    }

    #[test]
    fn an_overlay_comes_from_its_pivot_and_is_shown_leaving() {
        let ctx = settled();
        enable(&ctx);
        let frame = |t: f64, open: bool| {
            pass(&ctx, t, vec![], |ctx| {
                if open {
                    popup(ctx);
                }
                end_pass(ctx);
            })
        };
        frame(1.0, true);
        let moving = ctx.layer_transform_to_global(LayerId::new(Order::Foreground, Id::unique("popup"))).expect("it is scaled while it comes");
        assert!(moving.scaling < 1.0);
        for k in 1..20 {
            frame(1.0 + f64::from(k) * 0.016, true);
        }
        assert!(ctx.layer_transform_to_global(LayerId::new(Order::Foreground, Id::unique("popup"))).is_none(), "and rests unscaled");
        // Closed: a picture of it fades for its exit time, then nothing is left and nothing asks.
        assert_eq!(painted(&frame(2.0, false)), 1);
        assert_eq!(painted(&frame(2.05, false)), 1);
        assert_eq!(painted(&frame(2.2, false)), 0);
        let out = frame(2.22, false);
        assert!(!out.viewport_output.values().any(|o| o.repaint_delay.is_zero()));
    }

    #[test]
    fn a_menu_opens_from_its_anchor_edge_without_scaling() {
        let ctx = settled();
        enable(&ctx);
        let layer = LayerId::new(Order::Foreground, Id::unique("popup"));
        // How much of the popup's 60 pt the frame leaves unclipped.
        let shown = |t: f64, events: Vec<egui::Event>| {
            let out = pass(&ctx, t, events, |ctx| {
                popup_of(ctx, Kind::Menu);
                end_pass(ctx);
            });
            assert!(ctx.layer_transform_to_global(layer).is_none(), "nothing is scaled");
            let c = out.shapes.iter().find(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.rect.width() == 100.0))?;
            Some(c.clip_rect.intersect(c.shape.visual_bounding_rect()))
        };
        // egui sizes a new area in a pass that paints nothing.
        shown(1.0, vec![]);
        let first = shown(1.016, vec![]).expect("painted");
        assert_eq!(first.min.y, 50.0, "the anchor edge stays");
        assert!(first.height() < 60.0, "{first:?}");
        for k in 1..20 {
            shown(1.016 + f64::from(k) * 0.016, vec![]);
        }
        assert_eq!(shown(1.4, vec![]).expect("painted").height(), 60.0);
    }

    #[test]
    fn a_menu_closed_while_it_opens_starts_over_when_it_is_opened_again() {
        let ctx = settled();
        enable(&ctx);
        let layer = LayerId::new(Order::Foreground, Id::unique("popup"));
        let frame = |t: f64, open: bool| {
            let out = pass(&ctx, t, vec![], |ctx| {
                if open {
                    popup_of(ctx, Kind::Menu);
                }
                end_pass(ctx);
            });
            let c = out.shapes.iter().find(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.rect.width() == 100.0));
            c.map(|c| c.clip_rect.intersect(c.shape.visual_bounding_rect()).height())
        };
        frame(1.0, true);
        let early = frame(1.016, true).expect("painted");
        for k in 2..6 {
            frame(1.0 + f64::from(k) * 0.016, true);
        }
        // Closed half way, gone after its exit, then opened again.
        for k in 0..30 {
            frame(1.1 + f64::from(k) * 0.016, false);
        }
        assert!(opening(&ctx, layer).is_none(), "nothing is left of it");
        frame(2.0, true);
        let again = frame(2.016, true).expect("painted");
        assert!((again - early).abs() < 0.5, "from the anchor edge again: {again} against {early}");
    }

    /// The whole editor in a hosted window: a menu and a side panel come, rest and leave, and the
    /// window goes quiet; with reduced motion nothing does any of it.
    #[test]
    fn a_hosted_editor_moves_menus_and_panels_and_then_rests() {
        use crate::live_tests::{Harness, has_text};
        let menu = LayerId::new(Order::Foreground, Id::unique("ctx_menu"));
        for reduce in [false, true] {
            let (mut h, rect) = Harness::new();
            enable(&h.ctx);
            h.app.session.prefs.reduce_motion = reduce;
            for _ in 0..30 {
                h.frame(vec![]);
            }
            h.app.ui.context_menu = Some((pos2(700.0, 300.0), vec![rect]));
            h.frame(vec![]);
            h.frame(vec![]);
            let cut = h.ctx.graphics(|g| g.get(menu).is_none());
            assert!(!cut, "the menu is drawn");
            assert_eq!(opening(&h.ctx, menu).is_some(), !reduce, "reduce {reduce}: it opens from its edge");
            for _ in 0..20 {
                h.frame(vec![]);
            }
            assert!(h.ctx.layer_transform_to_global(menu).is_none(), "reduce {reduce}: and rests");
            h.app.ui.context_menu = None;
            let (shapes, _) = h.frame(vec![]);
            assert_eq!(has_text(&shapes, "Copy as"), !reduce, "reduce {reduce}: a picture of it leaves");
            for _ in 0..12 {
                h.frame(vec![]);
            }
            let (shapes, _) = h.frame(vec![]);
            assert!(!has_text(&shapes, "Copy as"), "reduce {reduce}: and is gone");

            // The layers panel: the canvas takes the room at once, the panel leaves as a picture.
            let canvas = h.app.canvas.rect;
            h.app.run("view.leftSidebar", serde_json::json!({}));
            h.frame(vec![]);
            let (shapes, _) = h.frame(vec![]);
            assert!(h.app.canvas.rect.min.x < canvas.min.x, "reduce {reduce}: no wait for the canvas");
            assert_eq!(has_text(&shapes, "Pages"), !reduce, "reduce {reduce}: the panel is still leaving");
            for _ in 0..20 {
                h.frame(vec![]);
            }
            let (shapes, _) = h.frame(vec![]);
            assert!(!has_text(&shapes, "Pages"), "reduce {reduce}");
            assert!(h.goes_quiet(), "reduce {reduce}: no frames at rest");
        }
    }
}
