//! The "Add variant" button under a selected variant: one click adds another variant to its set
//! (`component.addVariant`), the way the Design panel's own button does. It floats on the canvas,
//! centred below the variant, only while that one variant is the whole selection, nothing is being
//! dragged or typed and the file can be edited.

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use reissbrett_doc::NodeKind;
use reissbrett_engine::cmd::component::can_add_variant;
use reissbrett_engine::components::variant_set;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::{RADIUS_CONTROL, Tokens, regular};
use crate::widgets::{CONTROL_FONT, FIELD_H, INSET_TIGHT};

/// The gap between the variant and the button.
const GAP: f32 = 8.0;
/// The plus glyph and the space after it.
const GLYPH: f32 = 14.0;

/// Where the button sits: centred under `variant` (screen space), kept inside `canvas` sideways.
/// `None` when the variant is out of view or its button would fall below the canvas.
fn place(variant: Rect, size: egui::Vec2, canvas: Rect) -> Option<Rect> {
    if !variant.intersects(canvas) {
        return None;
    }
    let x = (variant.center().x - size.x / 2.0).clamp(canvas.min.x, (canvas.max.x - size.x).max(canvas.min.x));
    let y = variant.max.y + GAP;
    (y + size.y <= canvas.max.y).then(|| Rect::from_min_size(pos2(x, y), size))
}

/// Draw the button under the selected variant, and add the variant when it is clicked.
pub fn show(app: &mut FigApp, ctx: &egui::Context) {
    // Dev Mode inspects: it changes nothing.
    if app.session.tool.busy() || app.session.active_read_only().is_some() || app.ui.right_tab == crate::RightTab::Inspect {
        return;
    }
    let Ok(ds) = app.session.ds() else { return };
    let ([id], None) = (ds.selection.as_slice(), &ds.text_edit) else { return };
    let id = *id;
    let is_variant = ds.doc.node(id).is_some_and(|n| matches!(n.kind, NodeKind::Component { .. })) && variant_set(&ds.doc, id).is_some();
    if !is_variant || !can_add_variant(&ds.doc, id) {
        return;
    }
    let Some(b) = ds.doc.world_bounds(id) else { return };
    let variant = Rect::from_two_pos(app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1));
    let label = tr("Add variant");
    let galley = ctx.fonts_mut(|f| f.layout_no_wrap(label.to_string(), regular(CONTROL_FONT), Color32::WHITE));
    let size = vec2(galley.size().x + GLYPH + 3.0 * INSET_TIGHT, FIELD_H);
    let Some(rect) = place(variant, size, app.canvas.rect) else { return };
    let area = egui::Id::unique(("variant_plus", id.0));
    // A window or panel over the spot keeps it: the button would come up above it and take its clicks.
    if ctx.layer_id_at(rect.center()).is_some_and(|l| l != egui::LayerId::background() && l.id != area) {
        return;
    }
    let t = Tokens::get(ctx);
    let mut clicked = false;
    egui::Area::new(area).fixed_pos(rect.min).order(egui::Order::Middle).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        a11y::button(&resp, label);
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let p = ui.painter();
        p.rect_filled(r, radius, crate::anim::mix(t.panel, t.hover, crate::anim::hover(ui, &resp, true)));
        p.rect_stroke(r, radius, Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
        let glyph = Rect::from_center_size(pos2(r.min.x + INSET_TIGHT + GLYPH / 2.0, r.center().y), vec2(GLYPH, GLYPH));
        icons::paint(p, glyph, Icon::Plus, t.icon);
        p.text(pos2(glyph.max.x + INSET_TIGHT, r.center().y), egui::Align2::LEFT_CENTER, label, regular(CONTROL_FONT), t.text);
        clicked = resp.on_hover_text(tr("Add another variant to this component set")).clicked();
    });
    if clicked {
        app.run("component.addVariant", json!({"id": id}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_sits_below_the_variant_and_inside_the_canvas() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let size = vec2(100.0, FIELD_H);
        let variant = Rect::from_min_size(pos2(700.0, 100.0), vec2(90.0, 60.0));
        let at = place(variant, size, canvas).expect("in view");
        assert!(at.min.y > variant.max.y, "below the variant");
        assert!(canvas.contains_rect(at), "kept inside the canvas sideways");
    }

    #[test]
    fn no_button_when_the_variant_is_out_of_view_or_at_the_bottom_edge() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let size = vec2(100.0, FIELD_H);
        assert!(place(Rect::from_min_size(pos2(900.0, 100.0), vec2(50.0, 50.0)), size, canvas).is_none());
        assert!(place(Rect::from_min_size(pos2(100.0, 560.0), vec2(50.0, 38.0)), size, canvas).is_none());
    }
}
