//! The loading indicators every wait shares (the design branch 0.21, "Laden & Fortschritt"): the
//! board mark, an inline activity, placeholder lines, an indeterminate progress track, the busy
//! line and the loading card with its four states.
//!
//! None of them invents progress: there is no percentage and no step count, only "working". Under
//! reduced motion they stand still (no pulse, no shimmer), and they never move what is around them.
//! The decoration draws no accessibility node; the status text beside it is the live status.

use egui::{Color32, CornerRadius, Rect, Sense, Ui, pos2, vec2};

use crate::a11y;
use crate::anim;
use crate::i18n::tr;
use crate::theme::{Tokens, regular, semibold};

/// How long the board mark rests on one block.
pub const HOLD_MS: f32 = 600.0;
/// How long the light takes to move to the next block.
pub const SHIFT_MS: f32 = 140.0;
const BLOCKS: usize = 3;

/// How lit each block of the board mark is (0 to 1) `ms` into the cycle: one block rests lit, then
/// the light moves on to the next one; the cycle is the loading activity, not a slowed control.
pub fn phase_levels(ms: f32) -> [f32; BLOCKS] {
    let step = HOLD_MS + SHIFT_MS;
    let at = ms.rem_euclid(step * BLOCKS as f32);
    let i = ((at / step) as usize).min(BLOCKS - 1);
    let into = at - i as f32 * step;
    let mut levels = [0.0; BLOCKS];
    if into <= HOLD_MS {
        levels[i] = 1.0;
    } else {
        let k = (into - HOLD_MS) / SHIFT_MS;
        levels[i] = 1.0 - k;
        levels[(i + 1) % BLOCKS] = k;
    }
    levels
}

/// The cycle's levels now, and when to draw next (`None`: static, nothing moves).
fn levels_now(ui: &Ui) -> ([f32; BLOCKS], Option<std::time::Duration>) {
    if anim::reduced(ui.ctx()) {
        return ([1.0, 0.0, 0.0], None);
    }
    let ms = (ui.input(|i| i.time) * 1000.0) as f32;
    let step = HOLD_MS + SHIFT_MS;
    let into = ms.rem_euclid(step);
    // Redraw once the rest ends, then every frame while the light moves.
    let wait = if into < HOLD_MS { HOLD_MS - into } else { 16.0 };
    (phase_levels(ms), Some(std::time::Duration::from_secs_f32(wait / 1000.0)))
}

fn lit(t: &Tokens, level: f32) -> Color32 {
    anim::mix(t.border_strong, t.text, level)
}

/// The board mark of `size` points: three blocks, the light resting on one at a time.
pub fn boardmark(ui: &mut Ui, size: f32) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (levels, again) = levels_now(ui);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same((size * 0.28) as u8), t.hover);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y) * size, vec2(w, h) * size);
    let r = CornerRadius::same((size * 0.07).max(1.0) as u8);
    p.rect_filled(at(0.22, 0.2, 0.24, 0.6), r, lit(&t, levels[0]));
    p.rect_filled(at(0.54, 0.2, 0.24, 0.28), r, lit(&t, levels[1]));
    p.rect_filled(at(0.54, 0.52, 0.24, 0.28), r, lit(&t, levels[2]));
    if let Some(wait) = again {
        ui.ctx().request_repaint_after(wait);
    }
}

/// Three small dots with the light moving along them, for a line of text that is waiting.
pub fn inline_activity(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 12.0), Sense::hover());
    paint_activity(ui, rect);
}

/// [`inline_activity`] in a place the caller made room for (the mark of a card, say).
pub fn paint_activity(ui: &Ui, rect: egui::Rect) {
    let t = Tokens::get(ui.ctx());
    let (levels, again) = levels_now(ui);
    for (i, level) in levels.iter().enumerate() {
        let c = pos2(rect.min.x + 2.5 + i as f32 * 5.5, rect.center().y);
        ui.painter().circle_filled(c, 1.75, lit(&t, *level));
    }
    if let Some(wait) = again {
        ui.ctx().request_repaint_after(wait);
    }
}

/// A placeholder line for text that has not arrived: still, so nothing shimmers, and as tall as
/// the line it stands for, so the content does not jump when it comes.
pub fn skeleton_line(ui: &mut Ui, width: f32, height: f32) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same((height / 2.0) as u8), t.hover);
}

