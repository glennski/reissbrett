//! The Constraints control of the Position section: a small diagram of a layer inside its frame,
//! beside two labelled dropdowns (Horizontal, Vertical). Both set the same two values: a click on
//! one of the diagram's stems pins or releases that edge, a click on the cross in the layer
//! centres it, and the dropdowns offer every value (Scale among them).
//!
//! The state is told by shape, not by colour alone: a pinned edge is a thick line from the layer
//! to the frame, a free edge a thin faint one, a scaling axis a thick dashed one. Every zone is a
//! toggle button of its own (named, focusable, with its state), and the dropdowns are named by
//! their axis. Changing a constraint changes nothing but the constraint: the layer keeps its
//! place and size until its frame is resized.

use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use reissbrett_doc::{Constraints, HConstraint, VConstraint};
use serde_json::json;

use super::menu::{block, menu_item, menu_popup};
use super::{FIELD_H, FigApp, NodeId, Tokens, a11y, tr, widgets};
use crate::i18n::tr_noop;

/// Which part of an axis a click on the diagram meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// The left (top) edge.
    Near,
    /// The right (bottom) edge.
    Far,
    /// The centre.
    Middle,
}

/// What a click changed: one axis, to this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    H(HConstraint),
    V(VConstraint),
}

/// What an axis holds, whatever its names: the near and far edges pinned, centred, scaling.
#[derive(Clone, Copy, Default)]
struct Marks {
    near: bool,
    far: bool,
    middle: bool,
    scale: bool,
}

fn marks_h(c: HConstraint) -> Marks {
    use HConstraint::*;
    Marks { near: matches!(c, Left | LeftRight), far: matches!(c, Right | LeftRight), middle: c == Center, scale: c == Scale }
}

fn marks_v(c: VConstraint) -> Marks {
    use VConstraint::*;
    Marks { near: matches!(c, Top | TopBottom), far: matches!(c, Bottom | TopBottom), middle: c == Center, scale: c == Scale }
}

/// The horizontal constraint after a click on `hit`: an edge toggles beside the other one (Left,
/// then Right: Left & right; Left again: Right), so one edge always stays pinned. From Center or
/// Scale, an edge pins just that edge. `None` (mixed values) pins just the edge clicked.
pub(super) fn after_h(c: Option<HConstraint>, hit: Hit) -> HConstraint {
    use HConstraint::*;
    match (hit, c) {
        (Hit::Middle, _) => Center,
        (Hit::Near, Some(Right)) => LeftRight,
        (Hit::Near, Some(LeftRight)) => Right,
        (Hit::Near, _) => Left,
        (Hit::Far, Some(Left)) => LeftRight,
        (Hit::Far, Some(LeftRight)) => Left,
        (Hit::Far, _) => Right,
    }
}

/// [`after_h`] for the vertical axis.
pub(super) fn after_v(c: Option<VConstraint>, hit: Hit) -> VConstraint {
    use VConstraint::*;
    match (hit, c) {
        (Hit::Middle, _) => Center,
        (Hit::Near, Some(Bottom)) => TopBottom,
        (Hit::Near, Some(TopBottom)) => Bottom,
        (Hit::Near, _) => Top,
        (Hit::Far, Some(Top)) => TopBottom,
        (Hit::Far, Some(TopBottom)) => Top,
        (Hit::Far, _) => Bottom,
    }
}

/// The diagram's frame, and the layer inside it.
const FRAME: f32 = 64.0;
const LAYER: f32 = 24.0;
/// Thickness of a zone across its line.
const ZONE: f32 = 12.0;

/// One toggle zone: its place, whether it is on, the line it draws, and what it is called.
struct Zone {
    hit: Hit,
    horizontal: bool,
    rect: Rect,
    from: egui::Pos2,
    to: egui::Pos2,
    on: bool,
    scale: bool,
    name: &'static str,
}

