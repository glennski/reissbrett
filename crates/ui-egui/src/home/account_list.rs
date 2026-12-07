//! Home ▸ Your files as a list: one row a file, with its details in columns that stand at the same
//! place in every row (name, last modified, size, and on the desktop how the file stands with the
//! server), under headers that say which is which. No grid, no dividers, no zebra: only the
//! alignment orders it.
//!
//! The name has the room first. A name too long for its column ends with an ellipsis without moving
//! the columns after it (the whole name is the row's tooltip); when the window is narrow the other
//! columns leave one by one (the state, then the size, then the date) and the tooltip and the
//! name a screen reader reads still say what they held. The row's menu button stays at its end.

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, Id, Key, Rect, Response, Sense, Ui, vec2};
use reissbrett_engine::live::{Row, Signed};

use super::account::{detail, detail_of, size, state_mark, state_words};
use crate::a11y::{self, Tip};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular};
use crate::widgets;

/// A row's height, and the header's.
pub(super) const ROW: f32 = 36.0;
const HEADER_H: f32 = 28.0;
/// The room before a row's mark, after its menu button, and between the columns.
const EDGE: f32 = 8.0;
const GAP: f32 = 16.0;
/// Where the name starts: after the edge and the 16 px mark and its gap.
const NAME_X: f32 = EDGE + 16.0 + 8.0;
/// The menu button at a row's end.
const MORE_W: f32 = 24.0;
/// The columns after the name.
const MODIFIED_W: f32 = 96.0;
const SIZE_W: f32 = 80.0;
const STATE_W: f32 = 168.0;
/// The name keeps at least this much room before another column is given any.
pub(super) const MIN_NAME: f32 = 160.0;

/// What the user did in the list this frame.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    /// Open the file (a click, Enter, the menu's Open).
    Open(String),
    /// Rename… was chosen: the file's id and name.
    Rename(String, String),
    /// Delete… was chosen: the file's id and name.
    Delete(String, String),
    /// The keyboard moved to this file, or a click chose it.
    Select(String),
}

/// What the list needs to know besides the rows.
pub(super) struct Listing<'a> {
    pub who: &'a Signed,
    /// The files that are open in a tab (by id).
    pub open: &'a HashSet<String>,
    /// A rename or a delete is on its way: the menu's Rename and Delete wait.
    pub busy: bool,
    /// The file the keyboard or a click last chose.
    pub selected: Option<&'a str>,
}

impl Listing<'_> {
    /// A file that was never opened here can't be opened while the server is away.
    pub fn out_of_reach(&self, f: &Row) -> bool {
        self.who.desktop && self.who.offline && !f.local && f.session.is_none()
    }

    /// The mark before a file's name, and its colour.
    pub fn mark(&self, f: &Row, t: &Tokens) -> (Icon, Color32) {
        match (self.who.desktop, self.open.contains(&f.id)) {
            (true, _) => state_mark(f.state, t),
            (false, true) => (Icon::LiveShared, t.success),
            (false, false) => (Icon::LivePrivate, t.icon_secondary),
        }
    }
}

/// The x ranges, measured from a row's left edge, of the columns of a row `width` wide. A column
/// that doesn't fit is `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Columns {
    pub name: (f32, f32),
    pub modified: Option<(f32, f32)>,
    pub size: Option<(f32, f32)>,
    pub state: Option<(f32, f32)>,
    /// The menu button's.
    pub more: (f32, f32),
}

