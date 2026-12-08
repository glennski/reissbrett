//! Fast, quiet micro-animations of the interface (RSB-162), one place for the timings and the
//! helpers the shared controls use, so no screen needs animation code of its own.
//!
//! The rules (design context "UI-Mikroanimationen"): the interface reacts at once and an animation
//! accompanies the reaction, never blocks it. Effects last 60 to 160 ms; the whole choreography of
//! a menu ends within [`BUDGET_MS`]. No bounce, no loops, nothing starts when a view merely loads
//! (egui's `animate_*` start at their target the first time they are asked). A new target
//! interrupts a running animation and goes on from the value it shows, so quick open, close and
//! open again never queue up. With reduced motion (the system setting or Preferences, which make
//! [`crate::theme::apply_with`] set egui's `animation_time` to 0) every helper returns the end
//! state at once.
//!
//! Repaints: egui's `animate_*` ask for another frame only while a value is between its ends, and
//! [`menu_row_in`] only while a row is still fading in, so an idle window stays idle.
//!
//! These are the controls' own transitions. The animation clips a person designs in a document
//! (Motion, RSB-120) are a different thing and are not touched here.

use std::f32::consts::{FRAC_PI_2, PI};

use egui::{Color32, Context, CornerRadius, Id, Mesh, Painter, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, vec2};

use crate::icons::{self, Icon};

/// Hover: background and outline.
pub const HOVER_MS: f32 = 80.0;
/// Press feedback.
pub const PRESS_MS: f32 = 60.0;
/// Release and leaving: hover going away, a menu closing.
pub const EXIT_MS: f32 = 90.0;
/// A dropdown's surface opening (also how long egui fades a popup or window in, see
/// [`SURFACE_S`]).
pub const SURFACE_MS: f32 = 140.0;
/// One dropdown row fading in.
pub const ROW_MS: f32 = 90.0;
/// How much later each following dropdown row starts.
pub const ROW_STAGGER_MS: f32 = 12.0;
/// The most the stagger adds, however long the menu is.
pub const ROW_STAGGER_CAP_MS: f32 = 60.0;
/// Where the first row starts after the menu opened.
pub const ROW_DELAY_MS: f32 = 20.0;
/// A chevron turning, a checkbox or radio confirming, a selection indicator moving.
pub const TOGGLE_MS: f32 = 100.0;
/// A section opening or closing.
pub const SECTION_MS: f32 = 120.0;
/// Upper bound of any choreography, delays included.
pub const BUDGET_MS: f32 = 180.0;
/// How long the cursor glow fades in and out.
pub const GLOW_FADE_MS: f32 = 140.0;
/// The cursor glow's radius in points.
pub const GLOW_RADIUS: f32 = 80.0;
/// The glow's opacity at its centre, at most.
pub const GLOW_ALPHA: f32 = 0.16;

/// [`SURFACE_MS`] in seconds, egui's `Style::animation_time`: popups, menus and windows fade in over it.
pub const SURFACE_S: f32 = SURFACE_MS / 1000.0;

/// Whether the interface moves as little as possible: egui's animation time is 0.
pub fn reduced(ctx: &Context) -> bool {
    ctx.global_style().animation_time <= 0.0
}

/// The cubic Bezier curve through (0, 0) and (1, 1) with control points (`x1`, `y1`), (`x2`,
/// `y2`), as CSS `cubic-bezier` evaluates it: the output for the input `x` in 0 to 1.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let at = |a: f32, b: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * a * u * v * v + 3.0 * b * u * u * v + u * u * u
    };
    let x = x.clamp(0.0, 1.0);
    // x grows with u, so bisect for the u of this x.
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if at(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, 0.5 * (lo + hi))
}

/// The curve of things appearing and moving, `cubic-bezier(0.20, 0.80, 0.20, 1.00)`: quick at
/// the start, soft at the end.
pub fn ease_out(x: f32) -> f32 {
    bezier(0.2, 0.8, 0.2, 1.0, x)
}