/// The stems from the layer to the frame's edges and the cross through the layer.
fn zones(frame: Rect, c: Option<Constraints>) -> Vec<Zone> {
    let layer = Rect::from_center_size(frame.center(), vec2(LAYER, LAYER));
    let (h, v) = (c.map(|c| marks_h(c.horizontal)), c.map(|c| marks_v(c.vertical)));
    let (hm, vm) = (h.unwrap_or_default(), v.unwrap_or_default());
    let c = frame.center();
    let half = ZONE / 2.0;
    vec![
        // Vertical centre first: where the two crosses meet, the horizontal one is on top.
        Zone {
            hit: Hit::Middle,
            horizontal: false,
            rect: Rect::from_min_max(pos2(c.x - half, layer.min.y), pos2(c.x + half, layer.max.y)),
            from: pos2(c.x, layer.min.y + 2.0),
            to: pos2(c.x, layer.max.y - 2.0),
            on: vm.middle,
            scale: false,
            name: tr_noop("Center vertically"),
        },
        Zone {
            hit: Hit::Middle,
            horizontal: true,
            rect: Rect::from_min_max(pos2(layer.min.x, c.y - half), pos2(layer.max.x, c.y + half)),
            from: pos2(layer.min.x + 2.0, c.y),
            to: pos2(layer.max.x - 2.0, c.y),
            on: hm.middle,
            scale: false,
            name: tr_noop("Center horizontally"),
        },
        Zone {
            hit: Hit::Near,
            horizontal: true,
            rect: Rect::from_min_max(pos2(frame.min.x, c.y - half), pos2(layer.min.x, c.y + half)),
            from: pos2(frame.min.x + 1.0, c.y),
            to: pos2(layer.min.x, c.y),
            on: hm.near || hm.scale,
            scale: hm.scale,
            name: tr_noop("Pin to left"),
        },
        Zone {
            hit: Hit::Far,
            horizontal: true,
            rect: Rect::from_min_max(pos2(layer.max.x, c.y - half), pos2(frame.max.x, c.y + half)),
            from: pos2(layer.max.x, c.y),
            to: pos2(frame.max.x - 1.0, c.y),
            on: hm.far || hm.scale,
            scale: hm.scale,
            name: tr_noop("Pin to right"),
        },
        Zone {
            hit: Hit::Near,
            horizontal: false,
            rect: Rect::from_min_max(pos2(c.x - half, frame.min.y), pos2(c.x + half, layer.min.y)),
            from: pos2(c.x, frame.min.y + 1.0),
            to: pos2(c.x, layer.min.y),
            on: vm.near || vm.scale,
            scale: vm.scale,
            name: tr_noop("Pin to top"),
        },
        Zone {
            hit: Hit::Far,
            horizontal: false,
            rect: Rect::from_min_max(pos2(c.x - half, layer.max.y), pos2(c.x + half, frame.max.y)),
            from: pos2(c.x, layer.max.y),
            to: pos2(c.x, frame.max.y - 1.0),
            on: vm.far || vm.scale,
            scale: vm.scale,
            name: tr_noop("Pin to bottom"),
        },
    ]
}

/// Draw the diagram in `frame` and return the change a click or key press on a zone made.
fn diagram(ui: &mut Ui, frame: Rect, c: Option<Constraints>) -> Option<Change> {
    let t = Tokens::get(ui.ctx());
    let layer = Rect::from_center_size(frame.center(), vec2(LAYER, LAYER));
    ui.painter().rect_stroke(frame, 3.0, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    ui.painter().rect_filled(layer, 2.0, t.field);
    ui.painter().rect_stroke(layer, 2.0, Stroke::new(1.0, t.icon_secondary), egui::StrokeKind::Inside);
    let mut change = None;
    let base = ui.scope_id().with("constraints_diagram");
    for (i, z) in zones(frame, c).into_iter().enumerate() {
        let resp = ui.interact(z.rect, base.with(i), Sense::click());
        let name = tr(z.name);
        // The state is only known for values all selected layers share.
        let resp = resp.on_hover_text(name);
        a11y::toggle(&resp, name, c.is_some() && z.on);
        let color: Color32 = if z.on {
            t.accent
        } else if resp.hovered() || resp.has_focus() {
            t.icon
        } else {
            t.border_strong
        };
        let width = if z.on { 2.0 } else { 1.0 };
        let stroke = Stroke::new(width, color);
        if z.scale && z.on {
            ui.painter().extend(Shape::dashed_line(&[z.from, z.to], stroke, 3.0, 2.0));
        } else {
            ui.painter().line_segment([z.from, z.to], stroke);
        }
        if z.hit == Hit::Middle && z.on {
            // The centre mark: a dot at each end, so it reads as a line through the layer.
            ui.painter().circle_filled(z.from, 2.0, color);
            ui.painter().circle_filled(z.to, 2.0, color);
        }
        crate::a11y::ring_around(ui, z.rect, &resp);
        if resp.clicked() {
            change = Some(if z.horizontal {
                Change::H(after_h(c.map(|c| c.horizontal), z.hit))
            } else {
                Change::V(after_v(c.map(|c| c.vertical), z.hit))
            });
        }
    }
    change
}

fn label_of_h(c: HConstraint) -> &'static str {
    match c {
        HConstraint::Left => tr_noop("Left"),
        HConstraint::Right => tr_noop("Right"),
        HConstraint::LeftRight => tr_noop("Left & right"),
        HConstraint::Center => tr_noop("Center"),
        HConstraint::Scale => tr_noop("Scale"),
    }
}

