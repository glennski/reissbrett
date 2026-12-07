//! The Motion section of the Design panel (RSB-120): for the selected layer, each property a clip can
//! animate with the layer's own value and a keyframe button that puts a keyframe at the playhead
//! (the layer's value, the base the clip overlays), updates it or takes it away. The button runs
//! `motion.keyframe.set` or `motion.keyframe.delete`, as the timeline does.

use egui::{Align2, CornerRadius, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use reissbrett_doc::{Document, MotionProp, MotionTrack, MotionTrackState, MotionValue, NodeId};
use reissbrett_engine::cmd::motion as engine;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::icons::Icon;
use crate::motion_panel::{KeyAction, fmt_time, key_action, prop_label, toggle_key};
use crate::theme::{Tokens, regular};
use crate::widgets::{self, PAD, PAD_RIGHT};

/// A value as the section shows it.
fn show_value(v: &MotionValue) -> String {
    match v {
        MotionValue::Number(n) => widgets::fmt_num(*n),
        MotionValue::Color(c) => c.to_css_hex(),
    }
}

/// Draw the section for a single selected layer; returns whether it drew (so the panel adds its
/// separator). It shows once the file has a clip or the timeline is open.
pub fn section(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) -> bool {
    let [node] = sel else { return false };
    if doc.node(*node).is_none_or(|n| n.is_page()) {
        return false;
    }
    if doc.motion.is_empty() && !app.ui.motion.open {
        return false;
    }
    let t = Tokens::get(ui.ctx());
    if widgets::section_header(ui, tr("Motion"), &[(Icon::Clock, tr("Show the motion timeline"))], false) == Some(0) {
        app.run("view.motion", json!({"on": true}));
    }
    let Some(clip) = app.ui.motion.clip.and_then(|c| doc.motion_clip(c)) else {
        widgets::note(ui, tr("This file has no motion clip yet. Open the timeline to make one."), t.text_secondary);
        return true;
    };
    let time = app.ui.motion.playhead_ms(clip.duration);
    widgets::note(ui, &trf("{clip}, playhead at {time}", &[("clip", &clip.name), ("time", &fmt_time(f64::from(time)))]), t.text_secondary);
    for prop in MotionProp::ALL {
        if doc.motion_track_state(&MotionTrack::new(*node, prop)) != MotionTrackState::Live {
            continue;
        }
        let track = clip.track(*node, prop.path());
        let own = engine::base_value(doc, *node, prop);
        let animated = track.and_then(|k| k.sample(clip.local_time(f64::from(time))));
        let action = key_action(doc, clip, *node, prop.path(), time);
        let has_key = action != KeyAction::Add;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mut text = own.as_ref().map(show_value).unwrap_or_default();
        if let (Some(a), Some(o)) = (&animated, &own)
            && a != o
        {
            text = format!("{text} → {}", show_value(a));
        }
        let name = prop_label(prop);
        ui.painter().text(pos2(rect.min.x + PAD, rect.center().y), Align2::LEFT_CENTER, name, regular(11.0), t.text);
        let at = pos2(rect.min.x + PAD + 92.0, rect.center().y);
        let room = rect.max.x - PAD_RIGHT - 28.0 - at.x;
        ui.painter().text(at, Align2::LEFT_CENTER, widgets::elide(ui, &text, room), regular(11.0), t.text_secondary);
        // The keyframe button: a diamond, filled where there is a keyframe at the playhead.
        let button = Rect::from_min_size(pos2(rect.max.x - PAD_RIGHT - 24.0, rect.center().y - 12.0), vec2(24.0, 24.0));
        // The painted name and value read as one line to a screen reader (the diamond has its own node).
        let line = Rect::from_min_max(rect.min, pos2(button.min.x, rect.max.y));
        let line_resp = ui.interact(line, ui.scope_id().with(("motion_value", prop.path())), Sense::hover());
        a11y::label(&line_resp, &trf("{property}: {value}", &[("property", &name), ("value", &text)]));
        let resp = ui.interact(button, ui.scope_id().with(("motion_key", prop.path())), Sense::click());
        let label = trf("{property}: {action}", &[("property", &name), ("action", &action.label())]);
        a11y::toggle(&resp, &label, has_key);
        if resp.hovered() {
            ui.painter().rect_filled(button, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        }
        let c = button.center();
        let r = 5.5;
        let points = vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)];
        let (fill, edge) = if has_key { (t.accent, Stroke::new(1.5, t.text)) } else { (egui::Color32::TRANSPARENT, Stroke::new(1.5, t.icon)) };
        ui.painter().add(Shape::convex_polygon(points, fill, edge));
        if resp.on_hover_text(action.label()).clicked() {
            toggle_key(app, clip.id, *node, prop.path());
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_as_numbers_and_colours() {
        assert_eq!(show_value(&MotionValue::Number(12.0)), "12");
        assert_eq!(show_value(&MotionValue::Color(reissbrett_color::Color::from_hex_or_name("#FF0000").unwrap())), "#FF0000");
    }
}
