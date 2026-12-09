//! The JPG quality control: a slider and a narrow number field that show and change one whole
//! number from 1 to 100. Dragging, a click on the track, the arrow keys (Shift: ten at a time),
//! Home and End, and typing all end in the same value. A drag previews on the control and returns
//! the value once, when the pointer is let go, so it is one undo step; nothing here exports.

use egui::{CornerRadius, Event, EventFilter, Id, Key, Rect, Sense, Ui, pos2, vec2};
use reissbrett_doc::ExportSetting;

use crate::a11y;
use crate::theme::Tokens;
use crate::widgets::{self, FIELD_H, FieldEdit, Lead};

/// The lowest and the highest quality.
pub const MIN: u8 = 1;
pub const MAX: u8 = 100;
/// The number field's width, and the space between it and the slider.
const NUMBER_W: f32 = 52.0;
const GAP: f32 = 8.0;
/// The knob's size and the track's thickness.
const THUMB: f32 = 16.0;
const TRACK_H: f32 = 4.0;
/// How far Shift and the arrow keys move the value.
const BIG_STEP: f64 = 10.0;

/// `v` as a quality: rounded, within `MIN..=MAX`; anything that is not a number is the default.
pub fn clamp(v: f64) -> u8 {
    if v.is_finite() { v.round().clamp(f64::from(MIN), f64::from(MAX)) as u8 } else { ExportSetting::DEFAULT_QUALITY }
}

/// The quality `key` sets from `value` (`shift`: arrows move ten), if it is a key of the slider.
pub fn key_value(value: u8, key: Key, shift: bool) -> Option<u8> {
    let step = if shift { BIG_STEP } else { 1.0 };
    let by = |d: f64| Some(clamp(f64::from(value) + d));
    match key {
        Key::ArrowLeft | Key::ArrowDown => by(-step),
        Key::ArrowRight | Key::ArrowUp => by(step),
        Key::Home => Some(MIN),
        Key::End => Some(MAX),
        _ => None,
    }
}

/// The quality at screen position `x` on a track that starts at `left` and is `width` long.
pub fn value_at(x: f32, left: f32, width: f32) -> u8 {
    if width <= 0.0 {
        return MIN;
    }
    let f = ((x - left) / width).clamp(0.0, 1.0);
    clamp(f64::from(MIN) + f64::from(f) * f64::from(MAX - MIN))
}

/// The next slider key pressed this frame (taken, so nothing else reads it): the key and whether
/// Shift was held.
fn take_key(ui: &Ui) -> Option<(Key, bool)> {
    ui.input_mut(|i| {
        let at = i.events.iter().position(|e| {
            matches!(e, Event::Key { key, pressed: true, .. } if matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End))
        })?;
        match i.events.remove(at) {
            Event::Key { key, modifiers, .. } => Some((key, modifiers.shift)),
            _ => None,
        }
    })
}

