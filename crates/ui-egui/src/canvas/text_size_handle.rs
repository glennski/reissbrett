//! Keyboard and screen reader access to the text size handle (RSB-125). The handle itself is drawn
//! and dragged by the Move tool (`shape_overlay`, `reissbrett_engine::shape_handles`); this is the
//! control that sits under it: a slider named "Font size" with the text's size as its value. With
//! the keyboard on it the arrows step the size by 1 (Shift: 10), and an assistive technology's
//! increment and decrement do the same; each step is the `text.sizeStep` command, one undo step.
//! F6 on the canvas moves the keyboard onto it and Shift+F6 back (`a11y`); Tab stays with the layers
//! (`select.next`). It takes no pointer input (the canvas below keeps it) and is only there while
//! the handle is.

use egui::accesskit::{Action, Live};
use egui::{Id, Key, Modifiers, Rect, Sense, Ui, vec2};
use reissbrett_doc::NodeKind;
use reissbrett_engine::shape_handles::ShapeHandle;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::tr;

/// The control's side, in screen points (the handle's own grab area is about as big).
const SIDE: f32 = 16.0;
/// The smallest and the largest font size (`text.sizeStep` stops there).
const MIN: f64 = 1.0;
const MAX: f64 = 5000.0;
/// What Shift makes one arrow press step.
const BIG: f64 = 10.0;

pub(super) fn show(app: &mut FigApp, ui: &mut Ui) {
    if app.session.active_read_only().is_some() {
        return;
    }
    let Some(handle) = app.session.shape_handles().into_iter().find_map(|(h, at)| (h == ShapeHandle::FontSize).then_some(at)) else { return };
    let Ok(ds) = app.session.ds() else { return };
    let [id] = ds.selection.as_slice() else { return };
    let id = *id;
    let Some(size) = ds.doc.node(id).and_then(|n| if let NodeKind::Text(t) = &n.kind { Some(t.style.font_size) } else { None }) else { return };
    let rect = Rect::from_center_size(app.to_screen(handle[0], handle[1]), vec2(SIDE, SIDE));
    let resp = ui.interact(rect, Id::unique("text_size_handle"), Sense::focusable_noninteractive());
    a11y::slider(&resp, tr("Font size"), Some(size), MIN, MAX);
    // The canvas shortcuts (undo, Escape, Delete) keep working with the keyboard on it.
    a11y::canvas_companion(&resp);
    ui.ctx().accesskit_node_builder(resp.id, |n| {
        n.add_action(Action::Increment);
        n.add_action(Action::Decrement);
        // A change made away from the control (a drag on the canvas) is read out too.
        n.set_live(Live::Polite);
    });
    let mut delta = 0.0;
    if resp.has_focus() {
        ui.input_mut(|i| {
            // Shift first: a plain arrow also matches one pressed with Shift.
            for (key, sign) in [(Key::ArrowUp, 1.0), (Key::ArrowRight, 1.0), (Key::ArrowDown, -1.0), (Key::ArrowLeft, -1.0)] {
                delta += sign * BIG * i.count_and_consume_key(Modifiers::SHIFT, key) as f64;
                delta += sign * i.count_and_consume_key(Modifiers::NONE, key) as f64;
            }
        });
    }
    let (up, down) =
        ui.input(|i| (i.num_accesskit_action_requests(resp.id, Action::Increment), i.num_accesskit_action_requests(resp.id, Action::Decrement)));
    delta += up as f64 - down as f64;
    if delta != 0.0 {
        // A step that cannot change anything says so (a toast, which a screen reader hears too)
        // instead of failing silently in the log.
        if size <= MIN && delta < 0.0 {
            app.toast(tr("Font size is already at its smallest"));
        } else if size >= MAX && delta > 0.0 {
            app.toast(tr("Font size is already at its largest"));
        } else {
            app.run("text.sizeStep", json!({"ids": [id], "delta": delta}));
        }
    }
}
