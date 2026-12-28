//! Home ▸ Your files as cards: a grid that takes as many columns as the window holds, a card a
//! file. Each card has a picture area of one size for every file (a page of any shape is fitted in
//! it, never stretched), the file's mark, its name and its details, and the menu button. A file
//! that has no picture (yet, or at all) shows a neutral placeholder in the area; the card is as
//! recognisable and as usable as any other.
//!
//! The cards are the list's rows in another shape: the same files in the same order, the same
//! menu, the same keys (the arrow keys move from card to card), the same chosen file.

use egui::{CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_engine::live::Row;

use super::account_list::{Act, Listing, arrows, cells, file_menu, interact, more_button, row_id, text_in};
use super::covers::Covers;
use super::presence;
use crate::a11y;
use crate::home_recents::{GAP, card_heights, grid_columns};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};

/// The footer under a card's picture: the file's mark, name and details.
const FOOTER_H: f32 = 58.0;
/// The menu button's size, and the room it takes from the footer's right end.
const MORE: f32 = 24.0;

/// The cards of `rows`, in the order given. The one thing the user did this frame, if anything.
pub(super) fn grid(ui: &mut Ui, t: &Tokens, rows: &[Row], l: &Listing, covers: &mut Covers) -> Option<Act> {
    let (columns, card_w) = grid_columns(ui.available_width());
    let (picture_h, card_h) = card_heights(card_w);
    let mut act = None;
    for chunk in rows.chunks(columns) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), card_h), Sense::hover());
        for (i, f) in chunk.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(r.min.x + i as f32 * (card_w + GAP), r.min.y), vec2(card_w, card_h));
            card(ui, t, Place { rect, picture_h }, f, l, covers, &mut act);
        }
        ui.add_space(GAP);
    }
    let ids: Vec<&str> = rows.iter().map(|f| f.id.as_str()).collect();
    arrows(ui, &ids, 1, columns).or(act)
}

/// Where a card goes: its rectangle and how much of its height is the picture's.
#[derive(Clone, Copy)]
struct Place {
    rect: Rect,
    picture_h: f32,
}

/// The picture area of a card: inside its border, above the footer.
fn picture_area(p: Place) -> Rect {
    Rect::from_min_size(p.rect.min, vec2(p.rect.width(), p.picture_h)).shrink(1.0)
}

/// Room left around a cover in the picture area, so a page's corners keep clear of the card's.
const COVER_MARGIN: f32 = 8.0;

/// Paint a cover of `size` pixels as large as it goes in `area` (less a margin) with its
/// proportions kept, centred; a thin border keeps a page as light as the card from running into it.
fn paint_cover(ui: &Ui, t: &Tokens, area: Rect, texture: egui::TextureId, size: [usize; 2]) {
    let (w, h) = (size[0] as f32, size[1] as f32);
    let room = area.shrink(COVER_MARGIN);
    if w < 1.0 || h < 1.0 || room.width() < 1.0 || room.height() < 1.0 {
        return;
    }
    let fit = (room.width() / w).min(room.height() / h);
    let shown = Rect::from_center_size(room.center(), vec2(w * fit, h * fit));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(texture, shown, uv, egui::Color32::WHITE);
    ui.painter().rect_stroke(shown, CornerRadius::ZERO, Stroke::new(1.0, t.border), StrokeKind::Inside);
}

/// One file's card.
fn card(ui: &mut Ui, t: &Tokens, p: Place, f: &Row, l: &Listing, covers: &mut Covers, act: &mut Option<Act>) {
    let rect = p.rect;
    let out_of_reach = l.out_of_reach(f);
    let c = cells(f, l.who, out_of_reach);
    let resp = ui.interact(rect, row_id(&f.id), l.sense(f));
    a11y::named_button(&resp, &format!("{}, {}", f.name, c.details));
    interact(ui, &resp, f, l, act);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let area = picture_area(p);
    let top = CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 };
    ui.painter().rect_filled(rect, CornerRadius::same(8), crate::anim::mix(t.panel, t.hover, crate::anim::hover(ui, &resp, true)));
    ui.painter().rect_filled(area, top, t.canvas);
    // The cover: the file's first page, whole, in the room every card gives it. Nothing to show of
    // it (yet, or at all; a file made here that the server hasn't has none): a neutral file glyph.
    // Only a file the server has can have a cover.
    let cover = if f.draft { None } else { covers.picture(ui.ctx(), &f.id, f.updated) };
    match cover {
        Some((texture, size)) => paint_cover(ui, t, area, texture, size),
        None => icons::paint(ui.painter(), Rect::from_center_size(area.center(), vec2(28.0, 28.0)), Icon::Page, t.icon_secondary),
    }
    ui.painter().line_segment([pos2(rect.min.x, area.max.y + 0.5), pos2(rect.max.x, area.max.y + 0.5)], Stroke::new(1.0, t.border));
    let y = area.max.y + 1.0 + FOOTER_H / 2.0;
    let (icon, tint) = l.mark(f, t);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 24.0, y), vec2(16.0, 16.0)), icon, tint);
    let text = Rect::from_min_max(pos2(rect.min.x + 44.0, y - 20.0), pos2(rect.max.x - 12.0 - MORE, y - 2.0));
    let ink = if out_of_reach { t.text_tertiary } else { t.text };
    let mut cut = text_in(ui, text, false, &f.name, semibold(12.5), ink);
    let line: Vec<&str> = [c.modified.as_str(), c.size.as_str(), c.state.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    let second = Rect::from_min_max(pos2(text.min.x, y + 1.0), pos2(text.max.x, y + 18.0));
    cut |= text_in(ui, second, false, &line.join(" · "), regular(11.5), t.text_secondary);
    let selected = l.selected == Some(f.id.as_str());
    if selected {
        ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(2.0, t.accent), StrokeKind::Inside);
    } else {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, crate::anim::mix(t.border, t.border_strong, crate::anim::hover(ui, &resp, true))),
            StrokeKind::Inside,
        );
    }
    // The whole name and the whole line are the card's tooltip, as they are the list row's.
    let resp = if cut { resp.on_hover_text(format!("{}\n{}", f.name, c.details)) } else { resp };
    super::focus_ring(ui, t, rect, &resp, 8);
    // Who is in the file, on the picture's top corner.
    let most = if rect.width() < 240.0 { 2 } else { 3 };
    let end = if crate::i18n::right_to_left() { rect.min.x + 10.0 } else { rect.max.x - 10.0 };
    presence::group(ui, t, row_id(&f.id).with("present"), pos2(end, rect.min.y + 20.0), most, l.present(f), true);
    let more = Rect::from_center_size(pos2(rect.max.x - 12.0 - MORE / 2.0, y), vec2(MORE, MORE));
    more_button(ui, t, more, f, l, act);
    crate::right::context_popup(&resp).show(|ui| file_menu(ui, f, l, act));
}
