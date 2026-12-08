//! The small grow of a popover, menu or window as it opens (RSB-162): it comes in from 96 % of
//! its size to its own over [`GROW_MS`], on top of the fade egui already does, so a surface
//! appears to settle into place rather than switch on. It is a plug-in of the egui context: it
//! sees every layer once the frame is complete, remembers when each appeared and scales the
//! graphics of the young ones about their top centre.
//!
//! Only the picture is scaled, not where the pointer hits (`transform_layer_shapes_after_rounding`),
//! so a click during the 120 ms still lands where the surface will be, and the end is exactly the
//! unscaled rendering. Tooltips, panels and layers as large as the window (modal backdrops) do
//! not grow. With reduced motion nothing does.

use std::collections::HashMap;

use egui::{Context, LayerId, Order, Rect, Ui, vec2};
use egui::emath::TSTransform;

use crate::anim;

/// How long a surface takes to grow in (inside the 160 ms of the surface budget).
pub const GROW_MS: f32 = 120.0;
/// The size it starts at, as a fraction of its own.
pub const GROW_FROM: f32 = 0.96;

/// The scale of a surface `age_s` seconds after it appeared: [`GROW_FROM`] at once, 1 when
/// [`GROW_MS`] is over, never past either.
pub fn scale_at(age_s: f32) -> f32 {
    let x = (age_s * 1000.0 / GROW_MS).clamp(0.0, 1.0);
    GROW_FROM + (1.0 - GROW_FROM) * anim::ease_out(x)
}

/// Whether `rect` is as large as the window (a modal's backdrop): those are not scaled.
fn is_backdrop(rect: Rect, screen: Rect) -> bool {
    rect.width() >= screen.width() * 0.9 && rect.height() >= screen.height() * 0.9
}

/// The egui plug-in; see the module doc. Add it once with [`install`].
#[derive(Default)]
pub struct Grow {
    /// When each live layer was first seen, in egui time.
    born: HashMap<LayerId, f64>,
    /// Whether a pass has run: what is open at the first pass (a restored window) does not grow.
    started: bool,
}

/// Adds the plug-in to `ctx` (a second call does nothing).
pub fn install(ctx: &Context) {
    ctx.add_plugin(Grow::default());
}

impl egui::Plugin for Grow {
    fn debug_name(&self) -> &'static str {
        "reissbrett::grow"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let screen = ctx.viewport_rect();
        let live = ctx.memory(|m| m.areas().visible_layer_ids());
        self.born.retain(|layer, _| live.contains(layer));
        let reduced = anim::reduced(&ctx);
        for layer in live {
            if !matches!(layer.order, Order::Foreground | Order::Middle) {
                continue;
            }
            let born = *self.born.entry(layer).or_insert(if self.started { now } else { f64::NEG_INFINITY });
            let age = (now - born) as f32;
            if reduced || age >= GROW_MS / 1000.0 {
                continue;
            }
            let Some(rect) = ctx.memory(|m| m.area_rect(layer.id)) else { continue };
            if rect.width() < 1.0 || is_backdrop(rect, screen) {
                continue;
            }
            let s = scale_at(age);
            // Scale about the top centre: a menu or popover grows out of the edge it hangs from.
            let anchor = rect.center_top();
            let shift = vec2(anchor.x, anchor.y) * (1.0 - s);
            ctx.transform_layer_shapes_after_rounding(layer, TSTransform::new(shift, s));
            ctx.request_repaint();
        }
        self.started = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_starts_a_little_smaller_and_ends_at_its_own_size() {
        assert!(scale_at(0.0) < 1.0, "it starts smaller");
        assert!(scale_at(0.0) > 0.9, "but only a little");
        assert_eq!(scale_at(GROW_MS / 1000.0), 1.0);
        assert_eq!(scale_at(10.0), 1.0);
        assert!(scale_at(0.03) > scale_at(0.0) && scale_at(0.06) > scale_at(0.03), "it only grows");
    }

    #[test]
    fn the_grow_fits_the_surface_budget() {
        assert!(GROW_MS <= anim::BUDGET_MS);
    }

    #[test]
    fn a_layer_as_large_as_the_window_is_a_backdrop() {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1000.0, 800.0));
        assert!(is_backdrop(screen, screen));
        assert!(!is_backdrop(Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(300.0, 200.0)), screen));
    }
}