/// The quality control across the available width: the slider, then the number field. `value` is
/// the quality now, `name` what a screen reader calls both. Returns the new quality when it was
/// set (a drag's end, a click on the track, a key, a typed number), never one that equals `value`.
pub fn quality_field(ui: &mut Ui, id: Id, value: u8, name: &str) -> Option<u8> {
    let t = Tokens::get(ui.ctx());
    let value = value.clamp(MIN, MAX);
    let live_id = id.with("live");
    let mut shown = ui.data(|d| d.get_temp::<u8>(live_id)).unwrap_or(value);
    let slider_w = (ui.available_width() - NUMBER_W - GAP).max(48.0);
    let mut out: Option<u8> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let (rect, _) = ui.allocate_exact_size(vec2(slider_w, FIELD_H), Sense::hover());
        let resp = ui.interact(rect, id.with("slider"), Sense::click_and_drag());
        let left = rect.min.x + THUMB / 2.0;
        let span = (rect.width() - THUMB).max(1.0);
        if let Some(pos) = resp.interact_pointer_pos() {
            let at = value_at(pos.x, left, span);
            if resp.dragged() || resp.drag_started() {
                // Previewed on the control; the value is set when the pointer is let go.
                shown = at;
                ui.data_mut(|d| d.insert_temp(live_id, at));
            } else if resp.clicked() {
                out = Some(at);
            }
        }
        if resp.drag_stopped() {
            out = ui.data(|d| d.get_temp::<u8>(live_id)).or(out);
        }
        if resp.has_focus() {
            // The arrow keys are the slider's while it has the keyboard, not focus movement.
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let mut current = value;
            while let Some((key, shift)) = take_key(ui) {
                if let Some(v) = key_value(current, key, shift) {
                    current = v;
                }
            }
            if current != value {
                out = Some(current);
            }
        }
        a11y::slider(&resp, name, Some(f64::from(shown)), f64::from(MIN), f64::from(MAX));
        let centre = pos2(left + span * f32::from(shown - MIN) / f32::from(MAX - MIN), rect.center().y);
        let track = Rect::from_min_max(pos2(left, centre.y - TRACK_H / 2.0), pos2(left + span, centre.y + TRACK_H / 2.0));
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same(2), t.border_strong);
        p.rect_filled(Rect::from_min_max(track.min, pos2(centre.x, track.max.y)), CornerRadius::same(2), t.text_secondary);
        if resp.is_pointer_button_down_on() {
            p.circle_filled(centre, THUMB * 0.75, t.pressed);
        } else if resp.hovered() || resp.has_focus() {
            p.circle_filled(centre, THUMB * 0.625, t.hover);
        }
        p.circle_filled(centre, THUMB / 2.0, t.text);
        a11y::ring_around(ui, rect, &resp);
        // The number field sets the same value; an out-of-range number is held at the limit, and
        // an empty or invalid one sets nothing (the field shows the last value again).
        match widgets::number_field(ui, id.with("number"), Lead::Named(name), Some(f64::from(shown)), "", NUMBER_W, 1.0) {
            Some(FieldEdit::Set(v)) => out = Some(clamp(v)),
            Some(FieldEdit::Scrub(v, true)) => out = Some(clamp(v)),
            Some(FieldEdit::Scrub(v, false)) => {
                ui.data_mut(|d| d.insert_temp(live_id, clamp(v)));
            }
            None => {}
        }
    });
    if out.is_some() {
        ui.data_mut(|d| d.remove_temp::<u8>(live_id));
    }
    out.filter(|q| *q != value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_are_held_to_the_range_and_nonsense_is_the_default() {
        assert_eq!(clamp(0.0), MIN);
        assert_eq!(clamp(-5.0), MIN);
        assert_eq!(clamp(150.0), MAX);
        assert_eq!(clamp(72.4), 72);
        assert_eq!(clamp(f64::NAN), ExportSetting::DEFAULT_QUALITY);
    }

    #[test]
    fn the_keys_move_the_value_and_stop_at_the_ends() {
        assert!(key_value(50, Key::ArrowRight, false) > Some(50));
        assert_eq!(key_value(50, Key::ArrowLeft, false), Some(49));
        assert!(key_value(50, Key::ArrowRight, true) > key_value(50, Key::ArrowRight, false));
        assert_eq!(key_value(MAX, Key::ArrowRight, false), Some(MAX));
        assert_eq!(key_value(MIN, Key::ArrowDown, true), Some(MIN));
        assert_eq!(key_value(50, Key::Home, false), Some(MIN));
        assert_eq!(key_value(50, Key::End, false), Some(MAX));
        assert_eq!(key_value(50, Key::Tab, false), None);
    }

    #[test]
    fn the_track_runs_from_the_lowest_to_the_highest_quality() {
        let (left, width) = (10.0, 200.0);
        assert_eq!(value_at(left - 30.0, left, width), MIN);
        assert_eq!(value_at(left + width + 30.0, left, width), MAX);
        let mut last = MIN;
        for step in 0..=40 {
            let v = value_at(left + width * step as f32 / 40.0, left, width);
            assert!(v >= last, "a point further right is never a lower value");
            last = v;
        }
        assert_eq!(value_at(left, left, 0.0), MIN, "a track with no length does not divide by zero");
    }
}
