//! The frosted glass of the side panels: a strongly blurred copy of the coarse image around the
//! view ([`super::render_worker::Surround`]), which the panels lay their translucent surface over.
//! egui can't blur what a surface covers, but what lies under a side panel is the canvas, and the
//! canvas is an image of our own. The blur is so strong that detail is lost anyway, so it works on
//! a handful of pixels and the texture's own filtering smooths the rest.

use egui::{Color32, ColorImage, Pos2, Rect, pos2};

/// The longest side of the blurred image, in pixels: about 30 pt a pixel on a window 3000 pt wide
/// around the view. Together with [`PASSES`] this is the design's blur of about 40.
const SIDE: usize = 96;

/// How many pixels along each side of a cell are read when the image is reduced.
const SAMPLES: usize = 3;

/// How often the box blur of one pixel's radius runs on each axis; a few of them approach a
/// Gaussian blur.
const PASSES: usize = 2;

/// `image`, reduced to at most [`SIDE`] pixels on its longer side by averaging, then blurred.
pub(super) fn frost(image: &ColorImage) -> ColorImage {
    let [w, h] = image.size;
    if w == 0 || h == 0 {
        return image.clone();
    }
    let k = w.max(h).div_ceil(SIDE).max(1);
    let (bw, bh) = (w.div_ceil(k), h.div_ceil(k));
    // Averaged in premultiplied RGBA, so a transparent page doesn't darken the blur. A cell is
    // sampled on a grid of at most SAMPLES by SAMPLES of its pixels, not on all of them: the blur
    // that follows loses the detail anyway, and the image around the view is a million pixels.
    let mut px = vec![[0.0_f32; 4]; bw * bh];
    let step = k.div_ceil(SAMPLES).max(1);
    for (i, cell) in px.iter_mut().enumerate() {
        let (x0, y0) = ((i % bw) * k, (i / bw) * k);
        let mut n = 0.0_f32;
        for y in (y0..(y0 + k).min(h)).step_by(step) {
            for x in (x0..(x0 + k).min(w)).step_by(step) {
                for (sum, v) in cell.iter_mut().zip(image.pixels[y * w + x].to_array()) {
                    *sum += f32::from(v);
                }
                n += 1.0;
            }
        }
        cell.iter_mut().for_each(|v| *v /= n.max(1.0));
    }
    for _ in 0..PASSES {
        px = blur_axis(&px, bw, bh, true);
        px = blur_axis(&px, bw, bh, false);
    }
    let pixels =
        px.iter().map(|p| Color32::from_rgba_premultiplied(p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, p[3].round() as u8)).collect();
    ColorImage { size: [bw, bh], source_size: egui::vec2(bw as f32, bh as f32), pixels }
}

/// One pass of a three-pixel box blur along rows (`horizontal`) or columns, edge pixels repeated.
fn blur_axis(px: &[[f32; 4]], w: usize, h: usize, horizontal: bool) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0_f32; 4]; px.len()];
    for y in 0..h {
        for x in 0..w {
            let at = |d: isize| {
                let (sx, sy) = if horizontal {
                    ((x as isize + d).clamp(0, w as isize - 1) as usize, y)
                } else {
                    (x, (y as isize + d).clamp(0, h as isize - 1) as usize)
                };
                px[sy * w + sx]
            };
            let (a, b, c) = (at(-1), at(0), at(1));
            for ch in 0..4 {
                out[y * w + x][ch] = (a[ch] + b[ch] + c[ch]) / 3.0;
            }
        }
    }
    out
}

/// The part of the blurred image, `texture` laid over `at` (its screen rect), that lies under
/// `surface`: the texture coordinates to paint it with.
pub(super) fn uv_under(at: Rect, surface: Rect) -> Rect {
    let to = |p: Pos2| pos2(((p.x - at.min.x) / at.width()).clamp(0.0, 1.0), ((p.y - at.min.y) / at.height()).clamp(0.0, 1.0));
    Rect::from_min_max(to(surface.min), to(surface.max))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(w: usize, h: usize) -> ColorImage {
        let pixels = (0..w * h).map(|i| if i % w < w / 2 { Color32::BLACK } else { Color32::WHITE }).collect();
        ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels }
    }

    #[test]
    fn a_hard_edge_is_softened_and_the_sides_keep_their_order() {
        let out = frost(&halves(400, 200));
        let [w, h] = out.size;
        assert!(w < 400 && h < 200, "the blurred image is a reduction");
        let row = &out.pixels[(h / 2) * w..(h / 2 + 1) * w];
        let mid = row[w / 2].r();
        assert!(mid > row[0].r() && mid < row[w - 1].r(), "the edge falls between the two sides, not on one of them");
        assert!(row.windows(2).all(|p| p[0].r() <= p[1].r()), "dark to light, with no dip or overshoot");
    }

    /// What the blur costs for a full HiDPI image, the number `docs/ui-architecture.md` weighs a
    /// GPU blur against. Run it in release with `--ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn perf_frost_cost() {
        let img = halves(3000, 2000);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(frost(std::hint::black_box(&img)));
        }
        println!("frost of 3000x2000: {:.3} ms", start.elapsed().as_secs_f64() * 10.0);
    }

    #[test]
    fn a_flat_page_stays_flat() {
        let c = Color32::from_rgb(245, 245, 245);
        let img = ColorImage { size: [300, 200], source_size: egui::vec2(300.0, 200.0), pixels: vec![c; 300 * 200] };
        assert!(frost(&img).pixels.iter().all(|p| p.r().abs_diff(245) <= 1));
    }

    #[test]
    fn the_part_under_a_surface_lies_inside_the_image() {
        let at = Rect::from_min_max(pos2(-100.0, -50.0), pos2(900.0, 650.0));
        let uv = uv_under(at, Rect::from_min_max(pos2(8.0, 8.0), pos2(400.0, 600.0)));
        assert!(uv.min.x > 0.0 && uv.max.x < 1.0 && uv.min.y > 0.0 && uv.max.y < 1.0);
        assert!(uv.width() < 1.0 && uv.height() < 1.0);
    }
}
