//! The one round colour swatch (RSB-64): paint rows, the colour picker, gradient stops and the
//! variable and style lists all draw through here, so transparency, "no fill", mixed values, the
//! binding mark, the contrast edge and the focus ring look the same everywhere. Also the rounded
//! meshes the picker's square and sliders share with it.

use egui::epaint::Mesh;
use egui::{Color32, Context, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use reissbrett_color::{Color, Paint, PaintKind};

use crate::a11y;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

/// A swatch's visible diameter.
pub const SWATCH: f32 = 24.0;
/// The least a clickable swatch answers to.
pub const SWATCH_HIT: f32 = 28.0;
/// The corners of the picker's saturation square.
pub(crate) const SQUARE_RADIUS: f32 = 12.0;

/// The largest circle centred in `rect`.
fn disc(rect: Rect) -> Rect {
    Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())))
}

/// The corners that make `rect` a circle (or a pill).
fn round(rect: Rect) -> CornerRadius {
    CornerRadius::same((rect.width().min(rect.height()) / 2.0).ceil().min(255.0) as u8)
}

fn fill_disc(painter: &egui::Painter, rect: Rect, color: Color32) {
    painter.rect_filled(rect, round(rect), color);
}

/// The hairline that keeps a swatch apart from whatever surface it lies on, light or dark.
fn edge(painter: &egui::Painter, rect: Rect) {
    let t = Tokens::get(painter.ctx());
    painter.rect_stroke(rect, round(rect), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
}

/// The top and bottom of the rounded `rect` at `x`.
fn span(rect: Rect, radius: f32, x: f32) -> (f32, f32) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let d = (rect.min.x + r - x).max(x - (rect.max.x - r)).clamp(0.0, r);
    let inset = r - (r * r - d * d).max(0.0).sqrt();
    (rect.min.y + inset, rect.max.y - inset)
}

/// Where a mesh over the rounded `rect` needs a column: fine at the two ends, `steps` across.
fn columns(rect: Rect, radius: f32, steps: usize) -> Vec<f32> {
    const CAP: usize = 8;
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut xs: Vec<f32> = (0..=CAP)
        .flat_map(|i| {
            let dx = r - r * (std::f32::consts::FRAC_PI_2 * i as f32 / CAP as f32).cos();
            [rect.min.x + dx, rect.max.x - dx]
        })
        .chain((0..=steps).map(|i| rect.min.x + rect.width() * i as f32 / steps.max(1) as f32))
        .collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    xs
}

