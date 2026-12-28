//! The system notice: the one card every system message uses (the design's
//! `Feedback/System notice/*`): a connection that dropped, a file that changed on disk, a save that
//! failed, a short confirmation. It floats at the top centre of the workspace, 16 pt from the edge,
//! over the canvas and clear of the panels.
//!
//! - Six kinds: Information, Warning, Error, Success, Progress and Critical. Warning and Error
//!   tint the whole card, Critical is a solid card, the others are the panel's tone with a tinted
//!   icon slot.
//! - A card that goes by itself (a toast) shows a ring round its icon that runs down with the time
//!   left, and slides out when it is nearly over. One that stays (a lost connection) has no ring.
//! - It slides in from above and fades in; under reduced motion it just appears, with no ring.
//! - Only one is dominant: a persistent card takes the top place and a toast sits below it
//!   ([`taken_below`]).

use std::f32::consts::TAU;

use egui::{Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, vec2};

use crate::a11y;
use crate::anim::{self, ease_out};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};

/// What a notice is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A neutral hint.
    #[default]
    Information,
    /// Needs attention: the connection is down, a font is missing.
    Warning,
    /// Something failed and says what to do next.
    Error,
    /// Something finished.
    Success,
    /// Something is under way.
    Progress,
    /// Data or the work itself is in danger: stays until it is dealt with.
    Critical,
}

impl Kind {
    /// The name a screen reader and `ui.inspect` give it.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Information => "information",
            Kind::Warning => "warning",
            Kind::Error => "error",
            Kind::Success => "success",
            Kind::Progress => "progress",
            Kind::Critical => "critical",
        }
    }

    /// How long a toast of this kind stays (seconds): what asks for a decision stays longer.
    pub fn secs(self) -> f64 {
        match self {
            Kind::Warning | Kind::Error => crate::clock::TOAST_SECS * 2.0,
            _ => crate::clock::TOAST_SECS,
        }
    }
}

/// One card to show.
pub struct Card<'a> {
    pub kind: Kind,
    pub title: &'a str,
    /// A second line; empty for none.
    pub body: &'a str,
    /// The buttons, first is the main one.
    pub actions: &'a [&'a str],
    /// For a card that goes by itself: the share of its time that is left (1 to 0).
    pub left: Option<f32>,
    /// Whether it moves in and out (not under reduced motion).
    pub motion: bool,
}

/// What the person did with a card this frame.
#[derive(Default)]
pub struct Reply {
    /// The action that was clicked (its index in [`Card::actions`]).
    pub action: Option<usize>,
    /// Where the card ends, down the screen: what is to sit below it starts here.
    pub bottom: f32,
}

const GAP_TOP: f32 = 16.0;
const SLOT: f32 = 32.0;
const SLOT_CRITICAL: f32 = 36.0;
/// How long it takes to come in, and to go out.
const IN_SECS: f64 = 0.28;
pub const OUT_SECS: f64 = 0.25;

/// The colours of one card.
struct Look {
    fill: Color32,
    stroke: Color32,
    /// The icon slot's fill and the mark in it.
    slot: Color32,
    mark: Color32,
    title: Color32,
    body: Color32,
    /// An action button's fill and its label; the main one first, then the others.
    action: (Color32, Color32),
    radius: u8,
}

fn look(t: &Tokens, kind: Kind) -> Look {
    let tone = match kind {
        Kind::Information => {
            if t.dark {
                Color32::from_rgb(0x60, 0xA5, 0xFA)
            } else {
                Color32::from_rgb(0x25, 0x63, 0xEB)
            }
        }
        Kind::Progress => {
            if t.dark {
                Color32::from_rgb(0xA7, 0x8B, 0xFA)
            } else {
                Color32::from_rgb(0x7C, 0x3A, 0xED)
            }
        }
        Kind::Warning => {
            if t.dark {
                Color32::from_rgb(0xF5, 0x9E, 0x0B)
            } else {
                Color32::from_rgb(0xB4, 0x53, 0x09)
            }
        }
        Kind::Success => t.success,
        Kind::Error | Kind::Critical => t.danger,
    };
    let quiet = Look {
        fill: t.panel,
        stroke: t.border,
        slot: anim::mix(t.panel, tone, 0.14),
        mark: tone,
        title: t.text,
        body: t.text_secondary,
        action: (t.border, t.text),
        radius: 14,
    };
    match kind {
        Kind::Warning | Kind::Error => Look {
            fill: anim::mix(t.panel, tone, if t.dark { 0.16 } else { 0.10 }),
            stroke: anim::mix(t.panel, tone, if t.dark { 0.62 } else { 0.55 }),
            // The tinted card's main action is solid in its tone.
            action: (
                if kind == Kind::Warning && t.dark { Color32::from_rgb(0xF6, 0xC4, 0x53) } else { tone },
                crate::live::text_on(if kind == Kind::Warning && t.dark { Color32::from_rgb(0xF6, 0xC4, 0x53) } else { tone }),
            ),
            ..quiet
        },
        Kind::Critical if t.dark => Look {
            fill: Color32::from_rgb(0x6F, 0x21, 0x32),
            stroke: Color32::from_rgb(0xF1, 0x84, 0x96),
            slot: Color32::from_rgb(0xFF, 0xB2, 0xBE),
            mark: Color32::from_rgb(0x4A, 0x0B, 0x1A),
            title: Color32::from_rgb(0xFF, 0xF5, 0xF6),
            body: Color32::from_rgb(0xFF, 0xE2, 0xE5),
            action: (Color32::from_rgb(0xFF, 0xF2, 0xF4), Color32::from_rgb(0x65, 0x16, 0x29)),
            radius: 16,
        },
        Kind::Critical => Look {
            fill: Color32::from_rgb(0xFF, 0xDC, 0xE1),
            stroke: Color32::from_rgb(0xE0, 0x52, 0x6A),
            slot: Color32::from_rgb(0xC2, 0x30, 0x4A),
            mark: Color32::WHITE,
            title: Color32::from_rgb(0x5A, 0x10, 0x20),
            body: Color32::from_rgb(0x7A, 0x2A, 0x38),
            action: (Color32::from_rgb(0xA0, 0x20, 0x38), Color32::WHITE),
            radius: 16,
        },
        _ => quiet,
    }
}

