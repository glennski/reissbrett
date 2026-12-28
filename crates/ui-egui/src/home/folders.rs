//! Folders on the home screen (RSB-36): the folder cards and rows every file overview shows above
//! its files, the breadcrumb, drag and drop, and the New, Rename, Move and Delete dialogs. One
//! component for two trees: the files on this computer (`folders.*`: the app's own folders,
//! nothing moves on disk) and the account's (`account.folders.*`, `account.files.move`, kept by
//! the server). Everything acts through those commands, so a script or an agent does the same.

use egui::{Color32, CornerRadius, Id, Key, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2};
use reissbrett_engine::reissbrett_collab::folders::{Folders, MAX_DEPTH};
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::dialogs::DialogExt;
use crate::home_recents::{GAP, View, card_heights, grid_columns};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

/// Which tree: the folders of this computer's files, or of the account's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Local,
    Account,
}

/// The home screen's folder state.
#[derive(Default)]
pub struct FoldersUi {
    /// The folder shown of this computer's files, and of the account's (`None`: the top level).
    pub local: Option<String>,
    pub account: Option<String>,
    pub dialog: Option<Dialog>,
    /// The dialog's field takes the keyboard on its first frame.
    focus: bool,
}

pub enum Dialog {
    /// A new folder in `parent`, or (with `id`) a new name for that one.
    Name { source: Source, id: Option<String>, parent: Option<String>, name: String },
    /// Where a folder or a file goes.
    Move { source: Source, item: Item, name: String },
    /// Delete this folder; one that holds something says what and asks.
    Delete { source: Source, id: String },
}

/// A folder (its id) or a file (its id in the account, or its path on this computer).
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Folder(String),
    File(String),
}

/// What is being dragged.
pub struct Dragged {
    pub source: Source,
    pub item: Item,
    pub name: String,
}

/// What the user did on the folders.
#[derive(Debug, PartialEq)]
pub enum Act {
    Open(Option<String>),
    /// New folder in this one.
    New(Option<String>),
    Rename(String),
    /// Move to…: the item and its name.
    Move(Item, String),
    Delete(String),
    /// A folder or file dropped on a folder (`None`: the top level).
    Drop(Item, Option<String>),
}

/// The tree of `source` (`None`: the server keeps none, or hasn't said).
pub fn tree(app: &FigApp, source: Source) -> Option<&Folders> {
    match source {
        Source::Local => Some(&app.session.prefs.local_folders),
        Source::Account => app.session.account_folders(),
    }
}

/// The folder shown of `source` (`None`: the top level, also when the one shown is gone).
pub fn current(app: &FigApp, source: Source) -> Option<String> {
    let at = match source {
        Source::Local => &app.ui.home_view.folders.local,
        Source::Account => &app.ui.home_view.folders.account,
    };
    at.clone().filter(|id| tree(app, source).is_some_and(|t| t.get(id).is_some()))
}

pub fn open(app: &mut FigApp, source: Source, folder: Option<String>) {
    match source {
        Source::Local => app.ui.home_view.folders.local = folder,
        Source::Account => app.ui.home_view.folders.account = folder,
    }
}

/// The account folder the home screen shows: where a new or brought-in file of the account goes.
pub fn target(app: &FigApp) -> Option<String> {
    let shown =
        (app.ui.home || !app.has_files()) && app.ui.home_view.section == super::Section::Account && app.ui.home_view.file_query.trim().is_empty();
    if shown && app.session.account().is_some() { current(app, Source::Account) } else { None }
}

/// `id` is `folder` or somewhere inside it.
fn within(tree: &Folders, id: &str, folder: &str) -> bool {
    let mut at = Some(id);
    for _ in 0..=MAX_DEPTH {
        match at {
            Some(a) if a == folder => return true,
            Some(a) => at = tree.get(a).and_then(|f| f.parent.as_deref()),
            None => return false,
        }
    }
    false
}

/// `item` can go into `to`: it isn't there already, and a folder doesn't go into itself or a folder
/// inside it.
pub fn accepts(tree: &Folders, item: &Item, to: Option<&str>) -> bool {
    match item {
        Item::File(key) => tree.folder_of(key) != to,
        Item::Folder(id) => tree.get(id).is_some_and(|f| f.parent.as_deref() != to) && to.is_none_or(|t| !within(tree, t, id)),
    }
}

