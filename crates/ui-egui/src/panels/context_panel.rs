//! The Context tab (RSB-115): every context entry of the file in one list that manages them (where
//! each one sits, Edit, placing, linking, export, delete; no text is edited in the list), and the
//! one editor that all of them share, in a pop-up ([`popup`]) or in a large enough card on the canvas
//! ([`card_editor`]). An entry is a Markdown note that sits only in the rail, free on a page,
//! or bound to a layer; an icon says which. Titles are optional ("Context 1" stands in), the text
//! is stored as Markdown. The text is edited in one field with two views of it: Formatted (the
//! Markdown source laid out with its formatting, edited in place, see [`crate::markdown_live`]) and
//! Markdown (the source as written). A formatting toolbar serves headings, lists, bold, italic,
//! links and code blocks in both.
//!
//! The panel changes nothing itself: every change is a `context.*` command (`context.add`,
//! `context.edit`, `context.place`, `context.bind`, `context.unbind`, `context.toRail`,
//! `context.show`, `context.remove`, `context.export`), so a script, the CLI and an agent do what
//! the panel does. What is typed lives in a buffer and goes through `context.edit` when the field
//! loses the keyboard, after a pause, or before another command runs, so one burst of typing is one
//! undo step. The cards on the canvas are drawn by [`crate::context_cards`].

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Align, Color32, CornerRadius, Id, Key, Margin, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_doc::{ContextEntry, ContextSite, Document, MAX_CONTEXT_MARKDOWN, MAX_CONTEXT_TITLE, NodeId};
use serde_json::{Value, json};

use crate::a11y::{self, Tip};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{RADIUS_PANEL, Tokens, regular, semibold};
use crate::{FigApp, LeftTab, markdown, markdown_live, widgets};

const PAD: f32 = 16.0;
const ROW_H: f32 = 44.0;
/// How far the rows' wash and the buttons under the list keep from the panel's sides.
const LIST_INSET: f32 = 8.0;
/// The height the buttons for the selected entry take under the list, and the export button's.
const ACTIONS_H: f32 = 84.0;
/// The height of the button that hides or shows all context on the canvas, with the gap above it.
const VISIBILITY_H: f32 = 36.0;
const EXPORT_H: f32 = 52.0;
/// Typing that has not been sent to the document for this long (seconds) is sent.
const IDLE_SECS: f64 = 0.8;
/// The editor field of the design (page 15): its corner radius, the toolbar's height, the status
/// line's, the text's inset, the least height of the field, and the size of a toolbar button.
const FIELD_RADIUS: u8 = 20;
const TOOLBAR_H: f32 = 44.0;
const STATUS_H: f32 = 28.0;
const TEXT_INSET: i8 = 12;
const TOOL: f32 = 28.0;
/// The mode switch above the field, with the gap under it.
const MODE_H: f32 = 34.0;
/// The pop-up of the design (`Context/Editor`): its size where the window has room, and its inset.
const POPUP: egui::Vec2 = vec2(720.0, 526.0);
const POPUP_PAD: i8 = 24;
/// A card this large has room for the editor itself; a smaller one opens the pop-up.
pub const INLINE_EDIT_MIN: egui::Vec2 = vec2(560.0, 320.0);
/// The height of a pill button ([`pill`]).
pub const PILL_H: f32 = 28.0;

/// Which field of the editor takes the keyboard on the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Title,
    Text,
}

/// Where the one editor is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Popup,
    Card,
}

/// The editor that is open.
#[derive(Clone, Copy, Debug)]
pub struct Editing {
    /// The file the entry is in.
    uid: u64,
    pub id: u64,
    pub host: Host,
    /// Opened from the entry's card: closing gives the keyboard back to it, else to the list row.
    from_card: bool,
}

/// What is typed into the editor and not yet in the document.
#[derive(Clone, Debug)]
struct Buffer {
    id: u64,
    title: String,
    text: String,
    dirty: bool,
    /// When it was last typed into (seconds, the egui clock).
    last_edit: f64,
}

/// A card being dragged on the canvas.
#[derive(Clone, Copy, Debug)]
pub struct CardDrag {
    pub id: u64,
    /// The pointer's offset from the card's top-left corner (screen).
    pub grab: egui::Vec2,
    pub from: egui::Pos2,
    /// Where the card's top-left corner is now (screen).
    pub at: egui::Pos2,
    pub moved: bool,
}

/// A card being resized on the canvas.
#[derive(Clone, Copy, Debug)]
pub struct CardResize {
    pub id: u64,
    /// Where the press began (screen).
    pub from: egui::Pos2,
    /// The card's size then, and now (screen points).
    pub start: egui::Vec2,
    pub size: egui::Vec2,
    /// Which of width and height the handle changes (1 or 0).
    pub axes: egui::Vec2,
}

/// A connector being dragged on the canvas, from a card to the layer it will be linked to.
#[derive(Clone, Copy, Debug)]
pub struct LinkDrag {
    pub id: u64,
    /// The linked layer whose end is dragged to another; `None` for a new link.
    pub replace: Option<NodeId>,
    /// Where the connector starts (screen).
    pub from: egui::Pos2,
}

/// What a copy of the file keeps of its context entries (the Save a copy dialog).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    /// A `.figcraft` copy with everything, the entries included.
    Native,
    /// A `.figcraft` copy for apps that do not know context entries: none of them in it.
    Compat,
    /// A `.fig` copy (experimental): the format has no place for them.
    Fig,
}

/// The Context tab's state (and the cards').
#[derive(Default)]
pub struct ContextUi {
    /// The entry selected in the list, in the file with this uid.
    selected: Option<(u64, u64)>,
    pub editing: Option<Editing>,
    /// The pass in which a card last drew the editor: the pop-up waits for the next one, so the
    /// text field is never drawn twice.
    card_pass: Option<u64>,
    buf: Option<Buffer>,
    pub query: String,
    /// The editor shows the Markdown source. Off: the formatted view, which is edited in place;
    /// both show the one text, so the cursor, the selection and the undo history carry over.
    pub markdown: bool,
    pub focus: Option<Focus>,
    /// Scroll the list to this entry once.
    scroll_to: Option<u64>,
    /// The card that was just jumped to (its id and the time), drawn with an accent outline.
    pub flash: Option<(u64, f64)>,
    /// The card whose header takes the keyboard once it is drawn: Show on canvas from the keyboard
    /// leaves the keyboard on the card, where the arrows move it and Enter opens it.
    pub card_focus: Option<u64>,
    /// The row the keyboard goes back to once the pop-up is gone.
    row_focus: Option<u64>,
    pub drag: Option<CardDrag>,
    pub resize: Option<CardResize>,
    pub link: Option<LinkDrag>,
    /// The Save a copy dialog: which kind of copy is picked while it is open.
    pub copy: Option<CopyKind>,
    /// A copy that leaves the entries out also writes each text as a `.md` file beside it.
    pub markdown_copy: bool,
}

impl ContextUi {
    /// The selected entry.
    pub fn selected(&self, uid: u64) -> Option<u64> {
        self.selected.filter(|(u, _)| *u == uid).map(|(_, id)| id)
    }

    /// The editor is open as a pop-up (a dialog: it has the keyboard and blocks the rest).
    pub fn popup_open(&self) -> bool {
        self.editing.is_some_and(|e| e.host == Host::Popup)
    }

    /// A card is being dragged.
    pub fn dragging(&self) -> bool {
        self.drag.is_some_and(|d| d.moved)
    }
}

/// The UI state as JSON (`ui.inspect`).
pub fn inspect(app: &FigApp) -> Value {
    let uid = app.session.ds().map_or(0, |d| d.uid);
    let c = &app.ui.context;
    json!({
        "selected": c.selected(uid),
        "editor": c.editing.map(|e| match e.host {
            Host::Popup => "popup",
            Host::Card => "card",
        }),
        "query": c.query,
        "mode": if c.markdown { "markdown" } else { "formatted" },
        "pending": c.buf.as_ref().is_some_and(|b| b.dirty),
        "text": c.buf.as_ref().map(|b| b.text.clone()),
        "title": c.buf.as_ref().map(|b| b.title.clone()),
    })
}