/// How much of the card's way in has been made (0 to 1), from the time it first showed. A card
/// that was not drawn for a moment starts again.
fn entered(ctx: &egui::Context, id: Id, motion: bool) -> f32 {
    let now = ctx.input(|i| i.time);
    let key = id.with("born");
    let (born, seen): (f64, f64) = ctx.data(|d| d.get_temp(key)).unwrap_or((now, now));
    let born = if now - seen > 0.5 { now } else { born };
    ctx.data_mut(|d| d.insert_temp(key, (born, now)));
    if !motion {
        return 1.0;
    }
    let e = ((now - born) / IN_SECS).clamp(0.0, 1.0) as f32;
    if e < 1.0 {
        ctx.request_repaint();
    }
    ease_out(e)
}

/// What floats at the top centre, top to bottom: a mode's bar (a version preview, the focus view,
/// spotlight), a lost connection's notice, a changed file's notice; a toast comes below them all.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Slot {
    Bar,
    Connection,
    Conflict,
    /// The progress of a GIF or video export.
    Export,
}

impl Slot {
    fn key(self) -> Id {
        Id::unique(match self {
            Slot::Bar => "bar_taken",
            Slot::Connection => "connection_taken",
            Slot::Conflict => "conflict_taken",
            Slot::Export => "export_taken",
        })
    }
}

const SLOTS: [Slot; 4] = [Slot::Bar, Slot::Connection, Slot::Conflict, Slot::Export];

/// The y the things above `slot` end at (`None`: all of them, for a toast), 0 for none: what was
/// drawn this frame or the one before.
pub fn taken_above(ctx: &egui::Context, slot: Option<Slot>) -> f32 {
    let pass = ctx.cumulative_pass_nr();
    SLOTS
        .into_iter()
        .filter(|s| slot.is_none_or(|of| *s < of))
        .filter_map(|s| ctx.data(|d| d.get_temp::<(f32, u64)>(s.key())))
        .filter(|(_, at)| pass.saturating_sub(*at) <= 2)
        .map(|(y, _)| y)
        .fold(0.0, f32::max)
}

/// Note that what sits in `slot` ends at `bottom` this frame.
pub fn note(ctx: &egui::Context, slot: Slot, bottom: f32) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(slot.key(), (bottom, pass)));
}

/// The ring that runs down round the icon: `left` of the circle remains, from the top, clockwise.
fn ring(painter: &egui::Painter, center: Pos2, r: f32, left: f32, color: Color32) {
    painter.circle_stroke(center, r, Stroke::new(2.0, anim::mix(Color32::TRANSPARENT, color, 0.25)));
    let n = ((left.clamp(0.0, 1.0) * 48.0).ceil() as usize).max(2);
    let to = TAU * left.clamp(0.0, 1.0);
    let points: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + to * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(2.0, color)));
}