/// 0 to 1 and back: how much `on` is on, easing over `ms` (`ms` is the time of a whole turn). The
/// value is 0 or 1 the first time it is asked, moves toward a new target from where it is and
/// asks for repaints only while it is between 0 and 1. Instant under reduced motion.
pub fn fade(ctx: &Context, id: Id, on: bool, ms: f32) -> f32 {
    if reduced(ctx) {
        return if on { 1.0 } else { 0.0 };
    }
    let raw = ctx.animate_bool_with_time_and_easing(id, on, ms / 1000.0, egui::emath::easing::linear);
    // One curve for both directions, so reversing continues from the value on screen. The ends
    // are exact: nothing is on, or all of it is, once the fade is over.
    if raw <= 0.0 {
        0.0
    } else if raw >= 1.0 {
        1.0
    } else {
        ease_out(raw)
    }
}

/// How hovered `resp` is, 0 to 1 ([`HOVER_MS`] in, [`EXIT_MS`] out); 0 when not `enabled`.
pub fn hover(ui: &Ui, resp: &Response, enabled: bool) -> f32 {
    let on = enabled && resp.hovered();
    fade(ui.ctx(), resp.id.with("anim-hover"), on, if on { HOVER_MS } else { EXIT_MS })
}

/// How lit `resp` is, 0 to 1, for a highlight the caller decides (`on`): in over [`HOVER_MS`], out
/// over [`EXIT_MS`]. The rows of a menu use it, where the pointer's aim or the keyboard, not only
/// the hover, lights a row.
pub fn lit(ui: &Ui, resp: &Response, on: bool) -> f32 {
    fade(ui.ctx(), resp.id.with("anim-lit"), on, if on { HOVER_MS } else { EXIT_MS })
}

/// How pressed `resp` is, 0 to 1 ([`PRESS_MS`] in, [`EXIT_MS`] out); 0 when not `enabled`.
pub fn press(ui: &Ui, resp: &Response, enabled: bool) -> f32 {
    let on = enabled && resp.is_pointer_button_down_on();
    fade(ui.ctx(), resp.id.with("anim-press"), on, if on { PRESS_MS } else { EXIT_MS })
}

/// The wash of a control the pointer is over, `rect` with `radius`: `tone` fading in over
/// [`HOVER_MS`] and out over [`EXIT_MS`], then the pressed tone over it while the button is down
/// ([`PRESS_MS`]). Paints nothing at rest, so callers use it in place of "if hovered, fill". Under
/// reduced motion the states switch at once, as they did before.
pub fn wash(ui: &Ui, resp: &Response, rect: Rect, radius: impl Into<CornerRadius>, tone: Color32) {
    let (h, p) = (hover(ui, resp, true), press(ui, resp, true));
    if h <= 0.0 && p <= 0.0 {
        return;
    }
    let pressed = crate::theme::Tokens::get(ui.ctx()).pressed;
    ui.painter().rect_filled(rect, radius, mix(tone.gamma_multiply(h), pressed, p));
}

/// [`wash`] for a control that is also on (selected, open, current): the wash is at least as
/// strong as the "on" amount, which fades in over [`TOGGLE_MS`] and out over [`EXIT_MS`], so a
/// selection overlaps the hover instead of switching.
pub fn wash_on(ui: &Ui, resp: &Response, on: bool, rect: Rect, radius: impl Into<CornerRadius>, tone: Color32) {
    let kept = fade(ui.ctx(), resp.id.with("anim-on"), on, if on { TOGGLE_MS } else { EXIT_MS });
    let (h, p) = (hover(ui, resp, true).max(kept), press(ui, resp, true));
    if h <= 0.0 && p <= 0.0 {
        return;
    }
    let pressed = crate::theme::Tokens::get(ui.ctx()).pressed;
    ui.painter().rect_filled(rect, radius, mix(tone.gamma_multiply(h), pressed, p));
}

/// A control that is either on or washed by the pointer: `on_tone` fades in over [`TOGGLE_MS`]
/// as it turns on (and out over [`EXIT_MS`]), while the hover wash goes the other way, so a click
/// that selects it moves from one fill to the other instead of switching.
pub fn state_wash(ui: &Ui, resp: &Response, on: bool, rect: Rect, radius: impl Into<CornerRadius>, on_tone: Color32, hover_tone: Color32) {
    let s = fade(ui.ctx(), resp.id.with("anim-on"), on, if on { TOGGLE_MS } else { EXIT_MS });
    let (h, p) = (hover(ui, resp, true), press(ui, resp, true));
    if s <= 0.0 && h <= 0.0 && p <= 0.0 {
        return;
    }
    let pressed = crate::theme::Tokens::get(ui.ctx()).pressed;
    let wash = mix(hover_tone.gamma_multiply(h), pressed, p * (1.0 - s));
    ui.painter().rect_filled(rect, radius, mix(wash, on_tone, s));
}

