//! The pointer's light on the canvas dot grid (RSB-53): while the pointer moves over the canvas,
//! the dots within [`RADIUS`] of it stand out more, the nearest the most; [`HOLD`] after it rests
//! they fade back within [`FADE`].
//!
//! The grid itself is part of the canvas render, under the layers, and is not drawn again for this:
//! each dot near the pointer gets one small disc over it, and only where the rendered pixel is
//! still the bare dot, so a layer (or anything else in the render) is never painted over. Nothing
//! is added while the pointer is over a panel or a card, while a button is held or the view moves,
//! with reduced motion, or with the preference off; a resting pointer asks for no frames.

use egui::{Color32, Painter, Pos2, Rect, Response, vec2};
use reissbrett_doc::geom::Point;

use crate::FigApp;
use crate::theme::Tokens;

/// How far from the pointer dots light up (screen points).
const RADIUS: f32 = 108.0;
/// How long the light stays after the pointer's last move, and how long it then takes to go.
const HOLD: f64 = 0.15;
const FADE: f64 = 0.14;
/// The strength added to the dot right under the pointer.
const PEAK: f32 = 0.75;

/// What the light remembers between frames.
#[derive(Default)]
pub struct Glow {
    /// Where the pointer was on the canvas.
    at: Option<Pos2>,
    /// When it last moved (seconds, the egui clock); `None` while there is nothing to show.
    moved: Option<f64>,
    /// The view then: a zoom or a pan is not the pointer moving.
    view: (f64, f64, f64),
}

/// How strong the light is, `since` seconds after the last move.
fn strength(since: f64) -> f32 {
    (1.0 - ((since - HOLD) / FADE).clamp(0.0, 1.0)) as f32
}

/// Follow the pointer at `now`: where the light is, how strong, and how long ago it moved.
fn follow(glow: &mut Glow, now: f64, pointer: Option<Pos2>, view: (f64, f64, f64), interacting: bool) -> Option<(Pos2, f32, f64)> {
    let Some(p) = pointer else {
        (glow.at, glow.moved) = (None, None);
        return None;
    };
    if interacting || glow.view != view {
        glow.moved = None;
    } else if glow.at != Some(p) {
        glow.moved = Some(now);
    }
    (glow.at, glow.view) = (Some(p), view);
    let since = now - glow.moved?;
    let strength = strength(since);
    if strength <= 0.0 {
        glow.moved = None;
        return None;
    }
    Some((p, strength, since))
}

/// Draw the light over the dots of the canvas render (right after its image, under every overlay).
/// `dots` is what that render was asked to draw, `page` the page colour.
pub(super) fn draw(app: &mut FigApp, painter: &Painter, resp: &Response, dots: Option<reissbrett_render::Dots>, page: Color32) {
    let ctx = painter.ctx().clone();
    let ctx = &ctx;
    let wanted = dots.filter(|d| !d.lines && app.session.prefs.dot_highlight && !crate::motion::reduced(ctx));
    let shown = app.session.ds().ok().map(|d| ((d.uid, d.page), (d.view.zoom, d.view.cx, d.view.cy)));
    let (Some(dots), Some((of, view))) = (wanted, shown) else {
        app.canvas.glow = Glow::default();
        return;
    };
    let pointer = resp.hovered().then(|| ctx.input(|i| i.pointer.hover_pos())).flatten();
    let interacting = ctx.input(|i| i.pointer.any_down() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.zoom_delta() != 1.0);
    let now = ctx.input(|i| i.time);
    let Some((at, strength, since)) = follow(&mut app.canvas.glow, now, pointer, view, interacting) else { return };
    // The frames the hold and the fade need, and none once it is out.
    if since < HOLD {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(HOLD - since));
    } else {
        ctx.request_repaint();
    }
    lit_dots(app, painter, (at, strength), &dots, of, page);
}

/// The discs over the bare dots around `at`.
fn lit_dots(
    app: &FigApp,
    painter: &Painter,
    (at, strength): (Pos2, f32),
    dots: &reissbrett_render::Dots,
    of: (u64, reissbrett_doc::NodeId),
    page: Color32,
) {
    let Some((_, image)) = app.canvas.shown_texture(Some(of)) else { return };
    let ctx = painter.ctx();
    let ppp = f64::from(ctx.pixels_per_point());
    let zoom = app.session.ds().map_or(1.0, |d| d.view.zoom);
    // A render of another zoom is still on its way: its dots are elsewhere.
    if (image.scale / (zoom * ppp) - 1.0).abs() > 0.01 {
        return;
    }
    let t = Tokens::get(ctx);
    let (_, ink) = crate::board_bar::mark_ink(page, &t);
    let reach = Rect::from_center_size(at, vec2(RADIUS, RADIUS) * 2.0);
    let (from, to) = (app.to_page(reach.min), app.to_page(reach.max));
    let range = |a: f64, b: f64| ((a / dots.step).floor() as i64, (b / dots.step).ceil() as i64);
    let ((i0, i1), (j0, j1)) = (range(from.x, to.x), range(from.y, to.y));
    // Dots closer than the grid ever sets them would be too many to light one by one.
    if (i1.saturating_sub(i0)).saturating_mul(j1.saturating_sub(j0)) > 2000 {
        return;
    }
    let major = i64::from(dots.major.max(2));
    let radius = ((dots.size * image.scale).round().max(1.0) / ppp / 2.0) as f32;
    for j in j0..=j1 {
        for i in i0..=i1 {
            let strong = i.rem_euclid(major) == 0 && j.rem_euclid(major) == 0;
            let color = if strong { dots.color } else { dots.faded };
            // A dot that hardly shows is not lit: a layer in the page's colour would look the same.
            if color.a < 0.05 {
                continue;
            }
            let (px, py) = reissbrett_render::dot_pixel(&image, dots, i, j);
            let p = Point::new(image.origin.0 + (px as f64 + 0.5) / image.scale, image.origin.1 + (py as f64 + 0.5) / image.scale);
            // The middle of the disc: the dot's own point to the pixel.
            let center = app.to_screen(p.x, p.y);
            let d = center.distance(at) / RADIUS;
            if d >= 1.0 || !bare(app.canvas.pixel_under(p, Some(of), page), color, page) {
                continue;
            }
            let near = 1.0 - d;
            let falloff = near * near * (3.0 - 2.0 * near);
            painter.circle_filled(center, radius, ink.gamma_multiply(PEAK * falloff * strength));
        }
    }
}

/// Whether the render's pixel `seen` is a dot of `color` on the bare page.
fn bare(seen: Option<Color32>, color: reissbrett_color::Color, page: Color32) -> bool {
    let [r, g, b, a] = color.to_rgba8().map(u32::from);
    let over = |c: u32, under: u8| c * a / 255 + u32::from(under) * (255 - a) / 255;
    seen.is_some_and(|s| {
        [(s.r(), r, page.r()), (s.g(), g, page.g()), (s.b(), b, page.b())].iter().all(|&(s, c, under)| u32::from(s).abs_diff(over(c, under)) <= 3)
    })
}

#[cfg(test)]
#[path = "dot_glow_tests.rs"]
mod tests;
