//! Fast, quiet micro-animations of the interface (RSB-162), one place for the timings and the
//! helpers the shared controls use, so no screen needs animation code of its own.
//!
//! The durations, curves and rules (interruption, reduced motion, idle) are those of
//! [`crate::motion`], which these helpers go through; [`menu_row_in`] asks for frames only while a
//! row is still fading in, so an idle window stays idle.
//!
//! These are the controls' own transitions. The animation clips a person designs in a document
//! (Motion, RSB-120) are a different thing and are not touched here.

use std::f32::consts::{FRAC_PI_2, PI};

use egui::{Color32, Context, CornerRadius, Id, Mesh, Painter, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::icons::{self, Icon};
pub use crate::motion::reduced;
use crate::motion::{self, Easing, Timing};

/// Hover: background and outline.
pub const HOVER_MS: f32 = motion::HOVER_MS;
/// Press feedback.
pub const PRESS_MS: f32 = motion::PRESS_MS;
/// Release and leaving: hover going away.
pub const EXIT_MS: f32 = motion::HOVER_MS;
/// A dropdown's surface opening (also how long egui fades a popup or window in, see
/// [`SURFACE_S`]).
pub const SURFACE_MS: f32 = motion::MENU_IN_MS;
/// One dropdown row fading in (RSB-79).
pub const ROW_MS: f32 = 120.0;
/// How much later each following dropdown row starts, from the anchor edge.
pub const ROW_STAGGER_MS: f32 = 32.0;
/// The most the stagger adds, however long the menu is: the rows of a long menu share it.
pub const ROW_STAGGER_CAP_MS: f32 = 160.0;
/// Where the first row starts after the menu opened: once its surface is open.
pub const ROW_DELAY_MS: f32 = motion::MENU_REVEAL_MS;
/// How far a row moves as it fades in, in the direction the menu opens.
const ROW_TRAVEL: f32 = 3.0;
/// A chevron turning, a checkbox or radio confirming, a selection indicator moving.
pub const TOGGLE_MS: f32 = motion::CHIP_MS;
/// A section opening or closing.
pub const SECTION_MS: f32 = motion::CHIP_MS;
/// Upper bound of any choreography, delays included.
pub const BUDGET_MS: f32 = motion::MAX_MS;
/// How long the cursor glow fades in and out.
pub const GLOW_FADE_MS: f32 = 140.0;
/// The cursor glow's radius in points.
pub const GLOW_RADIUS: f32 = 80.0;
/// The glow's opacity at its centre, at most.
pub const GLOW_ALPHA: f32 = 0.16;

/// [`SURFACE_MS`] in seconds, egui's `Style::animation_time`: popups, menus and windows fade in over it.
pub const SURFACE_S: f32 = SURFACE_MS / 1000.0;

/// The sequences' own curve (notice cards, content growing in): quicker at the start than
/// [`Easing::ENTER`], which the surfaces come on.
pub fn ease_out(x: f32) -> f32 {
    Easing(0.2, 0.8, 0.2, 1.0).at(x)
}

/// 0 to 1 and back: how much `on` is on, over `ms` ([`motion::presence`]).
pub fn fade(ctx: &Context, id: Id, on: bool, ms: f32) -> f32 {
    motion::presence(ctx, id, on, Timing::new(ms, ms))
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
    motion::value(ctx, id, target, Timing::moving(ms))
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
    // The symbol turns; the drawn chevron below stands in should it not rasterize.
    if icons::paint_turned(ui.painter(), rect, Icon::Chevron, color, angle) {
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

/// When row `i` of `n` (counted from the anchor edge) starts, in ms after the menu opened.
pub fn row_delay_ms(i: usize, n: usize) -> f32 {
    let steps = n.saturating_sub(1);
    let spacing = if steps == 0 { 0.0 } else { ROW_STAGGER_MS.min(ROW_STAGGER_CAP_MS / steps as f32) };
    ROW_DELAY_MS + i.min(steps) as f32 * spacing
}

/// How visible row `i` of `n` is `elapsed_ms` after its menu opened, 0 to 1.
pub fn row_opacity(elapsed_ms: f32, i: usize, n: usize) -> f32 {
    ease_out((elapsed_ms - row_delay_ms(i, n)) / ROW_MS)
}

/// The latest any row of any menu is fully shown, in ms after the menu opened.
pub fn rows_end_ms() -> f32 {
    ROW_DELAY_MS + ROW_STAGGER_CAP_MS + ROW_MS
}

/// Where row `row` of a menu in `menu` stands, counted from the anchor edge, and how many rows
/// the menu shows.
fn row_place(menu: Rect, upward: bool, row: Rect) -> (usize, usize) {
    let h = row.height().max(1.0);
    let from = if upward { menu.max.y - row.max.y } else { row.min.y - menu.min.y };
    let n = (menu.height() / h).floor().max(1.0) as usize;
    ((from / h).floor().max(0.0) as usize, n)
}

/// A menu row on its way in: the opacity to put back with `ui.set_opacity` once the row is
/// painted, and how far from its place to paint it meanwhile.
#[derive(Clone, Copy, Debug)]
pub struct RowIn {
    pub opacity: f32,
    pub offset: Vec2,
}

/// Fades the menu row at `row` (just allocated, with its response `resp`) in as the rows of an
/// opening menu do (RSB-79): from the anchor edge toward the other, once the surface is open,
/// each [`ROW_MS`] long and moving [`ROW_TRAVEL`] points in the direction the menu opens, the
/// last one done within [`rows_end_ms`] however long the menu is. A hovered or focused row is
/// shown at once, and so is every row of a menu opened from the keyboard or with reduced motion.
pub fn menu_row_in(ui: &mut Ui, row: Rect, resp: &Response) -> RowIn {
    let mut out = RowIn { opacity: ui.opacity(), offset: Vec2::ZERO };
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let opening = crate::motion::opening(&ctx, ui.layer_id());
    let by_key = crate::motion::by_key(&ctx) || opening.is_some_and(|o| o.instant);
    let pass = ctx.cumulative_pass_nr();
    let key = Id::unique(("anim-menu-opened", ui.layer_id()));
    let opened = match ctx.data(|d| d.get_temp::<Opened>(key)) {
        Some(o) if pass.saturating_sub(o.pass) <= SAME_MENU_PASSES => o,
        // A new menu; one the keyboard opened shows at once.
        _ => Opened { since: if by_key { now - 1.0 } else { now }, pass },
    };
    ctx.data_mut(|d| d.insert_temp(key, Opened { pass, ..opened }));
    // Noted as open first: a menu of one hovered row must not count as new when the pointer leaves.
    if reduced(&ctx) || by_key || resp.hovered() || resp.has_focus() {
        return out;
    }
    let elapsed = ((now - opened.since) * 1000.0) as f32;
    if elapsed >= rows_end_ms() {
        return out;
    }
    // Before the menu has been drawn once its rows are all still to come.
    let upward = opening.is_some_and(|o| o.upward);
    let (i, n) = opening.map_or((0, 1), |o| row_place(o.rect, o.upward, row));
    let shown = row_opacity(elapsed, i, n);
    if shown < 1.0 {
        // Never quite 0: egui leaves what an invisible painter draws out of the frame, and a row
        // belongs to it from the start.
        ui.set_opacity(out.opacity * shown.max(f32::EPSILON));
        let toward = if upward { 1.0 } else { -1.0 };
        out.offset = egui::vec2(0.0, toward * ROW_TRAVEL * (1.0 - shown));
        ctx.request_repaint();
    }
    out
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
    fn a_menu_opens_within_half_a_second_however_long_it_is() {
        assert!(rows_end_ms() <= 500.0, "{} ms", rows_end_ms());
        assert_eq!(row_delay_ms(0, 6), ROW_DELAY_MS, "the first row follows the surface");
        assert_eq!(row_delay_ms(1, 6) - row_delay_ms(0, 6), ROW_STAGGER_MS);
        for n in [1, 2, 6, 7, 40] {
            for i in 1..n {
                assert!(row_delay_ms(i, n) >= row_delay_ms(i - 1, n), "rows start in order");
            }
            assert!(row_delay_ms(n - 1, n) + ROW_MS <= rows_end_ms() + 0.01, "{n} rows");
            assert!(row_opacity(0.0, 0, n) < 1e-3, "hidden while the surface opens");
            assert!(row_opacity(rows_end_ms(), n - 1, n) > 0.999);
        }
    }

    #[test]
    fn rows_are_counted_from_the_anchor_edge() {
        let menu = Rect::from_min_size(pos2(0.0, 100.0), egui::vec2(200.0, 6.0 * 28.0 + 16.0));
        let row = |i: usize| Rect::from_min_size(pos2(8.0, 108.0 + 28.0 * i as f32), egui::vec2(184.0, 28.0));
        assert_eq!(row_place(menu, false, row(0)), (0, 6), "downward: the top row first");
        assert_eq!(row_place(menu, false, row(5)), (5, 6));
        assert_eq!(row_place(menu, true, row(5)), (0, 6), "upward: the bottom row first");
        assert_eq!(row_place(menu, true, row(0)), (5, 6));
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