// ---------------------------------------------------------------------------------------------
// What an entry is called and where it sits.

/// The name an entry shows: its title, else "Context N" with N its running number among the
/// entries without a title.
pub fn name(doc: &Document, e: &ContextEntry) -> String {
    match e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.to_string(),
        None => trf("Context {n}", &[("n", &doc.context_untitled_number(e.id).unwrap_or(1))]),
    }
}

fn node_name(doc: &Document, id: NodeId) -> String {
    doc.node(id).map(|n| n.name.clone()).unwrap_or_default()
}

/// The icon of an entry's state.
pub fn state_icon(site: ContextSite) -> Icon {
    match site {
        ContextSite::Rail => Icon::ContextNote,
        ContextSite::Canvas { .. } => Icon::ContextCard,
        ContextSite::Layer { .. } => Icon::ContextBound,
    }
}

/// What the state icon says (its tooltip, and what a screen reader reads as the state).
pub fn state_text(doc: &Document, e: &ContextEntry) -> String {
    match doc.context_site(e) {
        ContextSite::Rail if doc.context_orphaned(e) => {
            tr("Only in the rail: its page or layer was deleted. Undoing the delete brings the card back").to_string()
        }
        ContextSite::Rail => tr("Only in the rail: context for the whole document").to_string(),
        ContextSite::Canvas { page, .. } => trf("Free card on the page {page}", &[("page", &node_name(doc, page))]),
        ContextSite::Layer { target, page, .. } => {
            let (layer, page) = (node_name(doc, target), node_name(doc, page));
            match doc.context_links(e).len().saturating_sub(1) {
                0 => trf("Linked to {layer} on the page {page}: the card follows it", &[("layer", &layer), ("page", &page)]),
                n => trf(
                    "Linked to {layer} and {n} more, on the page {page}: the card follows {layer}",
                    &[("layer", &layer), ("n", &n), ("page", &page)],
                ),
            }
        }
    }
}

/// Where an entry is kept, in a few words (under its title).
pub fn place_text(doc: &Document, e: &ContextEntry, page: Option<NodeId>) -> String {
    match doc.context_site(e) {
        ContextSite::Rail => tr("Context document").to_string(),
        ContextSite::Canvas { page: p, .. } if Some(p) == page => tr("On this page").to_string(),
        ContextSite::Canvas { page: p, .. } => trf("On the page {page}", &[("page", &node_name(doc, p))]),
        ContextSite::Layer { target, .. } => match doc.context_links(e).len().saturating_sub(1) {
            0 => trf("Follows {layer}", &[("layer", &node_name(doc, target))]),
            n => trf("Follows {layer} and {n} more", &[("layer", &node_name(doc, target)), ("n", &n)]),
        },
    }
}

/// The first line of the text without its Markdown marks, cut short.
fn preview_line(markdown: &str) -> String {
    let line = markdown.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line: String = line.chars().take(200).collect();
    markdown::plain(&line).replace('\n', " ")
}

/// One list row.
struct Row {
    id: u64,
    name: String,
    /// Where the entry sits, under its name.
    place: String,
    /// The start of its text, on hover: tells entries with alike names apart.
    preview: String,
    site: ContextSite,
    state: String,
    /// The linked layers that exist, with their names.
    links: Vec<(NodeId, String)>,
}

fn rows(app: &FigApp, query: &str) -> Vec<Row> {
    let Ok(ds) = app.session.ds() else { return Vec::new() };
    let doc = &ds.doc;
    let q = query.trim().to_lowercase();
    doc.context
        .iter()
        .map(|e| (e, name(doc, e)))
        .filter(|(e, n)| q.is_empty() || n.to_lowercase().contains(&q) || e.markdown.to_lowercase().contains(&q))
        .map(|(e, n)| Row {
            id: e.id,
            name: n,
            place: place_text(doc, e, Some(ds.page)),
            preview: preview_line(&e.markdown),
            site: doc.context_site(e),
            state: state_text(doc, e),
            links: doc.context_links(e).into_iter().map(|(t, _)| (t, node_name(doc, t))).collect(),
        })
        .collect()
}

/// The first selected layer that is not a page: what a new entry can be bound to.
pub fn selected_layer(app: &FigApp) -> Option<NodeId> {
    let doc = app.session.doc().ok()?;
    app.session.selection().into_iter().find(|id| doc.node(*id).is_some_and(|n| !n.is_page()))
}

fn current_uid(app: &FigApp) -> u64 {
    app.session.ds().map_or(0, |d| d.uid)
}

// ---------------------------------------------------------------------------------------------
// The buffer and the commands behind the panel.

/// Send what was typed to the document (`context.edit`; nothing when it equals what is there).
fn commit(app: &mut FigApp, buf: &mut Buffer) {
    if !buf.dirty {
        return;
    }
    buf.dirty = false;
    let Some(e) = app.session.doc().ok().and_then(|d| d.context_entry(buf.id)).cloned() else { return };
    let mut p = json!({"id": buf.id});
    let title = buf.title.trim();
    if e.title.as_deref().unwrap_or("") != title {
        p["title"] = json!(title);
    }
    if e.markdown != buf.text.replace("\r\n", "\n") {
        p["markdown"] = json!(buf.text);
    }
    if p.as_object().is_some_and(|o| o.len() > 1) {
        app.run("context.edit", p);
    }
}

/// Show what another hand changed (undo, an agent, a peer) while nothing typed is waiting.
fn refresh(buf: &mut Buffer, entry: &ContextEntry) {
    if buf.dirty {
        return;
    }
    // The document keeps a trimmed title: a trailing space just typed is not "another hand".
    if buf.title.trim() != entry.title.as_deref().unwrap_or("") {
        buf.title = entry.title.clone().unwrap_or_default();
    }
    if buf.text != entry.markdown {
        buf.text = entry.markdown.clone();
    }
}

/// Send pending typing now (before another command, a switch of entry, or leaving the file).
///
/// [`FigApp::run`] and the control channel's `engine.execute` call it first, so a save, an undo or a
/// script's command sees the typing. Typing that belongs to another file than the front one stays.
pub fn flush(app: &mut FigApp) {
    if app.ui.context.editing.is_none_or(|e| e.uid != current_uid(app)) {
        return;
    }
    if let Some(mut buf) = app.ui.context.buf.take() {
        commit(app, &mut buf);
        app.ui.context.buf = Some(buf);
    }
}

fn entry_name(app: &FigApp, id: u64) -> String {
    app.session.doc().ok().and_then(|d| d.context_entry(id).map(|e| name(d, e))).unwrap_or_default()
}

/// Select entry `id` in the list; an editor open on another one closes.
pub fn select(app: &mut FigApp, id: Option<u64>) {
    flush(app);
    let uid = current_uid(app);
    app.ui.context.selected = id.map(|i| (uid, i));
    if app.ui.context.editing.is_some_and(|e| Some(e.id) != id) {
        app.ui.context.editing = None;
        app.ui.context.buf = None;
    }
}

/// Open the editor on entry `id` in `host`, with the keyboard in its text. What was typed, the
/// cursor, the selection and the text's undo history are those of the entry, whichever the host.
pub fn edit(app: &mut FigApp, id: u64, host: Host, from_card: bool) {
    select(app, Some(id));
    app.ui.context.editing = Some(Editing { uid: current_uid(app), id, host, from_card });
    app.ui.context.focus = Some(Focus::Text);
}

/// Send what was typed, close the editor and give the keyboard back to the card or row it came from.
pub fn close_editor(app: &mut FigApp, ctx: &egui::Context) {
    flush(app);
    app.ui.context.buf = None;
    app.ui.context.focus = None;
    let Some(e) = app.ui.context.editing.take() else { return };
    if e.from_card {
        app.ui.context.card_focus = Some(e.id);
    } else {
        app.ui.context.row_focus = Some(e.id);
    }
    ctx.request_repaint();
}

/// Show the Context tab with entry `id` selected and its editor open in the pop-up.
pub fn open_editor(app: &mut FigApp, id: u64) {
    app.ui.left_tab = LeftTab::Context;
    app.ui.open_left_panel();
    app.ui.versions = Default::default();
    edit(app, id, Host::Popup, false);
    app.ui.context.scroll_to = Some(id);
}