/// Show `card` at the top centre of `canvas`, `below` pt from its top edge (on top of
/// whatever else floats there), and say what was done with it. `leave` (0 to 1) slides it out.
pub fn show(ctx: &egui::Context, id: Id, canvas: Rect, below: f32, card: &Card, leave: f32) -> Reply {
    let t = Tokens::get(ctx);
    let look = look(&t, card.kind);
    let critical = card.kind == Kind::Critical;
    let slot = if critical { SLOT_CRITICAL } else { SLOT };
    let (title_font, body_font) = if critical { (semibold(14.0), regular(13.0)) } else { (semibold(13.0), regular(12.0)) };
    let button_h = if critical { 36.0 } else { 32.0 };
    let width = (canvas.width() - 2.0 * GAP_TOP).clamp(280.0, if critical { 560.0 } else { 480.0 });
    let (pad_l, pad_r, pad_v, gap) = (14.0, 10.0, 12.0, 10.0);

    // The room the action buttons take, then what is left for the text.
    let labels: Vec<std::sync::Arc<egui::Galley>> =
        card.actions.iter().map(|a| ctx.fonts_mut(|f| f.layout_no_wrap((*a).to_string(), semibold(12.0), look.action.1))).collect();
    let widths: Vec<f32> = labels.iter().map(|g| (g.size().x + 24.0).max(64.0)).collect();
    let actions_w = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    let text_w = width - pad_l - pad_r - slot - gap - if widths.is_empty() { 0.0 } else { actions_w + gap };
    let layout = |s: &str, font: egui::FontId, c: Color32| ctx.fonts_mut(|f| f.layout(s.to_string(), font, c, text_w.max(80.0)));
    let title = layout(card.title, title_font, look.title);
    let body = (!card.body.is_empty()).then(|| layout(card.body, body_font, look.body));
    let text_h = title.size().y + body.as_ref().map_or(0.0, |b| 3.0 + b.size().y);
    let content_h = slot.max(if body.is_some() { text_h.max(slot) } else { text_h });
    let height = content_h + 2.0 * pad_v;

    let e = entered(ctx, id, card.motion);
    let out = if card.motion { ease_out(leave.clamp(0.0, 1.0)) } else { 0.0 };
    let visible = (e * (1.0 - out)).clamp(0.0, 1.0);
    // In from above by its own height and the gap, out the same way.
    let slide = if card.motion { -(1.0 - e + out) * (height + GAP_TOP + below) } else { 0.0 };
    let top = canvas.min.y + GAP_TOP + below + slide;
    let rect = Rect::from_min_size(egui::pos2(canvas.center().x - width / 2.0, top), vec2(width, height));

    let mut reply = Reply { bottom: canvas.min.y + GAP_TOP + below + height, ..Reply::default() };
    // A card with buttons is a layer that takes clicks; one without (a toast) floats above
    // everything and lets them through to what is under it.
    let live = !card.actions.is_empty();
    let order = if live { egui::Order::Foreground } else { egui::Order::Tooltip };
    egui::Area::new(id).order(order).fixed_pos(rect.min).interactable(live).show(ctx, |ui| {
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());
        ui.set_opacity(visible);
        let painter = ui.painter().clone();
        let radius = CornerRadius::same(look.radius);
        painter.add(
            egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.dark { 48 } else { 28 }) }
                .as_shape(rect, radius),
        );
        painter.rect(rect, radius, look.fill, Stroke::new(1.0, look.stroke), StrokeKind::Inside);

        let card_resp = ui.interact(rect, id.with("card"), Sense::hover());
        a11y::live_status(&card_resp, &if card.body.is_empty() { card.title.to_string() } else { format!("{}. {}", card.title, card.body) });

        // The icon slot, with the ring round the mark while the card runs down.
        let slot_rect = Rect::from_min_size(egui::pos2(rect.min.x + pad_l, rect.center().y - slot / 2.0), vec2(slot, slot));
        painter.rect_filled(slot_rect, CornerRadius::same(10), look.slot);
        let c = slot_rect.center();
        match card.kind {
            Kind::Information => {
                painter.text(c, Align2::CENTER_CENTER, "i", semibold(14.0), look.mark);
            }
            Kind::Warning | Kind::Critical => {
                painter.text(c, Align2::CENTER_CENTER, "!", semibold(if critical { 18.0 } else { 14.0 }), look.mark);
            }
            Kind::Error => icons::paint(&painter, Rect::from_center_size(c, vec2(14.0, 14.0)), Icon::Close, look.mark),
            Kind::Success => icons::paint(&painter, Rect::from_center_size(c, vec2(14.0, 14.0)), Icon::Check, look.mark),
            Kind::Progress => crate::loading::paint_activity(ui, Rect::from_center_size(c, vec2(16.0, 12.0))),
        }
        if let Some(left) = card.left.filter(|_| card.motion) {
            ring(&painter, c, slot / 2.0 - 3.0, left, look.mark);
        }

        // The text.
        let tx = slot_rect.max.x + gap;
        let ty = rect.center().y - text_h / 2.0;
        let title_h = title.size().y;
        painter.galley(egui::pos2(tx, ty), title, look.title);
        if let Some(b) = body {
            painter.galley(egui::pos2(tx, ty + title_h + 3.0), b, look.body);
        }

        // The buttons, right-aligned.
        let mut x = rect.max.x - pad_r - actions_w;
        for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
            let r = Rect::from_min_size(egui::pos2(x, rect.center().y - button_h / 2.0), vec2(*w, button_h));
            let resp = ui.interact(r, id.with(("action", i)), Sense::click());
            a11y::button(&resp, card.actions[i]);
            let (fill, ink) = if i == 0 { look.action } else { (t.border, t.text) };
            let fill = anim::mix(fill, Color32::WHITE, 0.12 * anim::hover(ui, &resp, true));
            painter.rect_filled(r, CornerRadius::same(if critical { 9 } else { 8 }), fill);
            painter.galley(r.center() - label.size() / 2.0, label.clone(), ink);
            if anim::keyboard_focus(ui, &resp) {
                anim::focus_ring(&painter, r, 10, t.focus);
            }
            if resp.clicked() {
                reply.action = Some(i);
            }
            x += w + gap;
        }
    });
    reply
}