/// A folder as the overview shows it.
pub struct Tile {
    pub id: String,
    pub name: String,
    /// How many files and folders are directly in it.
    pub files: usize,
    pub folders: usize,
    /// The files whose pictures it may show, the first shown first (at most four are).
    pub previews: Vec<String>,
}

/// The folders directly in `parent`, by name. `rank` says which of a folder's items there are
/// (`None`: not one to show or count) and orders their pictures, highest first.
pub fn tiles(tree: &Folders, parent: Option<&str>, rank: &dyn Fn(&str) -> Option<u64>) -> Vec<Tile> {
    let mut out: Vec<Tile> = tree
        .children(parent)
        .map(|f| {
            let mut items: Vec<(u64, &str)> = tree.items(&f.id).filter_map(|i| rank(i).map(|r| (r, i))).collect();
            items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
            Tile {
                id: f.id.clone(),
                name: f.name.clone(),
                files: items.len(),
                folders: tree.children(Some(&f.id)).count(),
                // A few more than shown: a file without a picture leaves its place to the next.
                previews: items.into_iter().take(8).map(|(_, i)| i.to_string()).collect(),
            }
        })
        .collect();
    out.sort_by_key(|t| (t.name.to_lowercase(), t.id.clone()));
    out
}

/// A file's picture inside a folder card.
pub struct Preview {
    pub page: Option<Color32>,
    pub texture: Option<(TextureId, Vec2)>,
}

/// "3 files", with "· 1 folder" when it holds folders too.
pub fn count(tile: &Tile) -> String {
    let files = trn("{n} files", tile.files, &[]);
    if tile.folders == 0 { files } else { format!("{files} · {}", trn("{n} folders", tile.folders, &[])) }
}

/// The folder glyph, in a 16 pt square.
pub fn glyph(p: &egui::Painter, rect: Rect, color: Color32) {
    let at = |x: f32, y: f32| pos2(rect.min.x + x * rect.width() / 16.0, rect.min.y + y * rect.height() / 16.0);
    let outline = vec![at(1.5, 3.0), at(6.0, 3.0), at(8.0, 5.0), at(14.5, 5.0), at(14.5, 13.0), at(1.5, 13.0)];
    p.add(egui::Shape::closed_line(outline, Stroke::new(1.3, color)));
}

fn tile_id(source: Source, id: &str) -> Id {
    Id::unique(("home_folder", source == Source::Account, id))
}

/// The ring and wash of a place something is about to be dropped on.
fn drop_mark(ui: &Ui, t: &Tokens, rect: Rect, radius: u8) {
    ui.painter().rect_filled(rect, CornerRadius::same(radius), t.focus.gamma_multiply(0.16));
    ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(2.0, t.focus), StrokeKind::Inside);
}

/// Mark `resp` while something that may go into `to` is over it, and take it when let go.
fn drop_target(ui: &Ui, t: &Tokens, resp: &Response, radius: u8, source: Source, tree: &Folders, to: Option<&str>, act: &mut Option<Act>) {
    let fits = |d: &Dragged| d.source == source && accepts(tree, &d.item, to);
    if resp.dnd_hover_payload::<Dragged>().is_some_and(|d| fits(&d)) {
        drop_mark(ui, t, resp.rect, radius);
    }
    // Only the payload that fits is taken: another one stays for whoever does take it.
    if egui::DragAndDrop::payload::<Dragged>(ui.ctx()).is_some_and(|d| fits(&d))
        && let Some(d) = resp.dnd_release_payload::<Dragged>()
    {
        *act = Some(Act::Drop(d.item.clone(), to.map(str::to_string)));
    }
}

/// The dragged name by the pointer. Once a frame, while the home screen shows.
pub fn drag_ghost(ctx: &egui::Context) {
    let Some(d) = egui::DragAndDrop::payload::<Dragged>(ctx) else { return };
    let Some(at) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let t = Tokens::get(ctx);
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("home_folder_drag")));
    let galley = p.layout_no_wrap(d.name.clone(), regular(11.5), t.text);
    let rect = Rect::from_min_size(at + vec2(12.0, 8.0), galley.size() + vec2(16.0, 8.0));
    p.rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.field);
    p.rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
    p.galley(rect.min + vec2(8.0, 4.0), galley, t.text);
}