/// Whether the cards are on the canvas (`view.contextOnCanvas`).
pub fn cards_shown(app: &FigApp) -> bool {
    app.session.ds().is_ok_and(|d| d.view.context_cards)
}

/// Bring the cards back before something that leads to one.
fn show_cards(app: &mut FigApp) {
    if !cards_shown(app) {
        app.run("view.contextOnCanvas", json!({"on": true}));
    }
}

/// A new document on the canvas: a free card at the page point `at`, large enough to be written in
/// there, or (with `target`) an annotation beside the layer and linked to it.
pub fn add_on_canvas(app: &mut FigApp, at: Option<(f64, f64)>, target: Option<NodeId>) {
    flush(app);
    let params = match (target, at) {
        (Some(t), _) => json!({"target": t}),
        (None, at) => {
            let (x, y) = at.or_else(|| app.session.ds().ok().map(|d| (d.view.cx, d.view.cy))).unwrap_or_default();
            json!({"x": x, "y": y, "width": INLINE_EDIT_MIN.x, "height": INLINE_EDIT_MIN.y})
        }
    };
    let Some(r) = app.run("context.add", params) else { return };
    let Some(id) = r["id"].as_u64() else { return };
    show_cards(app);
    edit(app, id, if target.is_some() { Host::Popup } else { Host::Card }, true);
    let n = entry_name(app, id);
    app.toast(trf("Added {name}", &[("name", &n)]));
}

/// Add an entry (in the rail, or bound to `target`) and open it in the editor.
pub fn add(app: &mut FigApp, target: Option<NodeId>) {
    flush(app);
    let params = match target {
        Some(t) => json!({"target": t}),
        None => json!({}),
    };
    let Some(r) = app.run("context.add", params) else { return };
    let Some(id) = r["id"].as_u64() else { return };
    if target.is_some() {
        show_cards(app);
    }
    open_editor(app, id);
    let n = entry_name(app, id);
    app.toast(trf("Added {name}", &[("name", &n)]));
}

/// Jump to the card of entry `id`: the page it is on, the card in view (`context.show`).
pub fn show_on_canvas(app: &mut FigApp, ctx: &egui::Context, id: u64) {
    flush(app);
    let n = entry_name(app, id);
    let Some(r) = app.run("context.show", json!({"id": id})) else { return };
    show_cards(app);
    app.ui.context.flash = Some((id, ctx.input(|i| i.time)));
    app.ui.context.card_focus = Some(id);
    ctx.request_repaint();
    if app.ui.narrow {
        // The panel covers the canvas on a narrow window: get out of the way.
        app.ui.close_left_panel();
    }
    let page = r["pageName"].as_str().unwrap_or_default().to_string();
    app.toast(trf("Showing {name} on the page {page}", &[("name", &n), ("page", &page)]));
}

/// Idle work, once a frame: send typing after a pause, close the editor of an entry that is gone,
/// and keep the flash of a jumped-to card going.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let uid = current_uid(app);
    if app.ui.context.editing.is_some_and(|e| e.uid != uid) {
        // Another file came to the front: what was typed belongs to the one before.
        app.ui.context.editing = None;
        app.ui.context.buf = None;
    }
    if let Some(mut buf) = app.ui.context.buf.take() {
        if buf.dirty {
            if now - buf.last_edit > IDLE_SECS {
                commit(app, &mut buf);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(IDLE_SECS));
            }
        }
        app.ui.context.buf = Some(buf);
    }
    if let Some(e) = app.ui.context.editing
        && app.session.doc().is_ok_and(|d| d.context_entry(e.id).is_none())
    {
        app.ui.context.editing = None;
        app.ui.context.buf = None;
        app.ui.context.selected = None;
    }
    if let Some((_, since)) = app.ui.context.flash {
        if now - since > FLASH_SECS {
            app.ui.context.flash = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

/// How long a jumped-to card is outlined (seconds).
pub const FLASH_SECS: f64 = 1.8;

// ---------------------------------------------------------------------------------------------
// The tab.

/// Draw the tab's content, under the panel's header.
pub fn show(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let uid = current_uid(app);
    let w = ui.available_width();
    ui.add_space(8.0);
    let layer = selected_layer(app);
    let mut query = std::mem::take(&mut app.ui.context.query);
    let (mut add_plain, mut add_bound) = (false, false);
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.spacing_mut().item_spacing.x = 4.0;
        let field_w = (w - PAD * 2.0 - 2.0 * (24.0 + 4.0)).max(60.0);
        let (field, _) = ui.allocate_exact_size(vec2(field_w, 28.0), Sense::hover());
        let r = widgets::search_box(ui, field, Id::unique("context_search"), &mut query, tr("Search context"));
        a11y::text(&r, tr("Search context"), &query);
        if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            query.clear();
        }
        add_plain = icons::button(ui, Icon::Plus, 24.0, false, tr("Add context entry")).clicked();
        ui.add_enabled_ui(layer.is_some(), |ui| {
            add_bound = icons::button(ui, Icon::ContextBound, 24.0, false, tr("Add a context entry linked to the selected layer")).clicked();
        });
    });
    app.ui.context.query = query;
    ui.add_space(4.0);
    widgets::separator(ui);
    ui.add_space(4.0);

    let rows = rows(app, &app.ui.context.query.clone());
    let total = app.session.doc().map_or(0, |d| d.context.len());
    let selected = app.ui.context.selected(uid);
    let picked = rows.iter().find(|r| selected == Some(r.id));
    let export = total > 0 && !app.services.downloads();
    let layer_name = layer.and_then(|l| app.session.doc().ok().map(|d| node_name(d, l)));
    let ids: Vec<Id> = rows.iter().map(|r| row_id(r.id)).collect();
    let mut toggle: Option<u64> = None;
    let mut managed: Option<(&Row, Manage)> = None;
    let mut jump: Option<u64> = None;
    let mut place: Option<&Row> = None;
    let mut open: Option<u64> = None;
    // egui takes the keyboard from everything below a modal, and the pop-up still counts as one in
    // the pass after it closed: the row gets it in the first pass without.
    let back = app.ui.context.row_focus.filter(|_| ctx.memory(|m| m.top_modal_layer()).is_none());
    if back.is_some() {
        app.ui.context.row_focus = None;
    } else if app.ui.context.row_focus.is_some() {
        ctx.request_repaint();
    }
    // The list scrolls above what acts on the selection, which stays in reach however long it is.
    let shown = cards_shown(app);
    let visibility = total > 0 || !shown;
    let footer = if picked.is_some() { ACTIONS_H } else { 0.0 } + if export { EXPORT_H } else { 0.0 } + if visibility { VISIBILITY_H } else { 0.0 };
    let list_h = (ui.available_height() - footer).max(ROW_H);
    egui::ScrollArea::vertical().id_salt("context-list").auto_shrink([false, true]).max_height(list_h).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if total == 0 {
            add_plain |= empty_list(ui, &t);
        } else if rows.is_empty() {
            widgets::note(ui, tr("No context entry matches the search."), t.text_secondary);
        }
        for (i, row) in rows.iter().enumerate() {
            let (resp, more) = list_row(ui, &t, row, selected == Some(row.id), &ids, i);
            if app.ui.context.scroll_to == Some(row.id) {
                resp.scroll_to_me(None);
                app.ui.context.scroll_to = None;
            }
            if back == Some(row.id) {
                resp.request_focus();
            }
            if resp.clicked() {
                toggle = Some(row.id);
            }
            if let Some(act) = manage_menu(&more, row, layer_name.as_deref(), app.services.downloads()) {
                managed = Some((row, act));
            }
        }
    });
    if let Some(row) = picked {
        ui.add_space(8.0);
        let edit_button = wide_pill(ui, tr("Edit"), lit(&t));
        a11y::describe(&edit_button, &row.name);
        if edit_button.clicked() {
            open = Some(row.id);
        }
        ui.add_space(4.0);
        let on_canvas = !matches!(row.site, ContextSite::Rail);
        let (label, tip) = if on_canvas {
            (tr("Show on canvas"), tr("Go to the page of the card and bring it into view"))
        } else {
            (tr("Place on canvas"), tr("Put the entry on the page as a free card"))
        };
        let canvas_button = wide_pill(ui, label, Color32::TRANSPARENT);
        a11y::describe(&canvas_button, &row.name);
        if canvas_button.on_hover_text(tip).clicked() {
            if on_canvas {
                jump = Some(row.id);
            } else {
                place = Some(row);
            }
        }
    }
    if visibility {
        ui.add_space(8.0);
        let label = if shown { tr("Hide context") } else { tr("Show context") };
        let toggle = wide_pill(ui, label, Color32::TRANSPARENT);
        if toggle.on_hover_text(tr("Show or hide every context card, annotation and link on the canvas; the documents stay")).clicked() {
            app.run("view.contextOnCanvas", json!({"on": !shown}));
        }
    }
    if export {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(LIST_INSET);
            let label = if rows.len() == total { tr("Export as Markdown…") } else { tr("Export these as Markdown…") };
            if widgets::button(ui, label, false, !rows.is_empty()).on_hover_text(tr("Write each text as a .md file into a folder")).clicked() {
                export_markdown(app, rows.iter().map(|r| r.id).collect(), rows.len() == total);
            }
        });
    }

    if add_plain {
        add(app, None);
    } else if add_bound {
        add(app, layer);
    }
    if let Some(id) = toggle {
        let now = (selected != Some(id)).then_some(id);
        select(app, now);
        // The buttons that appear under the list must not cover the row just picked.
        app.ui.context.scroll_to = now;
        ctx.request_repaint();
    }
    if let Some(id) = jump {
        show_on_canvas(app, &ctx, id);
    }
    if let Some(row) = place {
        if run_entry(app, "context.place", json!({"id": row.id}), trf("{name} is now a free card on the canvas", &[("name", &row.name)])) {
            show_cards(app);
        }
    }
    if let Some(id) = open {
        edit(app, id, Host::Popup, false);
    }
    if let Some((row, act)) = managed {
        manage(app, &ctx, row, act, layer, layer_name.as_deref().unwrap_or_default());
    }
}

