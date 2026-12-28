//! Who is in a file, on the file overview (RSB-55): a few overlapping avatars on the account's
//! file cards and rows. A person shows their initials on their colour, an AI agent a neutral
//! machine glyph ringed in its colour. The names, and who is an agent or is editing, are in the
//! tooltip, in what a screen reader reads, and in the popup a click or Enter opens.
//!
//! The server is asked every [`PRESENCE_REFRESH`] while the account's files are drawn
//! (`account.files.presence`); what isn't known any more isn't shown.

use egui::{Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_engine::live::PRESENCE_REFRESH;
use reissbrett_engine::reissbrett_collab::presence::Present;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular, semibold};

pub const COMMAND: &str = "account.files.presence";
/// An avatar's diameter, and how much of it the next one covers.
const AVATAR: f32 = 20.0;
const OVERLAP: f32 = 4.0;
/// The room around the avatars of a card's pill.
const PILL: f32 = 3.0;

/// Ask again who is in the files when it is time. Called each frame the account's files show.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    // Only a server that keeps folders (0.23 and later) says who is in a file.
    let Some(a) = app.session.account() else { return };
    if (a.desktop && a.offline) || app.session.account_folders().is_none() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let due = app.ui.home_view.account.presence_asked.is_none_or(|t| now - t >= PRESENCE_REFRESH.as_secs_f64());
    if due && !app.session.waiting_for(COMMAND) {
        app.ui.home_view.account.presence_asked = Some(now);
        app.run_background(ctx, COMMAND, json!({}), Box::new(|_, _, _| {}));
    }
    ctx.request_repaint_after(PRESENCE_REFRESH);
}

/// What one participant is called: the name, then that it is an AI agent, is editing, is you.
pub fn line(p: &Present) -> String {
    let mut out = p.name.clone();
    for (on, word) in [(p.agent, tr("AI agent")), (p.editing, tr("editing")), (p.you, tr("you"))] {
        if on {
            out.push_str(" · ");
            out.push_str(word);
        }
    }
    out
}

/// What a screen reader reads for a file's participants.
pub fn spoken(present: &[Present]) -> String {
    let all: Vec<String> = present.iter().map(line).collect();
    trf("In this file: {names}", &[("names", &all.join(", "))])
}

/// How many avatars show of `n` when there is room for `max`; the rest is "+n".
fn shown(n: usize, max: usize) -> usize {
    n.min(max.max(1))
}

/// The width of the group of `n` participants with at most `max` avatars.
pub fn width(n: usize, max: usize) -> f32 {
    let circles = shown(n, max) + usize::from(n > shown(n, max));
    circles as f32 * (AVATAR - OVERLAP) + OVERLAP
}

/// The group of avatars with its right end at `right` (its left end in a right-to-left window),
/// as one focusable control; on a picture, `pill` puts a plate under it.
pub fn group(ui: &Ui, t: &Tokens, id: Id, right: egui::Pos2, max: usize, present: &[Present], pill: bool) {
    if present.is_empty() {
        return;
    }
    let size = vec2(width(present.len(), max), AVATAR);
    let pad = if pill { PILL } else { 0.0 };
    let left = if crate::i18n::right_to_left() { right.x + pad } else { right.x - pad - size.x };
    let rect = Rect::from_min_size(pos2(left, right.y - AVATAR / 2.0), size);
    let resp = ui.interact(rect.expand(pad), id, Sense::click());
    a11y::button(&resp, &spoken(present));
    let p = ui.painter();
    if pill {
        p.rect_filled(rect.expand(pad), CornerRadius::same((AVATAR / 2.0 + pad) as u8), t.chrome);
        p.rect_stroke(rect.expand(pad), CornerRadius::same((AVATAR / 2.0 + pad) as u8), Stroke::new(1.0, t.border), StrokeKind::Inside);
    }
    let count = shown(present.len(), max);
    let center = |i: usize| pos2(rect.min.x + AVATAR / 2.0 + i as f32 * (AVATAR - OVERLAP), rect.center().y);
    for (i, who) in present.iter().take(count).enumerate() {
        avatar(p, t, center(i), who);
    }
    let rest = present.len() - count;
    if rest > 0 {
        p.circle(center(count), AVATAR / 2.0, t.field, Stroke::new(1.0, t.border_strong));
        p.text(center(count), Align2::CENTER_CENTER, format!("+{rest}"), semibold(9.0), t.text);
    }
    super::focus_ring(ui, t, rect.expand(pad), &resp, (AVATAR / 2.0 + pad) as u8);
    let list = |ui: &mut Ui| {
        for who in present {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(AVATAR, AVATAR), Sense::hover());
                avatar(ui.painter(), t, r.center(), who);
                ui.label(egui::RichText::new(line(who)).font(regular(12.0)).color(t.text));
            });
        }
    };
    let open = a11y::menu_open(&resp);
    if resp.has_focus() && !open {
        resp.show_tooltip_ui(list);
    }
    let resp = if open { resp } else { resp.on_hover_ui(list) };
    crate::right::menu_popup(&resp).width(260.0).show(list);
}

fn avatar(p: &egui::Painter, t: &Tokens, center: egui::Pos2, who: &Present) {
    let color = Color32::from_hex(&who.color).unwrap_or(t.icon_secondary);
    let r = AVATAR / 2.0;
    if who.agent {
        p.circle(center, r - 0.75, t.panel, Stroke::new(1.5, color));
        // A machine, no one's logo: a head with two eyes and an antenna.
        let head = Rect::from_center_size(center + vec2(0.0, 1.5), vec2(10.0, 8.0));
        p.rect_stroke(head, CornerRadius::same(2), Stroke::new(1.2, t.text), StrokeKind::Inside);
        for x in [-2.2, 2.2] {
            p.circle_filled(head.center() + vec2(x, 0.0), 1.1, t.text);
        }
        p.line_segment([head.center_top(), head.center_top() - vec2(0.0, 3.0)], Stroke::new(1.2, t.text));
    } else {
        p.circle(center, r - 0.5, color, Stroke::new(1.0, t.panel));
        // Black on a light colour, white on a dark one.
        let light = 0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b()) > 150.0;
        let ink = if light { Color32::BLACK } else { Color32::WHITE };
        p.text(center, Align2::CENTER_CENTER, initials(&who.name), semibold(9.0), ink);
    }
}

/// The first letters of the first two words of a name, upper case.
pub fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).flat_map(char::to_uppercase).collect()
}