/// The way up: a button to the folder above, then `root` and each folder down to the one shown.
/// Each is also a place to drop something on.
pub fn breadcrumb(ui: &mut Ui, t: &Tokens, source: Source, tree: &Folders, current: &str, root: &str) -> Option<Act> {
    let mut path = Vec::new();
    let mut at = tree.get(current);
    while let Some(f) = at.filter(|_| path.len() <= MAX_DEPTH) {
        path.push((f.id.clone(), f.name.clone()));
        at = f.parent.as_deref().and_then(|p| tree.get(p));
    }
    path.reverse();
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let up = path.len().checked_sub(2).and_then(|i| path.get(i)).map(|(id, _)| id.clone());
        if widgets::icon_button(ui, Icon::ChevronLeft, tr("Up one folder")) {
            act = Some(Act::Open(up));
        }
        let crumb = |ui: &mut Ui, label: &str, to: Option<&str>, act: &mut Option<Act>| {
            let shown = widgets::elide_font(ui, label, 200.0, regular(12.0));
            let galley = ui.painter().layout_no_wrap(shown, regular(12.0), t.text_secondary);
            let (r, resp) = ui.allocate_exact_size(galley.size() + vec2(8.0, 8.0), Sense::click());
            a11y::button(&resp, label);
            crate::anim::wash(ui, &resp, r, CornerRadius::same(5), t.hover);
            ui.painter().galley(r.min + vec2(4.0, 4.0), galley, t.text_secondary);
            super::focus_ring(ui, t, r, &resp, 5);
            if resp.clicked() {
                *act = Some(Act::Open(to.map(str::to_string)));
            }
            drop_target(ui, t, &resp, 5, source, tree, to, act);
        };
        crumb(ui, root, None, &mut act);
        for (i, (id, name)) in path.iter().enumerate() {
            ui.label(RichText::new("/").font(regular(12.0)).color(t.text_tertiary));
            if i + 1 < path.len() {
                crumb(ui, name, Some(id), &mut act);
            } else {
                ui.label(RichText::new(widgets::elide_font(ui, name, 240.0, regular(12.0))).font(regular(12.0)).color(t.text));
            }
        }
    });
    act
}

/// What the folder section needs.
pub struct Section<'a> {
    pub source: Source,
    pub tree: &'a Folders,
    /// The folder shown: where New folder makes one.
    pub current: Option<&'a str>,
    pub tiles: &'a [Tile],
    pub view: View,
    /// Whether New folder is offered (not over search results).
    pub can_create: bool,
    /// A server request about folders is on its way: nothing starts a drag meanwhile.
    pub busy: bool,
}

/// "Folders" with New folder, and the folders as cards or rows. `preview` gives the picture of a
/// file in a card that is in view.
pub fn section(ui: &mut Ui, t: &Tokens, s: &Section, preview: &mut dyn FnMut(&str) -> Option<Preview>) -> Option<Act> {
    let mut act = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Folders")).font(semibold(12.5)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if s.can_create && widgets::button(ui, tr("New folder"), false, true).clicked() {
                act = Some(Act::New(s.current.map(str::to_string)));
            }
        });
    });
    if s.tiles.is_empty() {
        return act;
    }
    ui.add_space(8.0);
    let ids: Vec<Id> = s.tiles.iter().map(|x| tile_id(s.source, &x.id)).collect();
    let across = match s.view {
        View::Grid => {
            let (columns, card_w) = grid_columns(ui.available_width());
            let (picture_h, card_h) = card_heights(card_w);
            for row in s.tiles.chunks(columns) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), card_h), Sense::hover());
                for (i, tile) in row.iter().enumerate() {
                    let x =
                        if crate::i18n::right_to_left() { r.max.x - card_w - i as f32 * (card_w + GAP) } else { r.min.x + i as f32 * (card_w + GAP) };
                    card(ui, t, s, tile, Rect::from_min_size(pos2(x, r.min.y), vec2(card_w, card_h)), picture_h, preview, &mut act);
                }
                ui.add_space(GAP);
            }
            columns
        }
        View::List => {
            for tile in s.tiles {
                list_row(ui, t, s, tile, &mut act);
            }
            ui.add_space(16.0);
            1
        }
    };
    arrows(ui, &ids, if s.view == View::Grid { 1 } else { 0 }, across);
    act
}

/// The arrow keys move the keyboard between folders.
fn arrows(ui: &Ui, ids: &[Id], across: usize, down: usize) {
    let Some(at) = ids.iter().position(|id| ui.memory(|m| m.has_focus(*id))) else { return };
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
    if let Some(id) = to.and_then(|i| ids.get(i)) {
        ui.memory_mut(|m| m.request_focus(*id));
    }
}

