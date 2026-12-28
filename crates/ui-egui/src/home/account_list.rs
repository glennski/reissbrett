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

use egui::{Align2, Color32, CornerRadius, Id, Key, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_engine::live::{FilePresence, Row, Signed};
use reissbrett_engine::reissbrett_collab::presence::Present;

use super::account::{detail, detail_of, size, state_mark, state_words};
use super::folders::{Dragged, Item, Source};
use super::presence;
use crate::a11y::{self, Tip};
use crate::home_recents::{Sort, SortKey, View, heading};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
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
    /// Move to folder… was chosen: the file's id and name.
    Move(String, String),
    /// The keyboard moved to this file, or a click chose it.
    Select(String),
    /// A header or the sort menu asked for this order.
    Sort(Sort),
    /// The Grid or List button asked for this view.
    View(View),
}

/// What the list needs to know besides the rows.
pub(super) struct Listing<'a> {
    pub who: &'a Signed,
    /// The files that are open in a tab (by id).
    pub open: &'a HashSet<String>,
    /// A rename or a delete is on its way: the menu's Rename and Delete wait.
    pub busy: bool,
    /// There are folders to move a file to, and no move is on its way.
    pub can_move: bool,
    /// The file the keyboard or a click last chose.
    pub selected: Option<&'a str>,
    /// Who is in which file, as far as that is known.
    pub present: Option<&'a FilePresence>,
}

