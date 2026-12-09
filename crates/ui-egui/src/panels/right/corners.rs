//! The corner radii of a rectangle or frame as a diagram: the four number fields sit at the four
//! corners of a rectangle, each led by a small glyph of the corner it sets, and a link switch in
//! the middle says whether they move together.
//!
//! Linked, an edit of any field gives every corner of the layer that value (`cornerRadius`);
//! independent, it changes only its own corner. The switch changes nothing but that mode: the
//! radii stay as they are until a field is edited. The fields always show what the layers hold:
//! a corner the selected layers disagree on shows "Mixed", and linked corners that differ show
//! their own values rather than one made up. The mode is remembered for the layers it was chosen
//! for, so typing equal values into the fields does not flip it by itself.

use egui::{Align, CornerRadius, Layout, Rect, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use serde_json::json;

use super::menu::block;
use super::{Document, FIELD_H, FigApp, Icon, Id, Lead, NodeId, Tokens, a11y, common, icons, tr, widgets};
use crate::i18n::tr_noop;

/// One field of the diagram.
struct Corner {
    /// The property that sets this corner alone, and the one a variable binds to.
    prop: &'static str,
    name: &'static str,
    icon: Icon,
    /// Its index in `Corners::radii`: top left, top right, bottom right, bottom left.
    k: usize,
    top: bool,
    left: bool,
}

/// In reading order, so the keyboard visits the fields as the eye does.
const CORNERS: [Corner; 4] = [
    Corner { prop: "topLeftRadius", name: tr_noop("Top left radius"), icon: Icon::CornerTopLeft, k: 0, top: true, left: true },
    Corner { prop: "topRightRadius", name: tr_noop("Top right radius"), icon: Icon::CornerTopRight, k: 1, top: true, left: false },
    Corner { prop: "bottomLeftRadius", name: tr_noop("Bottom left radius"), icon: Icon::CornerBottomLeft, k: 3, top: false, left: true },
    Corner { prop: "bottomRightRadius", name: tr_noop("Bottom right radius"), icon: Icon::CornerBottomRight, k: 2, top: false, left: false },
];

/// The height of the band between the two rows of fields, which holds the link switch.
const MID: f32 = 30.0;

/// Where the link mode of the selection is kept between frames.
fn mode_key() -> Id {
    Id::unique("corners_linked")
}

/// The `node.set` property an edit of a corner writes: `own` (that corner alone), or `cornerRadius`
/// (every corner) while the corners are linked.
fn written_prop(linked: bool, own: &'static str) -> &'static str {
    if linked { "cornerRadius" } else { own }
}

/// The mode the fields are in for `ids`: the one chosen for exactly these layers, else linked when
/// every layer's four radii agree (a layer with one radius all round) and independent when any
/// layer has differing corners, so the diagram never starts by hiding a difference.
fn mode_for(remembered: Option<(Vec<NodeId>, bool)>, ids: &[NodeId], all_uniform: bool) -> bool {
    match remembered {
        Some((who, linked)) if who == ids => linked,
        _ => all_uniform,
    }
}

/// [`mode_for`] with the remembered mode read from, and kept in, the UI's memory.
fn linked_state(ui: &Ui, ids: &[NodeId], all_uniform: bool) -> bool {
    let linked = mode_for(ui.data(|d| d.get_temp::<(Vec<NodeId>, bool)>(mode_key())), ids, all_uniform);
    ui.data_mut(|d| d.insert_temp(mode_key(), (ids.to_vec(), linked)));
    linked
}

/// The diagram for the rectangles and frames `sel`: link switch, then the four radii.
pub(super) fn radii_diagram(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) {
    let ids = sel.to_vec();
    // Each corner's value on its own: layers that agree on one corner but not another still show
    // the one they agree on.
    let value = |k: usize| common(doc, sel, |n| n.corners.radii.get(k).map(|r| (r * 100.0).round() / 100.0)).flatten();
    let shown: [Option<f64>; 4] = std::array::from_fn(value);
    let linked = linked_state(ui, &ids, crate::selection_cache::every(doc, sel, |n| n.corners.uniform().is_some()));
    let t = Tokens::get(ui.ctx());
    let mut flip = false;
    block(ui, 2.0 * FIELD_H + MID + 8.0, 4.0, |ui| {
        let area = ui.max_rect();
        ui.painter().rect_stroke(area, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
        flip = link_switch(ui, area, linked);
        // The two columns of the panel's grid; the fields sit in the corners, the switch between.
        let col = ((area.width() - 2.0 * widgets::GUTTER - 24.0) / 2.0).max(40.0);
        for c in &CORNERS {
            let at = pos2(if c.left { area.min.x } else { area.max.x - col }, if c.top { area.min.y } else { area.max.y - FIELD_H });
            let place = UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(col, FIELD_H))).layout(Layout::left_to_right(Align::Center));
            let mut field_ui = ui.new_child(place);
            corner_field(app, &mut field_ui, &ids, c, shown[c.k], linked, col);
        }
    });
    if flip {
        ui.data_mut(|d| d.insert_temp(mode_key(), (ids, !linked)));
    }
}

/// The switch in the middle of the diagram: on (outlined, with the closed chain) while the corners
/// are linked. Returns whether it was pressed.
fn link_switch(ui: &mut Ui, area: Rect, linked: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let rect = Rect::from_center_size(area.center(), vec2(24.0, 24.0));
    let mut place = ui.new_child(UiBuilder::new().max_rect(rect));
    let resp = icons::button(&mut place, if linked { Icon::LinkOn } else { Icon::LinkOff }, 24.0, linked, "");
    let tip = if linked {
        tr("Corners linked: an edit changes all four. Click to edit each corner on its own")
    } else {
        tr("Corners independent: an edit changes one corner. Click to link all four")
    };
    let resp = resp.on_hover_text(tip);
    a11y::toggle(&resp, tr("Link corner radii"), linked);
    a11y::describe(&resp, tip);
    if linked {
        ui.painter().rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    resp.clicked()
}

/// One corner's number field: what the layers hold (`None`: they differ), and an edit written as
/// the mode says. A relative edit of mixed values (`+2`) starts from each layer's own radius.
fn corner_field(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], c: &Corner, value: Option<f64>, linked: bool, width: f32) {
    let lead = Lead::Icon(c.icon, tr(c.name));
    let e = crate::variable_ui::number_field_mixed(app, ui, ids, c.prop, Id::unique(("corner", c.k)), lead, value, "", width);
    let k = c.k;
    app.field_of(ids, written_prop(linked, c.prop), e, move |n| n.corners.radii.get(k).copied().unwrap_or(0.0), |v| json!(v.max(0.0)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_chosen_for_a_selection_outlives_its_radii_becoming_equal() {
        let (a, b) = (vec![NodeId(1)], vec![NodeId(2)]);
        // Chosen independent for `a`: it stays so when the four radii now agree.
        assert!(!mode_for(Some((a.clone(), false)), &a, true));
        assert!(mode_for(Some((a.clone(), true)), &a, false));
        // Another selection starts from what its corners show.
        assert!(mode_for(Some((a.clone(), false)), &b, true));
        assert!(!mode_for(Some((a, true)), &b, false));
        assert!(!mode_for(None, &b, false));
    }
}