/// Clicks, drags and drops on a folder's card or row.
fn interact(ui: &Ui, t: &Tokens, resp: &Response, radius: u8, s: &Section, tile: &Tile, act: &mut Option<Act>) {
    if resp.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
        });
    }
    if resp.clicked() {
        *act = Some(Act::Open(Some(tile.id.clone())));
    }
    if !s.busy && resp.drag_started() {
        resp.dnd_set_drag_payload(Dragged { source: s.source, item: Item::Folder(tile.id.clone()), name: tile.name.clone() });
    }
    drop_target(ui, t, resp, radius, s.source, s.tree, Some(&tile.id), act);
}

fn menu(ui: &mut Ui, tile: &Tile, act: &mut Option<Act>) {
    let item = |ui: &mut Ui, label: &str, what: Act, act: &mut Option<Act>| {
        if crate::right::menu_item(ui, label, "") {
            *act = Some(what);
            ui.close();
        }
    };
    item(ui, tr("Open"), Act::Open(Some(tile.id.clone())), act);
    item(ui, tr("New folder inside…"), Act::New(Some(tile.id.clone())), act);
    widgets::separator(ui);
    item(ui, tr("Rename…"), Act::Rename(tile.id.clone()), act);
    item(ui, tr("Move to…"), Act::Move(Item::Folder(tile.id.clone()), tile.name.clone()), act);
    item(ui, tr("Delete…"), Act::Delete(tile.id.clone()), act);
}

/// The "…" button of a folder, with its menu; also how the keyboard reaches the actions.
fn more_button(ui: &Ui, t: &Tokens, rect: Rect, s: &Section, tile: &Tile, act: &mut Option<Act>) {
    let label = trf("Actions for {name}", &[("name", &tile.name)]);
    let resp = ui.interact(rect, tile_id(s.source, &tile.id).with("more"), Sense::click()).tip(&label);
    a11y::menu_button(&resp, &label, a11y::menu_open(&resp));
    crate::anim::wash(ui, &resp, rect, CornerRadius::same(5), t.pressed);
    super::focus_ring(ui, t, rect, &resp, 5);
    icons::paint(ui.painter(), widgets::icon_glyph_rect(rect), Icon::Dots, t.icon);
    crate::right::menu_popup(&resp).width(240.0).show(|ui| menu(ui, tile, act));
}

fn name_of(tile: &Tile) -> String {
    format!("{}, {}", trf("Folder {name}", &[("name", &tile.name)]), count(tile))
}

#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    t: &Tokens,
    s: &Section,
    tile: &Tile,
    rect: Rect,
    picture_h: f32,
    preview: &mut dyn FnMut(&str) -> Option<Preview>,
    act: &mut Option<Act>,
) {
    let rtl = crate::i18n::right_to_left();
    let resp = ui.interact(rect, tile_id(s.source, &tile.id), Sense::click_and_drag());
    a11y::named_button(&resp, &name_of(tile));
    if !ui.is_rect_visible(rect) {
        interact(ui, t, &resp, 8, s, tile, act);
        return;
    }
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), crate::anim::mix(t.panel, t.hover, crate::anim::hover(ui, &resp, true)));
    p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, t.border), StrokeKind::Inside);
    // The folder's silhouette: a tab over the back of it.
    let area = Rect::from_min_size(rect.min, vec2(rect.width(), picture_h)).shrink(8.0);
    let tab_w = area.width() * 0.32;
    let tab_x = if rtl { area.max.x - tab_w } else { area.min.x };
    p.rect_filled(Rect::from_min_size(pos2(tab_x, area.min.y), vec2(tab_w, 20.0)), CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, t.canvas);
    let body = Rect::from_min_max(pos2(area.min.x, area.min.y + 12.0), area.max);
    p.rect_filled(body, CornerRadius::same(8), t.canvas);
    p.rect_stroke(body, CornerRadius::same(8), Stroke::new(1.0, t.border), StrokeKind::Inside);
    // Two pictures at most on a narrow card, four on a wide one; none is stood in for.
    let most = if rect.width() < NARROW_CARD { 2 } else { 4 };
    let pictures: Vec<Preview> =
        tile.previews.iter().filter_map(|k| preview(k)).filter(|x| x.page.is_some() || x.texture.is_some()).take(most).collect();
    for (slot, picture) in slots(body, pictures.len()).into_iter().zip(&pictures) {
        paint_preview(ui, t, slot, picture);
    }
    let y = rect.min.y + picture_h + (rect.height() - picture_h) / 2.0;
    let flip = |r: Rect| widgets::flip_rect(rtl, rect, r);
    let icon = flip(Rect::from_center_size(pos2(rect.min.x + 24.0, y), vec2(16.0, 16.0)));
    glyph(ui.painter(), icon, t.icon);
    let more = flip(Rect::from_center_size(pos2(rect.max.x - 20.0, y), vec2(24.0, 24.0)));
    let counted = count(tile);
    let count_w = ui.painter().layout_no_wrap(counted.clone(), regular(11.0), t.text_secondary).size().x.min(rect.width() * 0.4);
    let count_cell = flip(Rect::from_min_max(pos2(rect.max.x - 36.0 - count_w, y - 9.0), pos2(rect.max.x - 36.0, y + 9.0)));
    let name_cell = flip(Rect::from_min_max(pos2(rect.min.x + 40.0, y - 9.0), pos2(rect.max.x - 44.0 - count_w, y + 9.0)));
    let cut = super::account_list::text_in(ui, name_cell, rtl, &tile.name, semibold(12.5), t.text);
    super::account_list::text_in(ui, count_cell, rtl, &counted, regular(11.0), t.text_secondary);
    super::focus_ring(ui, t, rect, &resp, 8);
    let resp = if cut { resp.on_hover_text(format!("{}\n{counted}", tile.name)) } else { resp };
    interact(ui, t, &resp, 8, s, tile, act);
    more_button(ui, t, more, s, tile, act);
    crate::right::context_popup(&resp).show(|ui| menu(ui, tile, act));
}