/// The list of a file without entries: what they are for, and the way to the first one. Returns
/// whether that was asked for.
fn empty_list(ui: &mut Ui, t: &Tokens) -> bool {
    let mut add = false;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 8)).show(ui, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(tr("No context documents yet")).font(semibold(13.0)).color(t.text)).wrap());
        ui.add_space(4.0);
        let text = tr("Create a document to record rules and notes about the design. It is Markdown that travels with the file.");
        ui.add(egui::Label::new(egui::RichText::new(text).font(regular(12.0)).color(t.text_secondary)).wrap());
        ui.add_space(8.0);
        add = pill(ui, tr("Create document"), t.selected_row).clicked();
    });
    add
}

fn row_id(id: u64) -> Id {
    Id::unique(("context-row", id))
}

/// Write the texts of `ids` as `.md` files into a folder the user picks.
pub fn export_markdown(app: &mut FigApp, ids: Vec<u64>, all: bool) {
    app.pick_folder(tr("Export context as Markdown"), move |app, dir| {
        let params = if all { json!({"dir": dir.to_string_lossy()}) } else { json!({"dir": dir.to_string_lossy(), "ids": ids}) };
        if let Some(r) = app.run("context.export", params) {
            let n = r["files"].as_array().map_or(0, Vec::len);
            app.toast(trn("Wrote {n} Markdown files to {dir}", n, &[("dir", &dir.to_string_lossy())]));
        }
    });
}

/// One entry of the list: its state icon (with the state as a tooltip), its name, where it sits and
/// the button of its menu ([`manage_menu`]), drawn on the row the pointer, the keyboard or the
/// selection is on. Up and Down move between rows, Enter selects a row. Returns the row and the
/// menu button.
fn list_row(ui: &mut Ui, t: &Tokens, row: &Row, open: bool, ids: &[Id], index: usize) -> (egui::Response, egui::Response) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let resp = ui.interact(rect, ids[index], Sense::click());
    // An inset, rounded wash, not a block over the whole row.
    let wash = rect.shrink2(vec2(LIST_INSET, 2.0));
    crate::anim::state_wash(ui, &resp, open, wash, CornerRadius::same(crate::theme::RADIUS_CONTROL), lit(t), t.hover);
    let icon = Rect::from_center_size(pos2(rect.min.x + PAD + 8.0, rect.center().y), vec2(16.0, 16.0));
    icons::paint(ui.painter(), icon, state_icon(row.site), if open { t.accent_text } else { t.icon });
    ui.interact(icon.expand(4.0), ids[index].with("state"), Sense::hover()).on_hover_text(row.state.as_str());
    let x = rect.min.x + PAD + 28.0;
    let button = Rect::from_center_size(pos2(wash.max.x - 16.0, rect.center().y), vec2(24.0, 24.0));
    let room = (button.min.x - 4.0 - x).max(20.0);
    let shown = widgets::elide_font(ui, &row.name, room, semibold(12.0));
    ui.painter().text(pos2(x, rect.min.y + 15.0), egui::Align2::LEFT_CENTER, shown, semibold(12.0), t.text);
    let shown = widgets::elide_font(ui, &row.place, room, regular(11.0));
    ui.painter().text(pos2(x, rect.min.y + 31.0), egui::Align2::LEFT_CENTER, shown, regular(11.0), t.text_secondary);
    a11y::list_item(&resp, &row.name, open);
    a11y::describe(&resp, &format!("{}. {}", row.place, row.state));
    a11y::ring_around(ui, rect, &resp);
    // Up and Down move the keyboard between the rows.
    if resp.has_focus() {
        let step = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) as isize
            - ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) as isize;
        if let Some(next) = index.checked_add_signed(step).and_then(|n| ids.get(n)).filter(|_| step != 0) {
            ui.memory_mut(|m| m.request_focus(*next));
        }
    }
    let more = ui.interact(button, ids[index].with("more"), Sense::click());
    let pointed = ui.rect_contains_pointer(rect);
    if open || pointed || resp.has_focus() || more.has_focus() || a11y::menu_open(&more) {
        crate::anim::wash(ui, &more, button, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        icons::paint(ui.painter(), widgets::icon_glyph_rect(button), Icon::Dots, t.icon);
    }
    let label = trf("Manage {name}", &[("name", &row.name)]);
    a11y::menu_button(&more, &label, a11y::menu_open(&more));
    a11y::ring_around(ui, button, &more);
    let resp = if row.preview.is_empty() { resp } else { resp.on_hover_text(row.preview.as_str()) };
    (resp, more.on_hover_text(label))
}

/// The fill of the picked row and of Edit under the list. The light theme's `selected_row` is lost
/// on a panel lying over a dark page, as `hover` is on the rail.
fn lit(t: &Tokens) -> Color32 {
    if t.dark { t.selected_row } else { t.rail_hover }
}

/// What a row's menu does.
#[derive(Clone, Copy)]
enum Manage {
    Link,
    /// Unlink one layer, or all of them.
    Unlink(Option<NodeId>),
    Goto(NodeId),
    ToRail,
    Export,
    Delete,
}

/// The menu of one entry: link or unlink, take the card off the canvas, export the text, and,
/// apart from those, delete.
fn manage_menu(anchor: &egui::Response, row: &Row, layer: Option<&str>, downloads: bool) -> Option<Manage> {
    let mut picked = None;
    let bound = matches!(row.site, ContextSite::Layer { .. });
    crate::right::menu_popup(anchor).show(|ui| {
        let mut item = |ui: &mut Ui, label: &str, act: Manage| {
            if crate::right::menu_item(ui, label, "") {
                picked = Some(act);
                ui.close();
            }
        };
        ui.add_enabled_ui(layer.is_some(), |ui| {
            item(ui, if bound { tr("Link to selection") } else { tr("Link to layer") }, Manage::Link);
        });
        for (target, name) in &row.links {
            item(ui, &trf("Go to {layer}", &[("layer", name)]), Manage::Goto(*target));
        }
        if row.links.len() > 1 {
            for (target, name) in &row.links {
                item(ui, &trf("Unlink {layer}", &[("layer", name)]), Manage::Unlink(Some(*target)));
            }
        }
        if bound {
            item(ui, if row.links.len() > 1 { tr("Unlink all") } else { tr("Unlink") }, Manage::Unlink(None));
        }
        if !matches!(row.site, ContextSite::Rail) {
            item(ui, tr("Remove from canvas"), Manage::ToRail);
        }
        // The browser build has no folder to write into.
        if !downloads {
            item(ui, tr("Export as Markdown…"), Manage::Export);
        }
        ui.separator();
        item(ui, tr("Delete"), Manage::Delete);
    });
    picked
}