/// The columns of a row `width` wide: the name takes what the others leave but never less than
/// [`MIN_NAME`] while another column is shown; the columns go in the order state, size, modified
/// as the room shrinks. `state` is for the desktop only (the page has no copies to say anything
/// of).
pub(super) fn columns(width: f32, desktop: bool) -> Columns {
    let width = if width.is_finite() { width.max(NAME_X + MORE_W + EDGE) } else { NAME_X + MORE_W + EDGE };
    let more = (width - EDGE - MORE_W, width - EDGE);
    // The text columns end here at the latest.
    let right = more.0 - GAP;
    // From the one that stays longest: each takes its width and the gap before it.
    let wanted = [MODIFIED_W, SIZE_W, STATE_W];
    let mut kept = 0;
    let mut block = 0.0;
    for (i, w) in wanted.iter().enumerate() {
        if i == 2 && !desktop {
            break;
        }
        if right - (block + w + GAP) - NAME_X < MIN_NAME {
            break;
        }
        block += w + GAP;
        kept = i + 1;
    }
    let name_end = right - block;
    let mut x = name_end + GAP;
    let mut next = |i: usize| {
        (i < kept).then(|| {
            let range = (x, x + wanted[i]);
            x += wanted[i] + GAP;
            range
        })
    };
    let (modified, size, state) = (next(0), next(1), next(2));
    Columns { name: (NAME_X, name_end), modified, size, state, more }
}

/// What a row says in its columns, and the whole of it in one line.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cells {
    pub modified: String,
    pub size: String,
    pub state: String,
    /// The details after the name, as one line: for the tooltip and the name a screen reader reads.
    pub details: String,
}

/// The cells of file `f`.
pub(super) fn cells(f: &Row, who: &Signed, out_of_reach: bool) -> Cells {
    let date = reissbrett_engine::live::utc_date(f.updated);
    let modified = if f.updated == 0 { String::new() } else { date.get(..10).unwrap_or(&date).to_string() };
    let size = if f.draft { String::new() } else { size(f.bytes) };
    let (state, details) = if who.desktop {
        let state = if out_of_reach { tr("Not on this computer yet") } else { state_words(f.state) };
        let all = detail_of(f);
        let all = if out_of_reach { trf("{details} · Not on this computer yet", &[("details", &all)]) } else { all };
        (state.to_string(), all)
    } else {
        (String::new(), detail(&serde_json::json!({"bytes": f.bytes, "updated": f.updated})))
    };
    Cells { modified, size, state, details }
}

/// The id of a file's row or card: the same in both views, so the keyboard stays on the file when
/// the view changes.
pub(super) fn row_id(file: &str) -> Id {
    Id::unique(("account_file", file))
}

/// `range` (from a row's left edge) as a rectangle in `r`, mirrored in a right-to-left window.
fn span(r: Rect, rtl: bool, range: (f32, f32)) -> Rect {
    widgets::flip_rect(rtl, r, Rect::from_x_y_ranges((r.min.x + range.0)..=(r.min.x + range.1), r.y_range()))
}

/// `text` in `font` at the start of `rect` (its right end in a right-to-left window), cut with an
/// ellipsis to fit; true when it was cut.
pub(super) fn text_in(ui: &Ui, rect: Rect, rtl: bool, text: &str, font: egui::FontId, color: Color32) -> bool {
    let shown = widgets::elide_font(ui, text, rect.width(), font.clone());
    let (pos, align) = if rtl { (rect.right_center(), Align2::RIGHT_CENTER) } else { (rect.left_center(), Align2::LEFT_CENTER) };
    ui.painter().text(pos, align, &shown, font, color);
    shown != text
}

/// The files' menu: Open, Rename… and Delete….
pub(super) fn file_menu(ui: &mut Ui, f: &Row, busy: bool, act: &mut Option<Act>) {
    if crate::right::menu_item(ui, tr("Open"), "") {
        *act = Some(Act::Open(f.id.clone()));
        ui.close();
    }
    widgets::separator(ui);
    if crate::right::menu_item(ui, tr("Rename…"), "") && !busy {
        *act = Some(Act::Rename(f.id.clone(), f.name.clone()));
        ui.close();
    }
    if crate::right::menu_item(ui, tr("Delete…"), "") && !busy {
        *act = Some(Act::Delete(f.id.clone(), f.name.clone()));
        ui.close();
    }
}