/// A rounded `rect` coloured along its width: `color` gets 0 at the left end and 1 at the right.
pub(crate) fn pill_mesh(rect: Rect, radius: f32, steps: usize, color: impl Fn(f32) -> Color32) -> Mesh {
    let mut m = Mesh::default();
    for x in columns(rect, radius, steps) {
        let (top, bottom) = span(rect, radius, x);
        let c = color(((x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0));
        let k = m.vertices.len() as u32;
        m.colored_vertex(pos2(x, top), c);
        m.colored_vertex(pos2(x, bottom), c);
        if k > 0 {
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    m
}

/// A rounded `rect` whose colour changes linearly across it (the saturation square's two layers).
pub(crate) fn rounded_fan(rect: Rect, radius: f32, color: impl Fn(Pos2) -> Color32) -> Mesh {
    let points = super::outline(rect, radius, 24.0);
    let mut m = Mesh::default();
    m.colored_vertex(rect.center(), color(rect.center()));
    for p in &points {
        m.colored_vertex(*p, color(*p));
    }
    let n = points.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    m
}

/// Paint a checkerboard (transparency) in `rect`.
pub fn checker(painter: &egui::Painter, rect: Rect, cell: f32) {
    checker_rounded(painter, rect, cell, 0.0);
}

/// [`checker`] inside rounded corners of `radius`.
pub(crate) fn checker_rounded(painter: &egui::Painter, rect: Rect, cell: f32, radius: f32) {
    painter.rect_filled(rect, CornerRadius::same(radius.min(rect.height() / 2.0).ceil() as u8), Color32::WHITE);
    let cell = cell.max(1.0);
    let nx = (rect.width() / cell).ceil() as usize;
    let ny = (rect.height() / cell).ceil() as usize;
    let xs = columns(rect, radius, nx);
    let gray = Color32::from_gray(0xE6);
    let mut m = Mesh::default();
    for y in 0..ny {
        for x in (0..nx).filter(|x| (x + y) % 2 == 1) {
            let (x0, x1) = (rect.min.x + x as f32 * cell, (rect.min.x + (x + 1) as f32 * cell).min(rect.max.x));
            let (y0, y1) = (rect.min.y + y as f32 * cell, (rect.min.y + (y + 1) as f32 * cell).min(rect.max.y));
            let mut at: Vec<f32> = std::iter::once(x0).chain(xs.iter().copied().filter(|v| *v > x0 && *v < x1)).collect();
            at.push(x1);
            for pair in at.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                let ((ta, ba), (tb, bb)) = (span(rect, radius, a), span(rect, radius, b));
                let k = m.vertices.len() as u32;
                for p in [pos2(a, y0.clamp(ta, ba)), pos2(b, y0.clamp(tb, bb)), pos2(b, y1.clamp(tb, bb)), pos2(a, y1.clamp(ta, ba))] {
                    m.colored_vertex(p, gray);
                }
                m.add_triangle(k, k + 1, k + 2);
                m.add_triangle(k, k + 2, k + 3);
            }
        }
    }
    painter.add(m);
}

/// A paint as a round swatch centred in `rect`: a transparent colour is half opaque, half over
/// checkers.
pub fn paint_swatch(painter: &egui::Painter, rect: Rect, paint: &Paint) {
    let rect = disc(rect);
    let radius = rect.width() / 2.0;
    let ctx: &Context = painter.ctx();
    match &paint.kind {
        PaintKind::Solid { color } => {
            let opaque = crate::theme::doc_c32(ctx, color.with_alpha(1.0));
            if paint.opacity >= 0.999 && color.a >= 0.999 {
                fill_disc(painter, rect, opaque);
            } else {
                checker_rounded(painter, rect, rect.width() / 4.0, radius);
                fill_disc(painter, rect, crate::theme::doc_c32(ctx, color.with_alpha(color.a * paint.opacity)));
                // The left half stays opaque, so the colour itself can still be told.
                let left = Rect::from_min_max(rect.min, pos2(rect.center().x, rect.max.y));
                fill_disc(&painter.with_clip_rect(left), rect, opaque);
            }
        }
        PaintKind::Gradient(g) => {
            checker_rounded(painter, rect, rect.width() / 4.0, radius);
            painter.add(pill_mesh(rect, radius, 16, |at| crate::theme::doc_c32(ctx, g.sample(at))));
        }
        PaintKind::Image(_) | PaintKind::Pattern(_) => {
            let icon = if matches!(paint.kind, PaintKind::Image(_)) { Icon::Image } else { Icon::ViewGrid };
            fill_disc(painter, rect, Color32::from_gray(0xB3));
            icons::paint(painter, rect.shrink(rect.width() * 0.2), icon, Color32::WHITE);
        }
    }
    edge(painter, rect);
}

/// "No fill": an empty disc struck through.
pub(crate) fn paint_none(painter: &egui::Painter, rect: Rect) {
    let t = Tokens::get(painter.ctx());
    let rect = disc(rect);
    fill_disc(painter, rect, t.field);
    let d = Vec2::splat(rect.width() / 2.0 * std::f32::consts::FRAC_1_SQRT_2);
    painter.line_segment([rect.center() + vec2(-d.x, d.y), rect.center() + vec2(d.x, -d.y)], Stroke::new(1.5, t.text_secondary));
    edge(painter, rect);
}

/// Several different paints: a grey disc with a dash. The row says "Mixed" beside it.
pub(crate) fn paint_mixed(painter: &egui::Painter, rect: Rect) {
    let t = Tokens::get(painter.ctx());
    let rect = disc(rect);
    fill_disc(painter, rect, t.pressed);
    let half = vec2(rect.width() / 5.0, 0.0);
    painter.line_segment([rect.center() - half, rect.center() + half], Stroke::new(2.0, t.text));
    edge(painter, rect);
}

/// The small mark on a swatch whose colour comes from a variable or a style.
pub(crate) fn bound_mark(painter: &egui::Painter, swatch: Rect) {
    let t = Tokens::get(painter.ctx());
    let at = disc(swatch).right_bottom() - vec2(3.0, 3.0);
    painter.circle_filled(at, 4.5, t.panel);
    painter.circle_filled(at, 3.0, t.text);
}

/// The ring around a swatch the keyboard is on. It stands off the disc, so it reads on any colour.
pub(crate) fn focus(ui: &Ui, resp: &Response, swatch: Rect) {
    if crate::anim::keyboard_focus(ui, resp) {
        let around = disc(swatch).expand(2.0);
        crate::anim::focus_ring(ui.painter(), around, (around.width() / 2.0).ceil() as u8, Tokens::get(ui.ctx()).focus);
    }
}

/// The ring around the swatch of the colour now in use, a gap off its disc.
pub(crate) fn selected(painter: &egui::Painter, swatch: Rect) {
    let t = Tokens::get(painter.ctx());
    painter.circle_stroke(swatch.center(), disc(swatch).width() / 2.0 + 2.5, Stroke::new(1.5, t.text));
}

/// Lay out a swatch `size` across that answers to at least [`SWATCH_HIT`].
fn allocate(ui: &mut Ui, size: f32) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = ui.interact(rect.expand(((SWATCH_HIT - size) / 2.0).max(0.0)), resp.id, Sense::click());
    (rect, resp)
}

/// A paint swatch (with checkerboard under transparent colours).
pub fn swatch(ui: &mut Ui, paint: &Paint, size: f32) -> Response {
    swatch_named(ui, paint, size, tr("Color"))
}

/// [`swatch`] with the screen reader's name for the field it belongs to, so a panel's swatches
/// are told apart from every other colour control (and from each other).
pub fn swatch_named(ui: &mut Ui, paint: &Paint, size: f32, label: &str) -> Response {
    let (rect, resp) = allocate(ui, size);
    // The value is only spelled out while a screen reader reads the tree.
    let value = if a11y::active(&resp.ctx) { paint_name(paint) } else { String::new() };
    a11y::color(&resp, label, &value);
    paint_swatch(ui.painter(), rect, paint);
    focus(ui, &resp, rect);
    resp
}

/// A paint as a screen reader says it: "#FF0000", "#FF0000 50%", "Gradient", "Image", "Pattern".
pub fn paint_name(paint: &Paint) -> String {
    match &paint.kind {
        PaintKind::Solid { color } => {
            let hex = color.to_hex();
            let alpha = color.a * paint.opacity;
            if alpha < 0.999 { format!("{hex} {}%", (alpha * 100.0).round()) } else { hex }
        }
        PaintKind::Gradient(_) => tr("Gradient").into(),
        PaintKind::Image(_) => tr("Image").into(),
        PaintKind::Pattern(_) => tr("Pattern").into(),
    }
}

/// Whether two colours show the same, so a swatch can be marked as the one in use.
pub(crate) fn same_color(a: Color, b: Color) -> bool {
    a.to_rgba8() == b.to_rgba8()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mesh over a rounded shape keeps inside it: nothing shows past a swatch's rim.
    #[test]
    fn rounded_meshes_stay_inside_their_shape() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), Vec2::splat(SWATCH));
        for m in [pill_mesh(rect, 12.0, 16, |_| Color32::RED), rounded_fan(rect, 12.0, |_| Color32::RED)] {
            assert!(!m.indices.is_empty());
            for v in &m.vertices {
                assert!(v.pos.distance(rect.center()) <= 12.0 + 0.05 || v.pos == rect.center(), "{:?} is outside", v.pos);
            }
        }
    }

    #[test]
    fn a_swatch_is_a_circle_in_the_middle_of_its_place() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 24.0));
        assert_eq!(disc(r), Rect::from_min_size(pos2(8.0, 0.0), Vec2::splat(24.0)));
        assert_eq!(round(disc(r)), CornerRadius::same(12));
    }
}