/// A thin track with a bar that moves along it, for waiting of unknown length (there is no value
/// to show: a percentage is for a measured one). Still, with the bar in the middle, under reduced motion.
pub fn progress_indeterminate(ui: &mut Ui, width: f32) {
    const BAR: f32 = 0.4;
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), t.border);
    let along = if anim::reduced(ui.ctx()) {
        0.5
    } else {
        ui.ctx().request_repaint();
        let cycle = 1.6;
        let x = (ui.input(|i| i.time) as f32 / cycle).fract();
        // Eased both ways: the bar slows at the ends instead of snapping back.
        0.5 - 0.5 * (x * std::f32::consts::TAU).cos()
    };
    let room = rect.width() * (1.0 - BAR);
    let bar = Rect::from_min_size(rect.min + vec2(room * along, 0.0), vec2(rect.width() * BAR, 4.0));
    ui.painter().rect_filled(bar, CornerRadius::same(2), t.text_secondary);
}

/// An activity and what is being waited for. The text is the live status: a screen reader says it
/// when it changes, not on every frame.
pub fn busy_line(ui: &mut Ui, label: &str) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        inline_activity(ui);
        let r = ui.label(egui::RichText::new(label).font(regular(12.0)).color(t.text_secondary));
        a11y::live_status(&r, label);
    });
}

/// What the loading card says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardState {
    /// The app is starting.
    Default,
    /// A file is on its way.
    File,
    /// It has been a while; the way back to the overview is offered.
    Slow,
    /// It did not work: the reason and a retry.
    Error,
}

/// What a press on the card's buttons asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardAction {
    /// Back to the overview.
    Overview,
    /// Try the operation again.
    Retry,
}

/// The loading card: the board mark, what is happening, the file and branch it is about and, in
/// the slow and error states, the way out. `target` and `detail` are real facts (the file, the
/// cause), never filler. Shows `Retry` only when `can_retry`.
pub fn card(ui: &mut Ui, state: CardState, target: Option<&str>, detail: Option<&str>, can_retry: bool) -> Option<CardAction> {
    let t = Tokens::get(ui.ctx());
    let (title, text, label) = match state {
        CardState::Default => (tr("Making room for your ideas."), tr("Your Reißbrett will be ready shortly."), tr("Loading workspace …")),
        CardState::File => (tr("A big board for big ideas."), tr("We are bringing your file to its place."), tr("Loading file …")),
        CardState::Slow => (
            tr("The board is a bit fuller."),
            tr("This file takes a little longer. You can wait here or go back to the overview."),
            tr("Still loading the file …"),
        ),
        CardState::Error => (tr("We are stuck for the moment."), tr("The file could not be loaded. Your last saved version is kept."), ""),
    };
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.set_width(456.0);
        boardmark(ui, 84.0);
        ui.add_space(20.0);
        ui.label(egui::RichText::new(title).font(semibold(32.0)).color(t.text));
        ui.add_space(20.0);
        ui.label(egui::RichText::new(text).font(regular(14.0)).color(t.text_secondary));
        if let Some(target) = target {
            ui.add_space(20.0);
            ui.label(egui::RichText::new(target).font(regular(12.0)).color(t.text));
        }
        if state != CardState::Error {
            ui.add_space(20.0);
            progress_indeterminate(ui, 456.0);
            ui.add_space(12.0);
            busy_line(ui, label);
        }
        if let Some(detail) = detail {
            ui.add_space(12.0);
            ui.label(egui::RichText::new(detail).font(regular(12.0)).color(t.text_secondary));
        }
        if matches!(state, CardState::Slow | CardState::Error) {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                if crate::widgets::button(ui, tr("Back to overview"), false, true).clicked() {
                    action = Some(CardAction::Overview);
                }
                if state == CardState::Error && can_retry && crate::widgets::button(ui, tr("Try again"), true, true).clicked() {
                    action = Some(CardAction::Retry);
                }
            });
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exactly one block rests lit; the light then moves to the next, so over a cycle every block
    /// is lit in turn and the lit amount always adds up to one (nothing flashes or dims out).
    #[test]
    fn the_light_rests_on_one_block_and_moves_on() {
        let mut seen = [false; BLOCKS];
        for ms in (0..(HOLD_MS + SHIFT_MS) as i32 * BLOCKS as i32).step_by(10) {
            let l = phase_levels(ms as f32);
            assert!((l.iter().sum::<f32>() - 1.0).abs() < 1e-4, "at {ms} ms: {l:?}");
            for (i, v) in l.iter().enumerate() {
                if *v > 0.999 {
                    seen[i] = true;
                }
            }
        }
        assert!(seen.iter().all(|s| *s));
    }

    /// The rest is longer than the move, as the design asks: the mark is calm, not busy.
    #[test]
    fn it_rests_longer_than_it_moves() {
        const { assert!(HOLD_MS > SHIFT_MS) };
        let resting = (0..(HOLD_MS as i32)).filter(|ms| phase_levels(*ms as f32)[0] > 0.999).count();
        assert!(resting as f32 > HOLD_MS * 0.99);
    }
}