/// A card narrower than this shows two pictures at most.
const NARROW_CARD: f32 = 240.0;

/// Where `n` pictures go in a folder card's `body`: one in the middle, two side by side, three as
/// two over one, four as two over two.
pub fn slots(body: Rect, n: usize) -> Vec<Rect> {
    let gap = 10.0;
    let rows = if n > 2 { 2.0 } else { 1.0 };
    let mut w = body.width() / 3.0;
    let mut h = w * 0.62;
    let room = (body.height() - gap * (rows + 1.0)) / rows;
    if h > room {
        (w, h) = (room.max(0.0) / 0.62, room.max(0.0));
    }
    let size = vec2(w, h);
    let c = body.center();
    let at = |x: f32, y: f32| Rect::from_center_size(pos2(c.x + x * (w + gap), c.y + y * (h + gap)), size);
    match n {
        0 => Vec::new(),
        1 => vec![at(0.0, 0.0)],
        2 => vec![at(-0.5, 0.0), at(0.5, 0.0)],
        3 => vec![at(-0.5, -0.5), at(0.5, -0.5), at(0.0, 0.5)],
        _ => vec![at(-0.5, -0.5), at(0.5, -0.5), at(-0.5, 0.5), at(0.5, 0.5)],
    }
}

fn paint_preview(ui: &Ui, t: &Tokens, slot: Rect, picture: &Preview) {
    let radius = CornerRadius::same(5);
    ui.painter().rect_filled(slot, radius, picture.page.unwrap_or(t.field));
    if let Some((texture, size)) = picture.texture
        && size.x > 0.0
        && size.y > 0.0
    {
        let room = slot.shrink(3.0);
        let fit = (room.width() / size.x).min(room.height() / size.y);
        let shown = Rect::from_center_size(room.center(), size * fit);
        ui.painter().image(texture, shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    ui.painter().rect_stroke(slot, radius, Stroke::new(1.0, t.border), StrokeKind::Inside);
}

/// A folder's row in a list: no pictures.
fn list_row(ui: &mut Ui, t: &Tokens, s: &Section, tile: &Tile, act: &mut Option<Act>) {
    let rtl = crate::i18n::right_to_left();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let resp = ui.interact(r, tile_id(s.source, &tile.id), Sense::click_and_drag());
    a11y::named_button(&resp, &name_of(tile));
    if !ui.is_rect_visible(r) {
        interact(ui, t, &resp, 5, s, tile, act);
        return;
    }
    crate::anim::wash(ui, &resp, r, CornerRadius::same(5), t.hover);
    let flip = |x: Rect| widgets::flip_rect(rtl, r, x);
    let y = r.center().y;
    glyph(ui.painter(), flip(Rect::from_center_size(pos2(r.min.x + 16.0, y), vec2(16.0, 16.0))), t.icon);
    let more = flip(Rect::from_center_size(pos2(r.max.x - 20.0, y), vec2(24.0, 24.0)));
    let counted = count(tile);
    let count_w = ui.painter().layout_no_wrap(counted.clone(), regular(11.5), t.text_secondary).size().x.min(r.width() * 0.4);
    let count_cell = flip(Rect::from_min_max(pos2(r.max.x - 44.0 - count_w, y - 9.0), pos2(r.max.x - 44.0, y + 9.0)));
    let name_cell = flip(Rect::from_min_max(pos2(r.min.x + 32.0, y - 9.0), pos2(r.max.x - 56.0 - count_w, y + 9.0)));
    let cut = super::account_list::text_in(ui, name_cell, rtl, &tile.name, regular(12.0), t.text);
    super::account_list::text_in(ui, count_cell, rtl, &counted, regular(11.5), t.text_secondary);
    super::focus_ring(ui, t, r, &resp, 5);
    let resp = if cut { resp.on_hover_text(format!("{}\n{counted}", tile.name)) } else { resp };
    interact(ui, t, &resp, 5, s, tile, act);
    more_button(ui, t, more, s, tile, act);
    crate::right::context_popup(&resp).show(|ui| menu(ui, tile, act));
}

/// A folder row's height.
const ROW: f32 = 40.0;

/// What a folder view shows when the folder holds nothing.
pub fn empty_folder(ui: &mut Ui, t: &Tokens) {
    ui.add_space(16.0);
    ui.label(RichText::new(tr("This folder is empty")).font(semibold(13.0)).color(t.text));
    ui.add_space(6.0);
    widgets::label(ui, tr("Create a folder or move files here."), t.text_secondary);
}

/// Act on what the user did on `source`'s folders.
pub fn apply(app: &mut FigApp, ctx: &egui::Context, source: Source, act: Act) {
    let dialog = match act {
        Act::Open(folder) => return open(app, source, folder),
        Act::Drop(item, to) => return move_item(app, ctx, source, &item, to.as_deref()),
        Act::New(parent) => Dialog::Name { source, id: None, parent, name: String::new() },
        Act::Rename(id) => {
            let Some(name) = tree(app, source).and_then(|t| t.get(&id)).map(|f| f.name.clone()) else { return };
            Dialog::Name { source, id: Some(id), parent: None, name }
        }
        Act::Move(item, name) => Dialog::Move { source, item, name },
        Act::Delete(id) => Dialog::Delete { source, id },
    };
    app.ui.home_view.folders.dialog = Some(dialog);
    app.ui.home_view.folders.focus = true;
}

/// Run a folder command: at once for this computer's folders (kept with the preferences), in the
/// background for the account's.
fn run(app: &mut FigApp, ctx: &egui::Context, source: Source, command: &str, params: Value) {
    match source {
        Source::Local => {
            if app.run(command, params).is_some() {
                app.services.save_prefs(&app.session.prefs);
            }
        }
        Source::Account => app.run_background(ctx, command, params, Box::new(|_, _, _| {})),
    }
}

/// Put a folder or a file into `to` (`None`: the top level).
pub fn move_item(app: &mut FigApp, ctx: &egui::Context, source: Source, item: &Item, to: Option<&str>) {
    let (command, params) = match (source, item) {
        (Source::Local, Item::Folder(id)) => ("folders.move", json!({"id": id, "parent": to})),
        (Source::Local, Item::File(path)) => ("folders.assign", json!({"path": path, "folder": to})),
        (Source::Account, Item::Folder(id)) => ("account.folders.move", json!({"id": id, "parent": to})),
        (Source::Account, Item::File(id)) => ("account.files.move", json!({"id": id, "folder": to})),
    };
    run(app, ctx, source, command, params);
}

/// A file's name as the lists show it.
fn file_name(app: &FigApp, source: Source, key: &str) -> Option<String> {
    match source {
        Source::Local => {
            let p = std::path::Path::new(key);
            reissbrett_engine::file_access::allowed(key, reissbrett_engine::file_access::Access::Read)
                .then(|| p.file_stem().or_else(|| p.file_name()).map_or_else(|| key.to_string(), |f| f.to_string_lossy().into_owned()))
        }
        Source::Account => app.session.unified_rows().into_iter().find(|r| r.id == key).map(|r| r.name),
    }
}

/// Every folder, depth first and by name: (id, name, depth).
fn outline(tree: &Folders, parent: Option<&str>, depth: usize, out: &mut Vec<(String, String, usize)>) {
    if depth > MAX_DEPTH {
        return;
    }
    for t in tiles(tree, parent, &|_| None) {
        out.push((t.id.clone(), t.name, depth));
        outline(tree, Some(&t.id), depth + 1, out);
    }
}

/// New folder, Rename, Move to and Delete, over whatever the home screen shows.
pub fn dialogs(app: &mut FigApp, ctx: &egui::Context) {
    // With no file open the window shows Home whatever `ui.home` says.
    if !app.ui.home && app.has_files() {
        app.ui.home_view.folders.dialog = None;
    }
    let Some(dialog) = app.ui.home_view.folders.dialog.take() else { return };
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        return;
    }
    app.ui.home_view.folders.dialog = match dialog {
        Dialog::Name { source, id, parent, name } => name_dialog(app, ctx, source, id, parent, name),
        Dialog::Move { source, item, name } => move_dialog(app, ctx, source, item, name),
        Dialog::Delete { source, id } => delete_dialog(app, ctx, source, id),
    };
}

/// Returns the dialog while it stays open.
fn name_dialog(
    app: &mut FigApp,
    ctx: &egui::Context,
    source: Source,
    id: Option<String>,
    parent: Option<String>,
    mut name: String,
) -> Option<Dialog> {
    let title = if id.is_some() { tr("Rename folder") } else { tr("New folder") };
    let (mut open, mut cancel, mut go) = (true, false, false);
    let focus = std::mem::take(&mut app.ui.home_view.folders.focus);
    crate::dialogs::window(title, ctx).id(Id::unique("Folder name")).show_dialog(ctx, title, &mut open, |ui| {
        ui.set_width(380.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let resp = widgets::text_input(ui, Id::unique("home_folder_name"), &mut name, 380.0, tr("Folder name"));
        a11y::text(&resp, tr("Folder name"), &name);
        if focus {
            resp.request_focus();
        }
        let ok = !name.trim().is_empty();
        go = ok && resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            go |= widgets::button(ui, if id.is_some() { tr("Rename") } else { tr("Create") }, true, ok).clicked();
            cancel = widgets::button(ui, tr("Cancel"), false, true).clicked();
        });
    });
    if go && !name.trim().is_empty() {
        let account = source == Source::Account;
        let (command, params) = match &id {
            Some(id) => (if account { "account.folders.rename" } else { "folders.rename" }, json!({"id": id, "name": name.trim()})),
            None => (if account { "account.folders.create" } else { "folders.create" }, json!({"name": name.trim(), "parent": parent})),
        };
        run(app, ctx, source, command, params);
        return None;
    }
    (open && !cancel).then_some(Dialog::Name { source, id, parent, name })
}