/// Run a command on an entry and say what it did.
fn run_entry(app: &mut FigApp, cmd: &str, params: Value, done: String) -> bool {
    let ran = app.run(cmd, params).is_some();
    if ran {
        app.toast(done);
    }
    ran
}

fn manage(app: &mut FigApp, ctx: &egui::Context, row: &Row, act: Manage, layer: Option<NodeId>, layer_name: &str) {
    let id = row.id;
    let n: &str = &row.name;
    match act {
        Manage::Link => {
            if let Some(l) = layer {
                // A further link; the first one places the card.
                let linked = !row.links.is_empty();
                if run_entry(
                    app,
                    "context.bind",
                    json!({"id": id, "target": l, "add": linked}),
                    trf("{name} is now linked to {layer}", &[("name", &n), ("layer", &layer_name)]),
                ) {
                    show_cards(app);
                }
            }
        }
        Manage::Unlink(target) => {
            let mut params = json!({"id": id});
            if let Some(target) = target {
                params["target"] = json!(target);
            }
            run_entry(app, "context.unbind", params, trf("{name} is no longer linked and stays on the canvas", &[("name", &n)]));
        }
        Manage::Goto(target) => {
            // The card's page first, then the layer itself.
            show_on_canvas(app, ctx, id);
            app.run("select.set", json!({"ids": [target]}));
            app.run("view.zoomSelection", json!({}));
        }
        Manage::ToRail => {
            run_entry(app, "context.toRail", json!({"id": id}), trf("{name} is no longer on the canvas", &[("name", &n)]));
        }
        Manage::Export => export_markdown(app, vec![id], false),
        Manage::Delete => {
            if run_entry(app, "context.remove", json!({"id": id}), trf("Deleted {name}", &[("name", &n)]))
                && app.ui.context.selected(current_uid(app)) == Some(id)
            {
                app.ui.context.selected = None;
            }
        }
    }
}

/// What a toolbar button does to the text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Heading,
    Bold,
    Italic,
    Link,
    Code,
    CodeBlock,
    Bullets,
    Numbers,
}

impl Format {
    const ALL: [Format; 8] =
        [Format::Heading, Format::Bold, Format::Italic, Format::Link, Format::Code, Format::CodeBlock, Format::Bullets, Format::Numbers];

    fn glyph(self) -> &'static str {
        match self {
            Format::Heading => "H",
            Format::Bold => "B",
            Format::Italic => "I",
            Format::Link => "@",
            Format::Code => "`",
            Format::CodeBlock => "{ }",
            Format::Bullets => "•",
            Format::Numbers => "1.",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Format::Heading => tr("Heading  ⌘⌥H"),
            Format::Bold => tr("Bold  ⌘B"),
            Format::Italic => tr("Italic  ⌘I"),
            Format::Link => tr("Link  ⌘K"),
            Format::Code => tr("Code"),
            Format::CodeBlock => tr("Code block"),
            Format::Bullets => tr("Bulleted list"),
            Format::Numbers => tr("Numbered list"),
        }
    }

    /// Whether the text at the selection has this format (the button reads as pressed).
    fn pressed(self, a: &markdown_live::Active) -> bool {
        match self {
            Format::Heading => a.heading > 0,
            Format::Bold => a.bold,
            Format::Italic => a.italic,
            Format::Link => a.link,
            Format::Code => a.code,
            Format::CodeBlock => false,
            Format::Bullets => a.bullets,
            Format::Numbers => a.numbers,
        }
    }

    /// The edit this makes to `text` with the selection `from..to`.
    fn apply(self, text: &str, from: usize, to: usize) -> markdown::Edit {
        match self {
            Format::Heading => {
                // H cycles: plain, #, ##, ###, plain.
                let level = markdown::heading_level(text, from);
                if level >= 3 { markdown::heading(text, from, to, 3) } else { markdown::heading(text, from, to, level + 1) }
            }
            Format::Bold => markdown::wrap(text, from, to, "**", "**"),
            Format::Italic => markdown::wrap(text, from, to, "*", "*"),
            Format::Link => markdown::link(text, from, to),
            Format::Code => markdown::wrap(text, from, to, "`", "`"),
            Format::CodeBlock => markdown::code_block(text, from, to),
            Format::Bullets => markdown::list(text, from, to, false),
            Format::Numbers => markdown::list(text, from, to, true),
        }
    }
}

fn text_id(id: u64) -> Id {
    Id::unique(("context-text", id))
}

/// One toolbar button in `r` (28 pt, R8): a glyph in the theme's font, named by its tip for screen
/// readers, and pressed (a filled, outlined shape, not only a colour) while the format is on.
fn tool_button(ui: &mut Ui, t: &Tokens, r: Rect, index: usize, f: Format, on: bool) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("context-format", index)), Sense::click());
    if on {
        ui.painter().rect_filled(r, CornerRadius::same(8), t.selected_row);
        ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
    } else {
        crate::anim::wash(ui, &resp, r, CornerRadius::same(8), t.hover);
    }
    let font = match f {
        Format::Bold | Format::Heading => semibold(13.0),
        Format::Code | Format::CodeBlock => egui::FontId::monospace(12.0),
        _ => regular(13.0),
    };
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, f.glyph(), font, t.text);
    let resp = resp.tip(f.tip());
    a11y::toggle(&resp, f.tip(), on);
    a11y::ring_around(ui, r, &resp);
    resp
}

/// The toolbar in `bar`: as many buttons as fit, the rest in a "More" menu. Returns the one used.
fn toolbar(ui: &mut Ui, t: &Tokens, bar: Rect, active: &markdown_live::Active) -> Option<Format> {
    const SIDE: f32 = 6.0;
    let mut picked = None;
    let all = Format::ALL.len();
    let fit = ((bar.width() - SIDE * 2.0) / TOOL).floor() as usize;
    let direct = if fit >= all { all } else { fit.saturating_sub(1).max(1) };
    let y = bar.center().y - TOOL / 2.0;
    let mut x = bar.min.x + SIDE;
    for (i, f) in Format::ALL.iter().take(direct).enumerate() {
        let r = Rect::from_min_size(pos2(x, y), vec2(TOOL, TOOL));
        if tool_button(ui, t, r, i, *f, f.pressed(active)).clicked() {
            picked = Some(*f);
        }
        x += TOOL;
    }
    if direct < all {
        let r = Rect::from_min_size(pos2(x, y), vec2(TOOL, TOOL));
        let resp = ui.interact(r, ui.scope_id().with("context-format-more"), Sense::click());
        crate::anim::wash(ui, &resp, r, CornerRadius::same(8), t.hover);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "…", regular(13.0), t.text);
        a11y::menu_button(&resp, tr("More formatting"), a11y::menu_open(&resp));
        a11y::ring_around(ui, r, &resp);
        let resp = resp.on_hover_text(tr("More formatting"));
        crate::right::menu_popup(&resp).show(|ui| {
            for f in &Format::ALL[direct..] {
                let (name, key) = a11y::split_tip(f.tip());
                if crate::right::menu_item(ui, name, key.unwrap_or("")) {
                    picked = Some(*f);
                    ui.close();
                }
            }
        });
    }
    picked
}