/// The menu button of a file in `rect` (24 px), with the menu it opens.
pub(super) fn more_button(ui: &Ui, t: &Tokens, rect: Rect, f: &Row, busy: bool, act: &mut Option<Act>) {
    let label = trf("Actions for {name}", &[("name", &f.name)]);
    let resp = ui.interact(rect, Id::unique(("account_more", &f.id)), Sense::click()).tip(&label);
    a11y::menu_button(&resp, &label, a11y::menu_open(&resp));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), t.pressed);
    }
    icons::paint(ui.painter(), widgets::icon_glyph_rect(rect), Icon::Dots, t.icon);
    crate::right::menu_popup(&resp).width(240.0).show(|ui| file_menu(ui, f, busy, act));
}

/// Clicks and keys on a file's row or card: a click or Enter opens it, the arrow keys are the
/// list's (they move the keyboard from file to file, not egui's own focus movement).
pub(super) fn interact(ui: &Ui, resp: &Response, f: &Row, act: &mut Option<Act>) {
    if resp.gained_focus() {
        *act = Some(Act::Select(f.id.clone()));
    }
    if resp.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
        });
    }
    let enter = resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if resp.clicked() || enter {
        *act = Some(Act::Open(f.id.clone()));
    } else if resp.secondary_clicked() {
        *act = Some(Act::Select(f.id.clone()));
        resp.request_focus();
    }
}

/// The arrow keys on the file that has the keyboard: the one `across` after or before it, or
/// `down` after or before it, takes the keyboard (stopping at the first and last). `across` 0: the
/// keys left and right do nothing.
pub(super) fn arrows(ui: &Ui, ids: &[&str], across: usize, down: usize) -> Option<Act> {
    let at = ids.iter().position(|id| ui.memory(|m| m.has_focus(row_id(id))))?;
    let pressed = |k: Key| ui.input(|i| i.key_pressed(k) && !i.modifiers.any());
    let to = if pressed(Key::ArrowRight) {
        (across > 0).then(|| at + across)
    } else if pressed(Key::ArrowLeft) {
        (across > 0).then(|| at.checked_sub(across)).flatten()
    } else if pressed(Key::ArrowDown) {
        Some(at + down)
    } else if pressed(Key::ArrowUp) {
        at.checked_sub(down)
    } else {
        None
    };
    let id = *ids.get(to?)?;
    ui.memory_mut(|m| m.request_focus(row_id(id)));
    Some(Act::Select(id.to_string()))
}