fn move_dialog(app: &mut FigApp, ctx: &egui::Context, source: Source, item: Item, name: String) -> Option<Dialog> {
    let tree = tree(app, source)?.clone();
    let title = tr("Move to folder");
    let (mut open, mut cancel, mut to) = (true, false, None);
    let focus = std::mem::take(&mut app.ui.home_view.folders.focus);
    let mut places = vec![(None, tr("Top level").to_string(), 0)];
    let mut all = Vec::new();
    outline(&tree, None, 1, &mut all);
    places.extend(all.into_iter().map(|(id, name, depth)| (Some(id), name, depth)));
    let t = Tokens::get(ctx);
    crate::dialogs::window(title, ctx).id(Id::unique("Move to folder")).show_dialog(ctx, title, &mut open, |ui| {
        ui.set_width(380.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        widgets::label(ui, &trf("Move {name} to:", &[("name", &name)]), t.text);
        ui.add_space(4.0);
        let mut first = focus;
        egui::ScrollArea::vertical().id_salt("home_folder_places").max_height(280.0).show(ui, |ui| {
            for (id, label, depth) in &places {
                let fits = accepts(&tree, &item, id.as_deref());
                ui.horizontal(|ui| {
                    ui.add_space(*depth as f32 * 16.0);
                    let resp = widgets::button(ui, &widgets::elide_font(ui, label, 300.0 - *depth as f32 * 8.0, regular(11.0)), false, fits);
                    if fits && std::mem::take(&mut first) {
                        resp.request_focus();
                    }
                    if fits && resp.clicked() {
                        to = Some(id.clone());
                    }
                });
            }
        });
        ui.add_space(4.0);
        cancel = widgets::button(ui, tr("Cancel"), false, true).clicked();
    });
    if let Some(to) = to {
        move_item(app, ctx, source, &item, to.as_deref());
        return None;
    }
    (open && !cancel).then_some(Dialog::Move { source, item, name })
}

/// Most names the delete dialog lists before "and n more".
const LISTED: usize = 8;

fn delete_dialog(app: &mut FigApp, ctx: &egui::Context, source: Source, id: String) -> Option<Dialog> {
    let tree = tree(app, source)?;
    let folder = tree.get(&id)?;
    let (name, parent) = (folder.name.clone(), folder.parent.clone());
    let above = parent.as_deref().and_then(|p| tree.get(p)).map_or_else(|| tr("Top level").to_string(), |f| f.name.clone());
    let folders: Vec<String> = tiles(tree, Some(&id), &|_| None).into_iter().map(|t| t.name).collect();
    let keys: Vec<String> = tree.items(&id).map(str::to_string).collect();
    let files: Vec<String> = keys.iter().filter_map(|k| file_name(app, source, k)).collect();
    // What the command counts, whether or not every name is known here.
    let empty = folders.is_empty() && keys.is_empty();
    let t = Tokens::get(ctx);
    let title = tr("Delete folder");
    let (mut open, mut cancel, mut go) = (true, false, false);
    let focus = std::mem::take(&mut app.ui.home_view.folders.focus);
    crate::dialogs::window(title, ctx).id(Id::unique("Delete folder")).show_dialog(ctx, title, &mut open, |ui| {
        ui.set_width(380.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        widgets::label(ui, &trf("Delete the folder {name}?", &[("name", &name)]), t.text);
        if empty {
            widgets::label(ui, tr("It is empty."), t.text_secondary);
        } else {
            widgets::label(ui, &trf("It holds these. They move to {folder}, and no file is deleted.", &[("folder", &above)]), t.text_secondary);
            let names: Vec<(bool, &String)> = folders.iter().map(|n| (true, n)).chain(files.iter().map(|n| (false, n))).collect();
            for (is_folder, n) in names.iter().take(LISTED) {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    if *is_folder {
                        glyph(ui.painter(), r, t.icon_secondary);
                    } else {
                        icons::paint(ui.painter(), r, Icon::Page, t.icon_secondary);
                    }
                    ui.label(RichText::new(widgets::elide_font(ui, n, 340.0, regular(12.0))).font(regular(12.0)).color(t.text));
                });
            }
            if names.len() > LISTED {
                widgets::label(ui, &trf("and {n} more", &[("n", &(names.len() - LISTED))]), t.text_secondary);
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let resp = widgets::button(ui, tr("Cancel"), false, true);
            if focus {
                resp.request_focus();
            }
            cancel = resp.clicked();
            go = widgets::button(ui, if empty { tr("Delete") } else { tr("Move contents and delete") }, true, true).clicked();
        });
    });
    if go {
        let mut params = json!({"id": id});
        if !empty {
            params["contents"] = json!("move");
        }
        let command = if source == Source::Account { "account.folders.delete" } else { "folders.delete" };
        if current(app, source).as_deref() == Some(id.as_str()) {
            self::open(app, source, parent);
        }
        run(app, ctx, source, command, params);
        return None;
    }
    (open && !cancel).then_some(Dialog::Delete { source, id })
}

/// The folders for `ui.inspect`: the folder shown of each tree and the dialog that is open.
pub fn inspect(app: &FigApp) -> Value {
    let dialog = app.ui.home_view.folders.dialog.as_ref().map(|d| match d {
        Dialog::Name { id: None, .. } => "new",
        Dialog::Name { .. } => "rename",
        Dialog::Move { .. } => "move",
        Dialog::Delete { .. } => "delete",
    });
    json!({"local": current(app, Source::Local), "account": current(app, Source::Account), "dialog": dialog})
}

/// Folder names for the search: every folder of `tree` whose name has `query` (lower case).
pub fn matching(tree: &Folders, query: &str, rank: &dyn Fn(&str) -> Option<u64>) -> Vec<Tile> {
    let mut parents: Vec<Option<String>> = vec![None];
    parents.extend(tree.folders.iter().map(|f| Some(f.id.clone())));
    let mut out: Vec<Tile> = parents.iter().flat_map(|p| tiles(tree, p.as_deref(), rank)).filter(|t| t.name.to_lowercase().contains(query)).collect();
    out.sort_by_key(|t| (t.name.to_lowercase(), t.id.clone()));
    out
}