fn label_of_v(c: VConstraint) -> &'static str {
    match c {
        VConstraint::Top => tr_noop("Top"),
        VConstraint::Bottom => tr_noop("Bottom"),
        VConstraint::TopBottom => tr_noop("Top & bottom"),
        VConstraint::Center => tr_noop("Center"),
        VConstraint::Scale => tr_noop("Scale"),
    }
}

/// The constraints of children of frames without auto layout: the diagram and the two axis
/// dropdowns. `c` is `None` for layers that disagree.
pub(super) fn constraints_row(app: &mut FigApp, ui: &mut Ui, sel: &[NodeId], c: Option<Constraints>) {
    let ids = sel.to_vec();
    widgets::sublabels(ui, tr("Constraints"), None);
    let mut change = None;
    // Two labelled dropdowns stacked: a sublabel, 2 px, the field, and 2 px between the pairs.
    let h = 2.0 * (widgets::SUBLABEL_FONT + 2.0 + 2.0 + FIELD_H) + 2.0 + 8.0;
    block(ui, h, 4.0, |ui| {
        let (frame, _) = ui.allocate_exact_size(vec2(FRAME, FRAME), Sense::hover());
        change = diagram(ui, frame, c);
        let w = (ui.available_width() - widgets::GUTTER).max(60.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_width(w);
            ui.label(
                egui::RichText::new(tr("Horizontal")).font(crate::theme::regular(widgets::SUBLABEL_FONT)).color(Tokens::get(ui.ctx()).text_secondary),
            );
            let shown = c.map_or("Mixed", |c| label_of_h(c.horizontal));
            let resp = widgets::dropdown(ui, tr(shown), w, None);
            a11y::combo(&resp, tr("Horizontal constraint"), tr(shown), a11y::menu_open(&resp));
            menu_popup(&resp).show(|ui| {
                for v in [HConstraint::Left, HConstraint::Right, HConstraint::LeftRight, HConstraint::Center, HConstraint::Scale] {
                    if menu_item(ui, tr(label_of_h(v)), "") {
                        change = Some(Change::H(v));
                        ui.close();
                    }
                }
            });
            ui.label(
                egui::RichText::new(tr("Vertical")).font(crate::theme::regular(widgets::SUBLABEL_FONT)).color(Tokens::get(ui.ctx()).text_secondary),
            );
            let shown = c.map_or("Mixed", |c| label_of_v(c.vertical));
            let resp = widgets::dropdown(ui, tr(shown), w, None);
            a11y::combo(&resp, tr("Vertical constraint"), tr(shown), a11y::menu_open(&resp));
            menu_popup(&resp).show(|ui| {
                for v in [VConstraint::Top, VConstraint::Bottom, VConstraint::TopBottom, VConstraint::Center, VConstraint::Scale] {
                    if menu_item(ui, tr(label_of_v(v)), "") {
                        change = Some(Change::V(v));
                        ui.close();
                    }
                }
            });
        });
    });
    match change {
        Some(Change::H(v)) => app.set_props(&ids, json!({"constraints": {"horizontal": v}})),
        Some(Change::V(v)) => app.set_props(&ids, json!({"constraints": {"vertical": v}})),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_axis_always_keeps_one_edge_pinned() {
        // Pin the other edge, then release the first: the constraint never ends up pinning nothing.
        let mut c = HConstraint::Left;
        for hit in [Hit::Far, Hit::Near, Hit::Far, Hit::Far, Hit::Near] {
            c = after_h(Some(c), hit);
            let m = marks_h(c);
            assert!(m.near || m.far, "{c:?} after {hit:?} pins no edge");
        }
        let mut c = VConstraint::Top;
        for hit in [Hit::Far, Hit::Near, Hit::Near, Hit::Far] {
            c = after_v(Some(c), hit);
            let m = marks_v(c);
            assert!(m.near || m.far, "{c:?} after {hit:?} pins no edge");
        }
    }

    #[test]
    fn pinning_both_edges_then_releasing_one_leaves_the_other() {
        assert_eq!(after_h(Some(HConstraint::Left), Hit::Far), HConstraint::LeftRight);
        assert_eq!(after_h(Some(HConstraint::LeftRight), Hit::Near), HConstraint::Right);
        assert_eq!(after_v(Some(VConstraint::Bottom), Hit::Near), VConstraint::TopBottom);
        assert_eq!(after_v(Some(VConstraint::TopBottom), Hit::Far), VConstraint::Top);
    }

    #[test]
    fn centre_and_scale_give_way_to_a_single_edge() {
        for from in [HConstraint::Center, HConstraint::Scale] {
            assert_eq!(after_h(Some(from), Hit::Near), HConstraint::Left);
            assert_eq!(after_h(Some(from), Hit::Far), HConstraint::Right);
        }
        assert_eq!(after_h(None, Hit::Far), HConstraint::Right);
        assert_eq!(after_v(Some(VConstraint::Scale), Hit::Middle), VConstraint::Center);
    }
}