/// How a run of the Markdown source is drawn in the formatted view: the styles it has, a mark of
/// the formatting not at all (a 1 pt transparent glyph: it keeps its place in the text, so cursor
/// and selection index the same characters as in the Markdown view), a quiet mark in the dim colour.
fn run_format(r: &markdown_live::Run, t: &Tokens) -> TextFormat {
    use crate::markdown_live::Mark;
    if r.mark == Mark::Hidden {
        return TextFormat { font_id: regular(1.0), color: Color32::TRANSPARENT, ..TextFormat::default() };
    }
    let s = r.style;
    // 18/24 for the main heading, 13/20 for the rest (a sub-heading is semi bold).
    let (size, line) = if s.heading == 1 { (18.0, 24.0) } else { (13.0, 20.0) };
    let font = if s.code || s.block_code {
        egui::FontId::monospace(size - 0.5)
    } else if s.bold || s.heading > 0 {
        semibold(size)
    } else {
        regular(size)
    };
    let color = match (r.mark, s.link) {
        (Mark::Dim, _) => t.text_tertiary,
        (_, true) => t.accent_text,
        _ => t.text,
    };
    let mut f = TextFormat { font_id: font, color, line_height: Some(line), italics: s.italic, ..TextFormat::default() };
    if s.link && r.mark == Mark::Text {
        f.underline = Stroke::new(1.0, color);
    }
    if s.code && r.mark == Mark::Text {
        f.background = t.hover;
    }
    f
}

/// The formatted view's layout of `src`; `caret` reveals the markup of the link it is in.
fn live_job(src: &str, caret: Option<usize>, t: &Tokens, wrap: f32) -> LayoutJob {
    if src.is_empty() {
        return LayoutJob::simple(String::new(), regular(13.0), t.text, wrap);
    }
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    for r in markdown_live::runs(src, caret) {
        job.append(&src[r.bytes.clone()], 0.0, run_format(&r, t));
    }
    job
}

/// The cursor of text field `id` as (primary, secondary) character indexes.
fn cursor_range(ctx: &egui::Context, id: Id) -> Option<(usize, usize)> {
    egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range()).map(|r| (r.primary.index.0, r.secondary.index.0))
}

/// Put `edit` into the buffer: its text (kept within the limit), the cursor where it says, and the
/// keyboard back in the text. Returns whether the text had to be cut.
fn put(ctx: &egui::Context, te_id: Id, buf: &mut Buffer, edit: markdown::Edit, now: f64) -> bool {
    buf.text = edit.text;
    let cut = clip_bytes(&mut buf.text, MAX_CONTEXT_MARKDOWN);
    buf.dirty = true;
    buf.last_edit = now;
    let end = buf.text.chars().count();
    let mut st = egui::TextEdit::load_state(ctx, te_id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(edit.from.min(end)), CCursor::new(edit.to.min(end)))));
    egui::TextEdit::store_state(ctx, te_id, st);
    ctx.memory_mut(|m| m.request_focus(te_id));
    cut
}

/// Keep `s` within `max` bytes, cut at a character.
fn clip_bytes(s: &mut String, max: usize) -> bool {
    if s.len() <= max {
        return false;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    true
}

/// The buffer of entry `id`, showing what the document has unless something typed waits. `None`
/// when the entry is gone.
fn take_buffer(app: &mut FigApp, ctx: &egui::Context, id: u64) -> Option<(ContextEntry, Buffer)> {
    let entry = app.session.doc().ok().and_then(|d| d.context_entry(id)).cloned()?;
    let mut buf = match app.ui.context.buf.take() {
        Some(b) if b.id == id => b,
        _ => Buffer {
            id,
            title: entry.title.clone().unwrap_or_default(),
            text: entry.markdown.clone(),
            dirty: false,
            last_edit: ctx.input(|i| i.time),
        },
    };
    // What another hand changed (undo, an agent, a peer) shows, while nothing typed is waiting.
    refresh(&mut buf, &entry);
    Some((entry, buf))
}

/// The editor in a pop-up over the window: title, where the entry sits, the text, and the buttons
/// that show it on the canvas or close (also Escape and a click outside).
pub fn popup(app: &mut FigApp, ctx: &egui::Context) {
    let uid = current_uid(app);
    let Some(e) = app.ui.context.editing.filter(|e| e.uid == uid && e.host == Host::Popup) else { return };
    let id = e.id;
    if app.ui.context.card_pass == Some(ctx.cumulative_pass_nr()) {
        ctx.request_repaint();
        return;
    }
    let Some((entry, mut buf)) = take_buffer(app, ctx, id) else { return };
    let t = Tokens::get(ctx);
    let screen = ctx.content_rect().size();
    let inset = f32::from(POPUP_PAD) * 2.0;
    let size = POPUP.min(screen - vec2(32.0, 32.0)) - vec2(inset, inset);
    let (title, place, icon) = match app.session.ds() {
        Ok(ds) => (name(&ds.doc, &entry), place_text(&ds.doc, &entry, Some(ds.page)), state_icon(ds.doc.context_site(&entry))),
        Err(_) => return,
    };
    let frame = egui::Frame::NONE
        .fill(t.glass_dialog)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(Margin::same(POPUP_PAD))
        .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 32, spread: 0, color: t.shadow });
    let (mut done, mut to_canvas) = (false, false);
    let modal = egui::Modal::new(Id::unique("context_editor")).frame(frame).backdrop_color(t.modal_backdrop).show(ctx, |ui| {
        ui.set_width(size.x);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        a11y::container(ui, egui::accesskit::Role::Dialog, &trf("Edit {name}", &[("name", &title)]));
        // The header: icon tile, the title (edited in place) and where the entry sits.
        let (head, _) = ui.allocate_exact_size(vec2(size.x, 48.0), Sense::hover());
        let tile = Rect::from_min_size(pos2(head.min.x, head.min.y + 4.0), vec2(40.0, 40.0));
        ui.painter().rect_filled(tile, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.selected_row);
        icons::paint(ui.painter(), Rect::from_center_size(tile.center(), vec2(16.0, 16.0)), icon, t.text);
        let x = tile.max.x + 12.0;
        let line = Rect::from_min_max(pos2(x, head.min.y), pos2(head.max.x, head.min.y + 28.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(line));
        let r = egui::TextEdit::singleline(&mut buf.title)
            .id(Id::unique(("context-title", id)))
            .frame(egui::Frame::NONE)
            .margin(Margin::same(0))
            .font(semibold(22.0))
            .hint_text(egui::RichText::new(&title).color(t.text_tertiary))
            .desired_width(line.width())
            .show(&mut child)
            .response
            .response;
        a11y::text(&r, tr("Title"), &buf.title);
        if r.changed() {
            buf.dirty = true;
            buf.last_edit = ctx.input(|i| i.time);
            if buf.title.chars().count() > MAX_CONTEXT_TITLE {
                buf.title = buf.title.chars().take(MAX_CONTEXT_TITLE).collect();
            }
        }
        if app.ui.context.focus == Some(Focus::Title) {
            r.request_focus();
            app.ui.context.focus = None;
        }
        if r.lost_focus() {
            commit(app, &mut buf);
        }
        let shown = widgets::elide_font(ui, &place, line.width(), regular(12.0));
        ui.painter().text(pos2(x, head.min.y + 40.0), egui::Align2::LEFT_CENTER, shown, regular(12.0), t.text_secondary);
        ui.add_space(16.0);
        // The field takes what the header and the buttons leave, so both stay in reach of a long text.
        editor_field(app, ui, &t, &mut buf, size.y - 48.0 - 16.0 - 16.0 - PILL_H);
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(vec2(size.x, PILL_H), egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            done = pill(ui, tr("Done"), t.selected_row).clicked();
            to_canvas = pill(ui, tr("Open on canvas"), t.field).on_hover_text(tr("Show the entry's card, placing it first if it has none")).clicked();
        });
    });
    crate::motion::modal(&modal.response);
    app.ui.context.buf = Some(buf);
    if to_canvas {
        let in_rail = app.session.doc().is_ok_and(|d| d.context_entry(id).is_some_and(|e| matches!(d.context_site(e), ContextSite::Rail)));
        close_editor(app, ctx);
        if !in_rail || app.run("context.place", json!({"id": id})).is_some() {
            show_on_canvas(app, ctx, id);
        }
    } else if done || modal.should_close() {
        close_editor(app, ctx);
    }
}