/// The outline of a control the pointer is over: `stroke` fading in over [`HOVER_MS`] and out
/// over [`EXIT_MS`], inside `rect`. Paints nothing at rest.
pub fn ring(ui: &Ui, resp: &Response, rect: Rect, radius: impl Into<CornerRadius>, stroke: Stroke) {
    let h = hover(ui, resp, true);
    if h > 0.0 {
        ui.painter().rect_stroke(rect, radius, Stroke::new(stroke.width, stroke.color.gamma_multiply(h)), StrokeKind::Inside);
    }
}

/// `a` moved `t` (0 to 1) of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 {
        a
    } else if t >= 1.0 {
        b
    } else {
        a.lerp_to_gamma(b, t)
    }
}

/// A position that glides to `target` in `ms` (instant under reduced motion), continuing from
/// where it is when the target changes: the selection indicator of a segmented control.
pub fn slide(ctx: &Context, id: Id, target: f32, ms: f32) -> f32 {
    if reduced(ctx) {
        return target;
    }
    ctx.animate_value_with_time(id, target, ms / 1000.0)
}

/// Whether `resp` has the keyboard focus the keyboard gave it. A control that took focus from a
/// click shows no focus ring (the pointer already says where it is).
pub fn keyboard_focus(ui: &Ui, resp: &Response) -> bool {
    let ctx = ui.ctx();
    let key = resp.id.with("anim-keyboard-focus");
    if resp.gained_focus() {
        let by_pointer = ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        ctx.data_mut(|d| d.insert_temp(key, !by_pointer));
    }
    resp.has_focus() && ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(true)
}

/// The ring of a control the keyboard is on: a neutral 1.5 px outline plus a 3 px halo. No glow:
/// the keyboard has no cursor position.
pub fn focus_ring(painter: &Painter, rect: Rect, radius: u8, color: Color32) {
    painter.rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.5, color), StrokeKind::Inside);
    painter.rect_stroke(rect, CornerRadius::same(radius.saturating_add(3)), Stroke::new(3.0, color.gamma_multiply(0.35)), StrokeKind::Outside);
}

// ---------------------------------------------------------------- cursor glow

/// How many rays the glow's outline is sampled with.
const GLOW_RAYS: usize = 32;