/// The header over the columns: what each holds.
fn header(ui: &mut Ui, t: &Tokens, width: f32, cols: &Columns) {
    let rtl = crate::i18n::right_to_left();
    let (r, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
    let heads = [(Some(cols.name), tr("Name")), (cols.modified, tr("Last modified")), (cols.size, tr("Size")), (cols.state, tr("Status"))];
    for (range, label) in heads {
        if let Some(range) = range {
            text_in(ui, span(r, rtl, range), rtl, label, regular(11.0), t.text_secondary);
        }
    }
}

/// One file's row, its columns where `cols` puts them.
fn row(ui: &mut Ui, t: &Tokens, width: f32, cols: &Columns, f: &Row, list: &Listing, act: &mut Option<Act>) {
    let rtl = crate::i18n::right_to_left();
    let (r, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let resp = ui.interact(r, row_id(&f.id), Sense::click());
    let out_of_reach = list.out_of_reach(f);
    let c = cells(f, list.who, out_of_reach);
    a11y::named_button(&resp, &format!("{}, {}", f.name, c.details));
    interact(ui, &resp, f, act);
    if !ui.is_rect_visible(r) {
        return;
    }
    let selected = list.selected == Some(f.id.as_str());
    if selected {
        ui.painter().rect_filled(r, CornerRadius::same(5), t.selected_row);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(5), t.hover);
    }
    let (icon, tint) = list.mark(f, t);
    let mark = span(r, rtl, (EDGE, EDGE + 16.0));
    icons::paint(ui.painter(), Rect::from_center_size(mark.center(), vec2(16.0, 16.0)), icon, tint);
    let ink = if out_of_reach { t.text_tertiary } else { t.text };
    let mut cut = text_in(ui, span(r, rtl, cols.name), rtl, &f.name, regular(12.0), ink);
    for (range, text) in [(cols.modified, &c.modified), (cols.size, &c.size), (cols.state, &c.state)] {
        if let Some(range) = range {
            cut |= text_in(ui, span(r, rtl, range), rtl, text, regular(11.5), t.text_secondary);
        }
    }
    // A column that left (no room) still has its say in the tooltip.
    let left_out = (cols.modified.is_none() && !c.modified.is_empty())
        || (cols.size.is_none() && !c.size.is_empty())
        || (list.who.desktop && cols.state.is_none());
    let resp = if cut || left_out { resp.on_hover_text(format!("{}\n{}", f.name, c.details)) } else { resp };
    super::focus_ring(ui, t, r, &resp, 5);
    let more = Rect::from_center_size(span(r, rtl, cols.more).center(), vec2(MORE_W, MORE_W));
    more_button(ui, t, more, f, list.busy, act);
    crate::right::context_popup(&resp).show(|ui| file_menu(ui, f, list.busy, act));
}

/// The header and a row for each of `rows`, in the order given. The one thing the user did this
/// frame, if anything.
pub(super) fn list(ui: &mut Ui, t: &Tokens, rows: &[Row], l: &Listing) -> Option<Act> {
    let width = ui.available_width();
    let cols = columns(width, l.who.desktop);
    let mut act = None;
    header(ui, t, width, &cols);
    for f in rows {
        row(ui, t, width, &cols, f, l, &mut act);
    }
    let ids: Vec<&str> = rows.iter().map(|f| f.id.as_str()).collect();
    arrows(ui, &ids, 0, 1).or(act)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths() -> impl Iterator<Item = f32> {
        (240..=1600).step_by(20).map(|w| w as f32)
    }

    fn shown(c: &Columns) -> usize {
        [c.modified, c.size, c.state].iter().flatten().count()
    }

    /// The name never gets less than its minimum while the window can hold it, and no two columns
    /// overlap or leave their order.
    #[test]
    fn the_name_keeps_its_room_and_columns_never_overlap() {
        for desktop in [false, true] {
            for width in widths() {
                let c = columns(width, desktop);
                assert!(c.name.1 - c.name.0 >= MIN_NAME, "{width}: {c:?}");
                let mut end = c.name.1;
                for (start, stop) in [c.modified, c.size, c.state].into_iter().flatten() {
                    assert!(start >= end + GAP - 0.01 && stop > start, "{width}: {c:?}");
                    end = stop;
                }
                assert!(end + GAP <= c.more.0 + 0.01 && c.more.1 <= width, "{width}: {c:?}");
            }
        }
    }

    /// More room never takes a column away, and they come back in the order modified, size, state:
    /// the state is the first to leave when the window narrows, the date the last.
    #[test]
    fn columns_leave_in_a_fixed_order_as_the_window_narrows() {
        let mut before = (false, false, false);
        let mut count = 0;
        for width in widths() {
            let c = columns(width, true);
            let now = (c.modified.is_some(), c.size.is_some(), c.state.is_some());
            assert!(now.0 >= before.0 && now.1 >= before.1 && now.2 >= before.2, "{width}: {c:?}");
            assert!(!now.2 || now.1, "the state shows only with the size: {c:?}");
            assert!(!now.1 || now.0, "the size shows only with the date: {c:?}");
            assert!(shown(&c) >= count);
            before = now;
            count = shown(&c);
        }
        assert_eq!(count, 3, "a wide window shows every column");
    }

    /// A page has no copies on a computer to say anything of: no state column at any width.
    #[test]
    fn the_page_has_no_state_column() {
        assert!(widths().all(|w| columns(w, false).state.is_none()));
    }

    /// A width that isn't a number still gives a usable layout.
    #[test]
    fn a_width_that_is_not_a_number_still_lays_out() {
        let c = columns(f32::NAN, true);
        assert!(c.name.1 > c.name.0);
    }
}