impl Listing<'_> {
    /// A file that was never opened here can't be opened while the server is away.
    pub fn out_of_reach(&self, f: &Row) -> bool {
        self.who.desktop && self.who.offline && !f.local && f.session.is_none()
    }

    /// Who is in `f` (nobody, as far as is known, without an answer from the server).
    pub fn present(&self, f: &Row) -> &[Present] {
        self.present.and_then(|p| p.get(&f.id)).map_or(&[], Vec::as_slice)
    }

    /// Whether `f` can be moved (the server keeps folders only for files it has).
    pub fn moves(&self, f: &Row) -> bool {
        self.can_move && !f.draft
    }

    /// What a file's row or card senses: with folders, it can be dragged onto one.
    pub fn sense(&self, f: &Row) -> Sense {
        if self.moves(f) { Sense::click_and_drag() } else { Sense::click() }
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
    // Never narrower than the mark, a little room for the name, the gap and the menu button.
    let least = NAME_X + 24.0 + GAP + MORE_W + EDGE;
    let width = if width.is_finite() { width.max(least) } else { least };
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

/// The files' menu: Open, Rename…, Move to folder… and Delete….
pub(super) fn file_menu(ui: &mut Ui, f: &Row, l: &Listing, act: &mut Option<Act>) {
    let busy = l.busy;
    if crate::right::menu_item(ui, tr("Open"), "") {
        *act = Some(Act::Open(f.id.clone()));
        ui.close();
    }
    widgets::separator(ui);
    if crate::right::menu_item(ui, tr("Rename…"), "") && !busy {
        *act = Some(Act::Rename(f.id.clone(), f.name.clone()));
        ui.close();
    }
    if l.moves(f) && crate::right::menu_item(ui, tr("Move to folder…"), "") {
        *act = Some(Act::Move(f.id.clone(), f.name.clone()));
        ui.close();
    }
    if crate::right::menu_item(ui, tr("Delete…"), "") && !busy {
        *act = Some(Act::Delete(f.id.clone(), f.name.clone()));
        ui.close();
    }
}

/// The menu button of a file in `rect` (24 px), with the menu it opens.
pub(super) fn more_button(ui: &Ui, t: &Tokens, rect: Rect, f: &Row, l: &Listing, act: &mut Option<Act>) {
    let label = trf("Actions for {name}", &[("name", &f.name)]);
    let resp = ui.interact(rect, Id::unique(("account_more", &f.id)), Sense::click()).tip(&label);
    a11y::menu_button(&resp, &label, a11y::menu_open(&resp));
    crate::anim::wash(ui, &resp, rect, CornerRadius::same(5), t.pressed);
    icons::paint(ui.painter(), widgets::icon_glyph_rect(rect), Icon::Dots, t.icon);
    crate::right::menu_popup(&resp).width(240.0).show(|ui| file_menu(ui, f, l, act));
}

/// Clicks and keys on a file's row or card: a click or Enter opens it, the arrow keys are the
/// list's (they move the keyboard from file to file, not egui's own focus movement).
pub(super) fn interact(ui: &Ui, resp: &Response, f: &Row, l: &Listing, act: &mut Option<Act>) {
    if l.moves(f) && resp.drag_started() {
        resp.dnd_set_drag_payload(Dragged { source: Source::Account, item: Item::File(f.id.clone()), name: f.name.clone() });
    }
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

/// The header over the columns: what each holds. The name and the date sort the list when pressed
/// (pressed again, the other way round); the sorted one says so in its weight, an arrow and words.
fn header(ui: &mut Ui, t: &Tokens, width: f32, cols: &Columns, sort: Sort, anyone: bool) -> Option<Act> {
    let rtl = crate::i18n::right_to_left();
    let (r, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
    // Over the faces at the end of the name's column, while someone is in a file shown.
    if anyone {
        let cell = span(r, rtl, (cols.name.0 + (cols.name.1 - cols.name.0) / 2.0, cols.name.1));
        let (pos, align) = if rtl { (cell.left_center(), Align2::LEFT_CENTER) } else { (cell.right_center(), Align2::RIGHT_CENTER) };
        let label = widgets::elide_font(ui, tr("Active in file"), cell.width(), regular(11.0));
        ui.painter().text(pos, align, label, regular(11.0), t.text_secondary);
    }
    let heads = [
        (Some(cols.name), tr("Name"), Some(SortKey::Name)),
        (cols.modified, tr("Last modified"), Some(SortKey::Modified)),
        (cols.size, tr("Size"), None),
        (cols.state, tr("Status"), None),
    ];
    let mut act = None;
    for (range, label, key) in heads {
        let Some(range) = range else { continue };
        let cell = span(r, rtl, range);
        let Some(key) = key else {
            text_in(ui, cell, rtl, label, regular(11.0), t.text_secondary);
            continue;
        };
        let on = sort.key == key;
        let (font, ink) = if on { (semibold(11.0), t.text) } else { (regular(11.0), t.text_secondary) };
        // The arrow after the name of the sorted column takes room from the label, not from its neighbour.
        let shown = widgets::elide_font(ui, label, (cell.width() - 16.0).max(0.0), font.clone());
        let text_w = ui.painter().layout_no_wrap(shown.clone(), font.clone(), ink).size().x;
        let w = (text_w + 8.0 + if on { 16.0 } else { 0.0 }).min(cell.width() + 8.0);
        let y = r.min.y + 2.0..=r.max.y - 2.0;
        let hit = if rtl {
            Rect::from_x_y_ranges((cell.max.x + 4.0 - w)..=(cell.max.x + 4.0), y)
        } else {
            Rect::from_x_y_ranges((cell.min.x - 4.0)..=(cell.min.x - 4.0 + w), y)
        };
        let resp = ui.interact(hit, Id::unique(("account_head", key.id())), Sense::click());
        let order = on.then(|| if sort.descending { tr("Sorted descending") } else { tr("Sorted ascending") });
        a11y::sort_button(&resp, label, order);
        crate::anim::wash(ui, &resp, hit, CornerRadius::same(4), t.hover);
        let (pos, align) = if rtl { (cell.right_center(), Align2::RIGHT_CENTER) } else { (cell.left_center(), Align2::LEFT_CENTER) };
        let end = ui.painter().text(pos, align, shown, font, ink);
        if on {
            let icon = if sort.descending { Icon::Chevron } else { Icon::ChevronUp };
            let x = if rtl { end.min.x - 10.0 } else { end.max.x + 10.0 };
            icons::paint(ui.painter(), Rect::from_center_size(pos2(x, cell.center().y), vec2(10.0, 10.0)), icon, t.icon_secondary);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(hit, CornerRadius::same(4), Stroke::new(2.0, t.focus), StrokeKind::Outside);
        }
        if resp.clicked() {
            act = Some(Act::Sort(sort.clicked(key)));
        }
    }
    act
}

/// One file's row, its columns where `cols` puts them.
fn row(ui: &mut Ui, t: &Tokens, width: f32, cols: &Columns, f: &Row, list: &Listing, act: &mut Option<Act>) {
    let rtl = crate::i18n::right_to_left();
    let (r, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let resp = ui.interact(r, row_id(&f.id), list.sense(f));
    let out_of_reach = list.out_of_reach(f);
    let c = cells(f, list.who, out_of_reach);
    a11y::named_button(&resp, &format!("{}, {}", f.name, c.details));
    interact(ui, &resp, f, list, act);
    if !ui.is_rect_visible(r) {
        return;
    }
    let selected = list.selected == Some(f.id.as_str());
    crate::anim::state_wash(ui, &resp, selected, r, CornerRadius::same(5), t.selected_row, t.hover);
    let (icon, tint) = list.mark(f, t);
    let mark = span(r, rtl, (EDGE, EDGE + 16.0));
    icons::paint(ui.painter(), Rect::from_center_size(mark.center(), vec2(16.0, 16.0)), icon, tint);
    let ink = if out_of_reach { t.text_tertiary } else { t.text };
    // Who is in the file stands at the end of the name's column: fewer faces where it is narrow.
    let here = list.present(f);
    let room = cols.name.1 - cols.name.0;
    let most = if room >= 320.0 {
        3
    } else if room >= 220.0 {
        2
    } else {
        1
    };
    let faces = if here.is_empty() { 0.0 } else { presence::width(here.len(), most) + 8.0 };
    let mut cut = text_in(ui, span(r, rtl, (cols.name.0, cols.name.1 - faces)), rtl, &f.name, regular(12.0), ink);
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
    let name = span(r, rtl, cols.name);
    let end = if rtl { name.min.x } else { name.max.x };
    presence::group(ui, t, row_id(&f.id).with("present"), pos2(end, r.center().y), most, here, false);
    let more = Rect::from_center_size(span(r, rtl, cols.more).center(), vec2(MORE_W, MORE_W));
    more_button(ui, t, more, f, list, act);
    crate::right::context_popup(&resp).show(|ui| file_menu(ui, f, list, act));
}

/// The header and a row for each of `rows`, in the order given. The one thing the user did this
/// frame, if anything.
pub(super) fn list(ui: &mut Ui, t: &Tokens, rows: &[Row], l: &Listing, sort: Sort) -> Option<Act> {
    let width = ui.available_width();
    let cols = columns(width, l.who.desktop);
    let anyone = rows.iter().any(|f| !l.present(f).is_empty());
    let mut act = header(ui, t, width, &cols, sort, anyone);
    for f in rows {
        row(ui, t, width, &cols, f, l, &mut act);
    }
    let ids: Vec<&str> = rows.iter().map(|f| f.id.as_str()).collect();
    arrows(ui, &ids, 0, 1).or(act)
}

/// The order of `rows` by `sort`: names without regard to case, dates (when it last changed on the
/// server) newest first when descending, with a file that isn't on the server yet counting as the
/// newest. Equal keys keep the order of their ids, so the order doesn't flicker between frames.
pub(super) fn sorted(mut rows: Vec<Row>, sort: Sort) -> Vec<Row> {
    let stamp = |r: &Row| if r.draft { u64::MAX } else { r.updated };
    rows.sort_by(|a, b| {
        let o = match sort.key {
            SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortKey::Modified | SortKey::Created => stamp(a).cmp(&stamp(b)),
        };
        let o = o.then_with(|| a.id.cmp(&b.id));
        if sort.descending { o.reverse() } else { o }
    });
    rows
}

/// The sort menu and the Grid and List buttons, at the right of a row of their own.
pub(super) fn toolbar(ui: &mut Ui, t: &Tokens, view: View, sort: Sort) -> Option<Act> {
    let mut act = None;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::FIELD_H), Sense::hover());
    let toggle = Rect::from_min_size(pos2(row.max.x - 56.0, row.min.y), vec2(56.0, widgets::FIELD_H));
    ui.scope_builder(egui::UiBuilder::new().max_rect(toggle), |ui| {
        let active = Some(if view == View::Grid { 0 } else { 1 });
        match widgets::segmented(ui, &[(Icon::ViewGrid, tr("Show as grid")), (Icon::ViewList, tr("Show as list"))], active, 28.0) {
            Some(0) if view != View::Grid => act = Some(Act::View(View::Grid)),
            Some(1) if view != View::List => act = Some(Act::View(View::List)),
            _ => {}
        }
    });
    let label = tr(sort.key.label());
    let w = (ui.painter().layout_no_wrap(label.to_string(), regular(widgets::CONTROL_FONT), t.text).size().x
        + 2.0 * widgets::content_inset(f32::MAX)
        + 20.0)
        .max(110.0);
    let menu = Rect::from_min_size(pos2(toggle.min.x - 8.0 - w, row.min.y), vec2(w, widgets::FIELD_H));
    ui.scope_builder(egui::UiBuilder::new().max_rect(menu), |ui| {
        let resp = widgets::dropdown(ui, label, w, None);
        crate::right::menu_popup(&resp).show(|ui| {
            heading(ui, t, tr("Sort by"));
            for key in [SortKey::Name, SortKey::Modified] {
                if crate::right::menu_check(ui, sort.key == key, tr(key.label()), "") {
                    act = Some(Act::Sort(Sort::by(key)));
                    ui.close();
                }
            }
            ui.separator();
            heading(ui, t, tr("Order"));
            let (first, second) = if sort.key == SortKey::Name { (tr("A to Z"), tr("Z to A")) } else { (tr("Oldest first"), tr("Newest first")) };
            for (descending, label) in [(false, first), (true, second)] {
                if crate::right::menu_check(ui, sort.descending == descending, label, "") {
                    act = Some(Act::Sort(Sort { descending, ..sort }));
                    ui.close();
                }
            }
        });
    });
    act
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

    fn row(id: &str, name: &str, updated: u64, draft: bool) -> Row {
        Row {
            id: id.into(),
            name: name.into(),
            bytes: 10,
            updated,
            state: reissbrett_engine::live::SyncState::Synced,
            local: false,
            draft,
            synced: 0,
            folder: None,
            session: None,
            document: None,
        }
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    /// Names are ordered without regard to case, and the other way round when asked.
    #[test]
    fn names_sort_without_regard_to_case_either_way_round() {
        let rows = vec![row("a", "banana", 1, false), row("b", "Apple", 2, false), row("c", "cherry", 3, false)];
        let up = sorted(rows.clone(), Sort { key: SortKey::Name, descending: false });
        assert_eq!(ids(&up), ["b", "a", "c"]);
        let down = sorted(rows, Sort { key: SortKey::Name, descending: true });
        assert_eq!(ids(&down), ["c", "a", "b"]);
    }

    /// The newest change comes first; a file that isn't on the server yet is the newest of all; two
    /// files with the same date keep one order however often they are sorted.
    #[test]
    fn dates_sort_newest_first_with_a_draft_on_top_and_ties_in_a_fixed_order() {
        let rows = vec![row("a", "A", 100, false), row("b", "B", 300, false), row("d", "D", 0, true), row("c", "C", 300, false)];
        let newest = sorted(rows.clone(), Sort::by(SortKey::Modified));
        assert_eq!(ids(&newest)[0], "d");
        assert!(ids(&newest).iter().position(|i| *i == "b") != ids(&newest).iter().position(|i| *i == "c"));
        assert_eq!(*ids(&newest).last().unwrap(), "a");
        let mut shuffled = rows;
        shuffled.reverse();
        assert_eq!(ids(&sorted(shuffled, Sort::by(SortKey::Modified))), ids(&newest));
    }
}