/// The editor inside entry `id`'s card, filling `ui`. Escape in the text closes it.
pub fn card_editor(app: &mut FigApp, ui: &mut Ui, id: u64) {
    let ctx = ui.ctx().clone();
    app.ui.context.card_pass = Some(ctx.cumulative_pass_nr());
    // egui has already taken the keyboard away on Escape by now.
    if ui.memory(|m| m.has_focus(text_id(id)) || m.had_focus_last_frame(text_id(id)))
        && !egui::Popup::is_any_open(&ctx)
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        close_editor(app, &ctx);
        return;
    }
    let Some((_, mut buf)) = take_buffer(app, &ctx, id) else { return };
    let t = Tokens::get(&ctx);
    let height = ui.available_height();
    editor_field(app, ui, &t, &mut buf, height);
    app.ui.context.buf = Some(buf);
}

/// A button of the design: a filled, rounded pill as wide as its label.
pub fn pill(ui: &mut Ui, label: &str, fill: Color32) -> egui::Response {
    pill_at_least(ui, label, fill, 72.0)
}

/// [`pill`] across the panel, inset like the rows.
fn wide_pill(ui: &mut Ui, label: &str, fill: Color32) -> egui::Response {
    let width = ui.available_width() - 2.0 * LIST_INSET;
    ui.horizontal(|ui| {
        ui.add_space(LIST_INSET);
        pill_at_least(ui, label, fill, width)
    })
    .inner
}

fn pill_at_least(ui: &mut Ui, label: &str, fill: Color32, width: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_string(), regular(12.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(vec2((galley.size().x + 24.0).max(width), PILL_H), Sense::click());
    let radius = CornerRadius::same(crate::theme::RADIUS_CONTROL);
    ui.painter().rect_filled(rect, radius, fill);
    crate::anim::wash(ui, &resp, rect, radius, t.hover);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.text);
    a11y::named_button(&resp, label);
    a11y::ring_around(ui, rect, &resp);
    resp
}

/// The one editor: the mode switch and the field (toolbar, text, status line), `height` tall. Both
/// hosts draw it with the same ids, so the cursor, the selection and the undo history carry over.
fn editor_field(app: &mut FigApp, ui: &mut Ui, t: &Tokens, buf: &mut Buffer, height: f32) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    let now = ctx.input(|i| i.time);
    let id = buf.id;
    let te_id = text_id(id);
    let mut status: Option<String> = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);

        // Formatted or Markdown: two views of the one text. The same text field serves both, so the
        // cursor, the selection and the undo history carry over.
        if let Some(i) = widgets::segmented_text(ui, &[tr("Formatted"), tr("Markdown")], usize::from(app.ui.context.markdown)) {
            app.ui.context.markdown = i == 1;
        }
        ui.add_space(6.0);
        let formatted = !app.ui.context.markdown;

        let focused = ui.memory(|m| m.has_focus(te_id));
        let (from, to) = selection(ctx, te_id, &buf.text);
        let active = markdown_live::active(&buf.text, from, to);
        let mut format = None;

        // Keys while the text has the keyboard.
        if focused {
            let key = |ui: &Ui, mods: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(mods, k));
            if key(ui, Modifiers::COMMAND, Key::B) {
                format = Some(Format::Bold);
            } else if key(ui, Modifiers::COMMAND, Key::I) {
                format = Some(Format::Italic);
            } else if key(ui, Modifiers::COMMAND, Key::K) {
                format = Some(Format::Link);
            } else if key(ui, Modifiers { alt: true, command: true, ..Modifiers::NONE }, Key::H) {
                format = Some(Format::Heading);
            }
        }
        // Next to a hidden mark, and at the end of a list item, the keys do what the formatted text
        // looks like they do (the Markdown view is the plain field).
        if focused && formatted && from == to {
            let hid = markdown_live::hidden(&markdown_live::runs(&buf.text, Some(from)));
            let plain_key = |ui: &Ui, k: Key| ui.input(|i| i.key_pressed(k) && i.modifiers == Modifiers::NONE);
            let (k, edit) = if plain_key(ui, Key::Backspace) {
                (Key::Backspace, markdown_live::backspace(&buf.text, &hid, from))
            } else if plain_key(ui, Key::Delete) {
                (Key::Delete, markdown_live::delete_forward(&buf.text, &hid, from))
            } else if plain_key(ui, Key::Enter) {
                (Key::Enter, markdown_live::continue_list(&buf.text, from))
            } else {
                (Key::Escape, None)
            };
            if let Some(edit) = edit {
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
                if put(ctx, te_id, buf, edit, now) {
                    status = Some(trf("The text is cut at {kb} KB", &[("kb", &(MAX_CONTEXT_MARKDOWN / 1024))]));
                }
            }
        }

        // The field: toolbar, divider, the scrolling text, status line.
        let field_h = height - MODE_H;
        let ring = if focused { t.focus } else { t.border };
        let field_w = ui.available_width();
        egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, ring)).corner_radius(CornerRadius::same(FIELD_RADIUS)).show(ui, |ui| {
            let inner_w = field_w - 2.0;
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            a11y::container(ui, egui::accesskit::Role::Group, tr("Context text editor"));
            let (bar, _) = ui.allocate_exact_size(vec2(inner_w, TOOLBAR_H), Sense::hover());
            if let Some(f) = toolbar(ui, t, bar, &active) {
                format = Some(f);
            }
            let (rule, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
            let inset = f32::from(TEXT_INSET);
            ui.painter()
                .line_segment([pos2(rule.min.x + inset, rule.center().y), pos2(rule.max.x - inset, rule.center().y)], Stroke::new(1.0, t.border));
            let body_h = (field_h - TOOLBAR_H - 1.0 - STATUS_H - 2.0).max(f32::from(TEXT_INSET) * 2.0 + 20.0);
            let text_w = inner_w - inset * 2.0 - 8.0;
            let caret = cursor_range(ctx, te_id).map(|c| c.0);
            egui::ScrollArea::vertical().id_salt(("context-field", id)).max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(Margin::same(TEXT_INSET)).show(ui, |ui| {
                    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                        let job = live_job(text.as_str(), caret, t, wrap);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let hint = if formatted {
                        tr("Write here. Select text and use the toolbar, or ⌘B and ⌘I, to format it.")
                    } else {
                        tr("Write Markdown: # heading, - list, **bold**, *italic*, [link](https://…)")
                    };
                    let edit = egui::TextEdit::multiline(&mut buf.text)
                        .id(te_id)
                        .frame(egui::Frame::NONE)
                        .margin(Margin::same(0))
                        .font(if formatted { regular(13.0) } else { egui::FontId::monospace(12.0) })
                        .hint_text(egui::RichText::new(hint).color(t.text_tertiary))
                        .min_size(vec2(text_w, body_h - f32::from(TEXT_INSET) * 2.0))
                        .desired_width(text_w);
                    let out = if formatted { edit.layouter(&mut layouter).show(ui) } else { edit.show(ui) };
                    let resp = out.response.response;
                    let name = if formatted { tr("Formatted text") } else { tr("Markdown text") };
                    a11y::multiline(&resp, name, &buf.text);
                    if resp.changed() {
                        buf.dirty = true;
                        buf.last_edit = now;
                        if clip_bytes(&mut buf.text, MAX_CONTEXT_MARKDOWN) {
                            status = Some(trf("The text is cut at {kb} KB", &[("kb", &(MAX_CONTEXT_MARKDOWN / 1024))]));
                        }
                    }
                    if app.ui.context.focus == Some(Focus::Text) {
                        resp.request_focus();
                        app.ui.context.focus = None;
                    }
                    if resp.lost_focus() {
                        commit(app, buf);
                    }
                    // The cursor never rests inside a hidden mark: it hops over it.
                    if formatted && let Some(r) = out.cursor_range {
                        let (p, q) = (r.primary.index.0, r.secondary.index.0);
                        if p == q {
                            let prev_id = te_id.with("previous-caret");
                            let prev = ui.data(|d| d.get_temp::<usize>(prev_id)).unwrap_or(p);
                            let hid = markdown_live::hidden(&markdown_live::runs(&buf.text, Some(p)));
                            let at = markdown_live::snap_caret(&hid, prev, p);
                            if at != p {
                                let mut st = egui::TextEdit::load_state(ctx, te_id).unwrap_or_default();
                                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
                                egui::TextEdit::store_state(ctx, te_id, st);
                            }
                            if at != prev || at != p {
                                // The markup of the link the cursor entered or left shows or hides.
                                ctx.request_repaint();
                            }
                            ui.data_mut(|d| d.insert_temp(prev_id, at));
                        }
                    }
                });
            });
            // The status line: the mode, or the address of the link under the cursor with a way to
            // open it (a click in a link only moves the cursor).
            let (line, _) = ui.allocate_exact_size(vec2(inner_w, STATUS_H), Sense::hover());
            let link = markdown_live::link_at(&buf.text, from);
            let mut open_w = 0.0;
            if let Some(url) = link.as_deref().filter(|u| markdown::openable(u)) {
                let label = tr("Open link");
                let galley = ui.painter().layout_no_wrap(label.to_string(), regular(11.0), t.text);
                open_w = galley.size().x + 16.0;
                let r = Rect::from_min_max(pos2(line.max.x - open_w - 6.0, line.min.y + 2.0), pos2(line.max.x - 6.0, line.max.y - 2.0));
                let resp = ui.interact(r, ui.scope_id().with("context-open-link"), Sense::click());
                crate::anim::wash(ui, &resp, r, CornerRadius::same(8), t.hover);
                ui.painter().galley(pos2(r.min.x + 8.0, r.center().y - galley.size().y / 2.0), galley, t.text);
                a11y::named_button(&resp, label);
                a11y::ring_around(ui, r, &resp);
                if resp.on_hover_text(url).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
                open_w += 6.0;
            }
            let text = match &link {
                Some(url) => trf("Link: {url}", &[("url", url)]),
                None if formatted => tr("Formatted · edited in place").to_string(),
                None => tr("Markdown · source text").to_string(),
            };
            let shown = widgets::elide_font(ui, &text, (inner_w - open_w - inset * 2.0).max(20.0), regular(11.0));
            ui.painter().text(pos2(line.min.x + inset, line.center().y), egui::Align2::LEFT_CENTER, shown, regular(11.0), t.text_secondary);
        });
        // A toolbar button or a key: one edit of the text, one undo step of its own.
        if let Some(f) = format {
            let (from, to) = selection(ctx, te_id, &buf.text);
            let edit = f.apply(&buf.text, from, to);
            if put(ctx, te_id, buf, edit, now) {
                status = Some(trf("The text is cut at {kb} KB", &[("kb", &(MAX_CONTEXT_MARKDOWN / 1024))]));
            }
            commit(app, buf);
            ctx.request_repaint();
        }
    });
    if let Some(msg) = status {
        app.toast(msg);
    }
}