/// Signed distance of `p` to the rounded rectangle `rect` with corner radius `corner`: negative
/// inside.
fn rounded_distance(rect: Rect, corner: f32, p: Pos2) -> f32 {
    let half = rect.size() * 0.5;
    let corner = corner.min(half.x.min(half.y)).max(0.0);
    let q = (p - rect.center()).abs() - half + vec2(corner, corner);
    vec2(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - corner
}

/// The glow of a control: its centre (the pointer, held inside the control's rounded shape) and
/// the outline of the lit area, as points with their strength (1 at the centre, 0 at `reach`),
/// the disc of radius `reach` cut by the rounded rectangle. A triangle fan from the centre over the
/// outline gives the radial falloff exactly along every ray.
fn glow_outline(rect: Rect, corner: f32, pointer: Pos2, reach: f32) -> (Pos2, Vec<(Pos2, f32)>) {
    let mut centre = pointer.clamp(rect.min, rect.max);
    if rounded_distance(rect, corner, centre) > 0.0 {
        // In a rounded-off corner: move toward the middle until inside.
        let middle = rect.center();
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..12 {
            let mid = 0.5 * (lo + hi);
            if rounded_distance(rect, corner, centre.lerp(middle, mid)) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        centre = centre.lerp(middle, hi);
    }
    let ring = (0..GLOW_RAYS)
        .map(|k| {
            let angle = k as f32 / GLOW_RAYS as f32 * 2.0 * PI;
            let dir = vec2(angle.cos(), angle.sin());
            let reaches = |d: f32| rounded_distance(rect, corner, centre + dir * d) <= 0.0;
            let distance = if reaches(reach) {
                reach
            } else {
                let (mut lo, mut hi) = (0.0_f32, reach);
                for _ in 0..14 {
                    let mid = 0.5 * (lo + hi);
                    if reaches(mid) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                lo
            };
            (centre + dir * distance, 1.0 - distance / reach)
        })
        .collect();
    (centre, ring)
}

/// Paints the glow: `tone` at up to `alpha` opacity around `pointer`, clipped to `rect` with
/// `corner`.
fn paint_glow(painter: &Painter, rect: Rect, corner: f32, pointer: Pos2, tone: Color32, alpha: f32) {
    let (centre, ring) = glow_outline(rect, corner, pointer, GLOW_RADIUS);
    let colour = |strength: f32| {
        let a = (alpha * strength * 255.0).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), a)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(centre, colour(1.0));
    for (p, strength) in &ring {
        mesh.colored_vertex(*p, colour(*strength));
    }
    let n = ring.len() as u32;
    for k in 0..n {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

/// The cursor glow of a button: a soft radial light of `tone` around the pointer, clipped to the
/// button's `rect` and `corner` radius, fading in and out over [`GLOW_FADE_MS`]. It follows the
/// pointer directly and shows only while `enabled` and hovered, never for the keyboard. `quiet`
/// (0 to 1, the press) halves it. Paint it over the fill and under the label.
pub fn glow(ui: &Ui, resp: &Response, rect: Rect, corner: f32, tone: Color32, enabled: bool, quiet: f32) {
    let ctx = ui.ctx();
    let key = resp.id.with("anim-glow-at");
    let hovering = enabled && resp.hovered();
    if hovering && let Some(p) = resp.hover_pos() {
        ctx.data_mut(|d| d.insert_temp(key, p));
    }
    let shown = fade(ctx, resp.id.with("anim-glow"), hovering, GLOW_FADE_MS);
    if shown <= 0.0 {
        return;
    }
    // While it fades out the glow stays where the pointer left.
    let at = ctx.data(|d| d.get_temp::<Pos2>(key)).unwrap_or_else(|| rect.center());
    paint_glow(ui.painter(), rect, corner, at, tone, GLOW_ALPHA * shown * (1.0 - 0.5 * quiet));
}

// ---------------------------------------------------------------- chevrons

/// Where a chevron points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Down,
    Up,
    Right,
    Left,
}

impl Pose {
    /// The turn from the down chevron, in radians.
    fn angle(self) -> f32 {
        match self {
            Pose::Down => 0.0,
            Pose::Up => PI,
            Pose::Right => -FRAC_PI_2,
            Pose::Left => FRAC_PI_2,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Pose::Down => Icon::Chevron,
            Pose::Up => Icon::ChevronUp,
            Pose::Right => Icon::ChevronRight,
            Pose::Left => Icon::ChevronLeft,
        }
    }
}

/// A chevron in `rect` that turns to `pose` over [`TOGGLE_MS`] when the pose changes. At rest it
/// is the icon itself; only while it turns is it drawn as a rotated line.
pub fn chevron(ui: &Ui, id: Id, rect: Rect, pose: Pose, color: Color32) {
    let target = pose.angle();
    let angle = slide(ui.ctx(), id, target, TOGGLE_MS);
    if (angle - target).abs() < 1e-3 {
        icons::paint(ui.painter(), rect, pose.icon(), color);
        return;
    }
    // The icons' own scale and line width (icons::paint): a 16-unit glyph, whole physical pixels.
    let ppp = ui.ctx().pixels_per_point();
    let k = rect.width().min(rect.height()) * ppp / 16.0;
    let k = if k >= 1.0 { (k * 4.0).floor() / 4.0 } else { k };
    let scale = k / ppp;
    let width = (k * 0.9).round().max(1.0) / ppp;
    let (sin, cos) = angle.sin_cos();
    let points = [(-3.5_f32, -2.0_f32), (0.0, 1.5), (3.5, -2.0)]
        .iter()
        .map(|&(x, y)| rect.center() + vec2(x * cos - y * sin, x * sin + y * cos) * scale)
        .collect::<Vec<_>>();
    ui.painter().add(Shape::line(points, Stroke::new(width, color)));
}

// ---------------------------------------------------------------- menu rows

/// What is remembered of an open menu layer.
#[derive(Clone, Copy)]
struct Opened {
    /// When it opened, in egui time.
    since: f64,
    /// The pass its rows were last drawn in.
    pass: u64,
}

/// A menu whose rows were last drawn this many passes ago or fewer is the same menu, still open.
const SAME_MENU_PASSES: u64 = 2;

/// When row `i` starts, in ms after the menu opened.
pub fn row_delay_ms(i: usize) -> f32 {
    ROW_DELAY_MS + (i as f32 * ROW_STAGGER_MS).min(ROW_STAGGER_CAP_MS)
}

/// How visible row `i` is `elapsed_ms` after its menu opened, 0 to 1.
pub fn row_opacity(elapsed_ms: f32, i: usize) -> f32 {
    ease_out((elapsed_ms - row_delay_ms(i)) / ROW_MS)
}

/// The latest any row of any menu is fully shown, in ms after the menu opened.
pub fn rows_end_ms() -> f32 {
    row_delay_ms(usize::MAX) + ROW_MS
}

/// Fades the menu row at `row` (just allocated, with its response `resp`) in as the rows of an
/// opening menu do: row `i` starts `20 + min(i * 12, 60)` ms after the menu opened and takes
/// [`ROW_MS`], so the last one is done within [`rows_end_ms`] however long the menu is. The
/// surface itself fades through egui's popup fade ([`SURFACE_S`]). A hovered or focused row is
/// always fully shown, and so is every row of a menu the keyboard opened. Nothing happens under
/// reduced motion. Returns the opacity the ui had: put it back with `ui.set_opacity` after the
/// row is drawn. Only a menu opening starts it (not a scroll or a filter); the menu is told apart
/// from one that closed and opened again by its rows missing from the passes in between.
pub fn menu_row_in(ui: &mut Ui, row: Rect, resp: &Response) -> f32 {
    let before = ui.opacity();
    let ctx = ui.ctx().clone();
    if reduced(&ctx) || resp.hovered() || resp.has_focus() {
        return before;
    }
    let (now, by_key) = ctx.input(|i| (i.time, !i.keys_down.is_empty()));
    let pass = ctx.cumulative_pass_nr();
    let key = Id::unique(("anim-menu-opened", ui.layer_id()));
    let opened = match ctx.data(|d| d.get_temp::<Opened>(key)) {
        Some(o) if pass.saturating_sub(o.pass) <= SAME_MENU_PASSES => o,
        // A new menu; one the keyboard opened shows at once.
        _ => Opened { since: if by_key { now - 1.0 } else { now }, pass },
    };
    ctx.data_mut(|d| d.insert_temp(key, Opened { pass, ..opened }));
    let elapsed = ((now - opened.since) * 1000.0) as f32;
    if elapsed >= rows_end_ms() {
        return before;
    }
    let index = ((row.min.y - ui.min_rect().min.y) / row.height().max(1.0)).round().max(0.0) as usize;
    let shown = row_opacity(elapsed, index);
    if shown < 1.0 {
        ui.set_opacity(before * shown);
        ctx.request_repaint();
    }
    before
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, Vec2, pos2};

    /// One frame at time `t` seconds asking for `fade(on)`.
    fn frame(ctx: &Context, t: f64, on: bool) -> f32 {
        let mut out = 0.0;
        let input = RawInput { time: Some(t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))), ..Default::default() };
        ctx.run_ui(input, |ui| out = fade(ui.ctx(), Id::unique("x"), on, HOVER_MS)).textures_delta.clear();
        out
    }

    #[test]
    fn reduced_motion_is_instant() {
        let ctx = Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        frame(&ctx, 0.0, false);
        assert_eq!(frame(&ctx, 0.016, true), 1.0);
        assert_eq!(frame(&ctx, 0.032, false), 0.0);
    }

    #[test]
    fn a_fade_goes_on_from_where_it_is_when_it_reverses() {
        let ctx = Context::default();
        assert_eq!(frame(&ctx, 0.0, false), 0.0, "nothing starts when a control first shows");
        frame(&ctx, 0.016, true);
        let up = frame(&ctx, 0.033, true);
        assert!(up > 0.0 && up < 1.0, "on its way: {up}");
        let down = frame(&ctx, 0.05, false);
        assert!(down > 0.0 && down < up, "back down from {up}, not from an end: {down}");
    }

    /// The fill [`state_wash`] painted in one frame at time `t`, if it painted one.
    fn wash_fill(ctx: &Context, t: f64, on: bool) -> Option<Color32> {
        let input = RawInput { time: Some(t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let r = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(20.0));
            let resp = ui.interact(r, Id::unique("control"), egui::Sense::click());
            state_wash(ui, &resp, on, r, 0.0, Color32::WHITE, Color32::from_rgb(40, 40, 40));
        });
        out.textures_delta.clear();
        out.shapes.iter().find_map(|s| if let Shape::Rect(r) = &s.shape { Some(r.fill) } else { None })
    }

    #[test]
    fn a_selection_fades_in_and_ends_on_its_own_tone() {
        let ctx = Context::default();
        assert_eq!(wash_fill(&ctx, 0.0, false), None, "nothing is painted at rest");
        wash_fill(&ctx, 0.016, true);
        let mid = wash_fill(&ctx, 0.05, true).expect("on its way");
        assert!(mid.r() > 0 && mid.r() < 255, "between nothing and the tone: {mid:?}");
        assert_eq!(wash_fill(&ctx, 0.5, true), Some(Color32::WHITE), "the tone itself once the fade is over");
    }

    #[test]
    fn a_selection_is_at_once_under_reduced_motion() {
        let ctx = Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        wash_fill(&ctx, 0.0, false);
        assert_eq!(wash_fill(&ctx, 0.016, true), Some(Color32::WHITE));
    }

    #[test]
    fn the_curve_starts_fast_and_stays_inside() {
        assert!(ease_out(0.0).abs() < 1e-3 && (ease_out(1.0) - 1.0).abs() < 1e-3);
        assert!(ease_out(0.25) > 0.25, "quicker than linear at the start");
        let mut last = 0.0;
        for k in 0..=20 {
            let v = ease_out(k as f32 / 20.0);
            assert!(v >= last - 1e-6 && v <= 1.0 + 1e-6, "monotone, no overshoot: {v}");
            last = v;
        }
    }

    #[test]
    fn a_long_menu_stays_inside_the_budget() {
        assert!(rows_end_ms() <= BUDGET_MS, "{} ms", rows_end_ms());
        for i in 1..100 {
            assert!(row_delay_ms(i) >= row_delay_ms(i - 1), "rows start in order");
        }
        // Row 0 is still hidden when the menu opens and every row is shown at the end.
        assert!(row_opacity(0.0, 0) < 1e-3);
        assert!(row_opacity(rows_end_ms(), 1000) > 0.999);
        // A later row is never ahead of an earlier one.
        assert!(row_opacity(60.0, 4) <= row_opacity(60.0, 0));
    }

    #[test]
    fn the_glow_stays_on_the_control() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 28.0));
        // The pointer at the middle, in a rounded-off corner and (a stale position) outside.
        for pointer in [rect.center(), rect.min, rect.max, pos2(500.0, -40.0)] {
            let (centre, ring) = glow_outline(rect, 8.0, pointer, GLOW_RADIUS);
            assert!(rounded_distance(rect, 8.0, centre) <= 0.01, "centre inside for {pointer:?}");
            for (p, strength) in &ring {
                assert!(rounded_distance(rect, 8.0, *p) <= 0.05, "{p:?} is outside the control");
                assert!((0.0..=1.0).contains(strength));
                assert!(p.distance(centre) <= GLOW_RADIUS + 0.01, "within the radius");
            }
        }
        // Wider than the radius: the glow ends before the far edge, and fades to nothing there.
        let (centre, ring) = glow_outline(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 28.0)), 8.0, pos2(50.0, 14.0), GLOW_RADIUS);
        assert!(ring.iter().any(|(p, s)| *s < 0.01 && (p.distance(centre) - GLOW_RADIUS).abs() < 0.5));
    }
}