/// The selection of the text field `id` (characters), else the end of the text.
fn selection(ctx: &egui::Context, id: Id, text: &str) -> (usize, usize) {
    let end = text.chars().count();
    match egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range()) {
        Some(r) => {
            let (a, b) = (r.primary.index.0, r.secondary.index.0);
            (a.min(b).min(end), a.max(b).min(end))
        }
        None => (end, end),
    }
}

// ---------------------------------------------------------------------------------------------
// Copies that leave the entries out (the Export and Save a copy dialogs).

/// How an entry sits, in a few words, for the list of what a copy loses.
fn short_state(doc: &Document, e: &ContextEntry) -> String {
    match doc.context_site(e) {
        ContextSite::Rail => tr("in the rail").to_string(),
        ContextSite::Canvas { page, .. } => trf("free card on {page}", &[("page", &node_name(doc, page))]),
        ContextSite::Layer { target, .. } => trf("linked to {layer}", &[("layer", &node_name(doc, target))]),
    }
}

/// One line at the top of the Export dialog: a `.fig` export leaves out the file's context entries
/// (the list is at the dialog's end, past the formats). Nothing when the file has none.
pub fn loss_hint(ui: &mut Ui, t: &Tokens, doc: &Document) {
    let n = doc.context.len();
    if n == 0 {
        return;
    }
    let text = trn("A .fig export leaves out {n} context entries of this file. Which ones is listed at the end of this dialog.", n, &[]);
    let resp = ui.add(egui::Label::new(egui::RichText::new(&text).font(regular(11.0)).color(t.text)).wrap());
    a11y::label(&resp, &text);
    ui.add_space(6.0);
}

/// What a copy in a format with no place for context entries leaves out: how many, which ones and
/// where they sat, and that the open file keeps them. `markdown`, when the platform can write
/// files, is the choice to write each text as `.md` beside the copy.
pub fn loss_notice(ui: &mut Ui, t: &Tokens, doc: &Document, markdown: Option<&mut bool>) {
    const SHOWN: usize = 5;
    let n = doc.context.len();
    if n == 0 {
        return;
    }
    ui.add_space(6.0);
    let text = trn("{n} context entries are not part of this copy, which has no place for them. The file you have open keeps them.", n, &[]);
    let resp = ui.add(egui::Label::new(egui::RichText::new(&text).font(regular(11.0)).color(t.text)).wrap());
    a11y::label(&resp, &text);
    for e in doc.context.iter().take(SHOWN) {
        let line = trf("{name}: {where}", &[("name", &name(doc, e)), ("where", &short_state(doc, e))]);
        ui.label(egui::RichText::new(format!("•  {line}")).font(regular(11.0)).color(t.text_secondary));
    }
    if n > SHOWN {
        ui.label(egui::RichText::new(trn("and {n} more", n - SHOWN, &[])).font(regular(11.0)).color(t.text_secondary));
    }
    if let Some(flag) = markdown
        && widgets::checkbox(ui, *flag, tr("Also write each text as .md"))
    {
        *flag = !*flag;
    }
}

/// Write every text as a `.md` file into the folder of the file just written at `path`.
pub fn write_markdown_beside(app: &mut FigApp, path: &str) {
    let Some(dir) = std::path::Path::new(path).parent().map(|d| d.to_string_lossy().to_string()).filter(|d| !d.is_empty()) else { return };
    if let Some(r) = app.run("context.export", json!({"dir": dir})) {
        let n = r["files"].as_array().map_or(0, Vec::len);
        app.toast(trn("Wrote {n} Markdown files to {dir}", n, &[("dir", &dir)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reissbrett_engine::Session;

    #[test]
    fn an_entry_without_a_title_is_numbered_among_the_untitled_and_a_title_replaces_it() {
        let mut s = Session::new();
        for p in [json!({}), json!({"title": "Tone"}), json!({"title": "   "})] {
            s.execute("context.add", &p).unwrap();
        }
        let doc = s.doc().unwrap();
        let names: Vec<String> = doc.context.iter().map(|e| name(doc, e)).collect();
        assert_eq!(names[1], "Tone");
        assert!(names[0] != names[2], "untitled entries are told apart: {names:?}");
        assert!(names[0].contains('1') && names[2].contains('2'), "by running number among the untitled: {names:?}");
    }

    #[test]
    fn a_trailing_space_just_typed_in_the_title_survives_the_commit_but_another_hand_wins() {
        let mut s = Session::new();
        s.execute("context.add", &json!({"title": "Design"})).unwrap();
        let entry = s.doc().unwrap().context[0].clone();
        let mut buf = Buffer { id: entry.id, title: "Design ".into(), text: entry.markdown.clone(), dirty: false, last_edit: 0.0 };
        refresh(&mut buf, &entry);
        assert_eq!(buf.title, "Design ", "the field keeps the space the document trimmed");
        buf.title = "Old".into();
        refresh(&mut buf, &entry);
        assert_eq!(buf.title, "Design", "a title changed elsewhere shows");
    }

    #[test]
    fn the_three_states_have_three_icons() {
        let rail = state_icon(ContextSite::Rail);
        let free = state_icon(ContextSite::Canvas { page: NodeId(1), x: 0.0, y: 0.0 });
        let bound = state_icon(ContextSite::Layer { target: NodeId(2), page: NodeId(1), x: 0.0, y: 0.0 });
        assert!(rail != free && free != bound && rail != bound);
    }
}
