//! The Context tab (RSB-115): every context entry of the file in one list, with the one editor
//! that all of them share. An entry is a Markdown note that sits only in the rail, free on a page,
//! or bound to a layer; an icon says which. Titles are optional ("Context 1" stands in), the text
//! is stored as Markdown, and a formatting toolbar and a preview serve headings, lists, bold,
//! italic, links and code blocks.
//!
//! The panel changes nothing itself: every change is a `context.*` command (`context.add`,
//! `context.edit`, `context.place`, `context.bind`, `context.unbind`, `context.toRail`,
//! `context.show`, `context.remove`, `context.export`), so a script, the CLI and an agent do what
//! the panel does. What is typed lives in a buffer and goes through `context.edit` when the field
//! loses the keyboard, after a pause, or before another command runs, so one burst of typing is one
//! undo step. The cards on the canvas are drawn by [`crate::context_cards`].

use egui::text::{CCursor, CCursorRange};
use egui::{Align, CornerRadius, Id, Key, Modifiers, Rect, Sense, Ui, pos2, vec2};
use reissbrett_doc::{ContextEntry, ContextSite, Document, MAX_CONTEXT_MARKDOWN, MAX_CONTEXT_TITLE, NodeId};
use serde_json::{Value, json};

use crate::a11y::{self, Tip};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::{FigApp, LeftTab, markdown, widgets};

const PAD: f32 = 16.0;
const ROW_H: f32 = 44.0;
/// Typing that has not been sent to the document for this long (seconds) is sent.
const IDLE_SECS: f64 = 0.8;
/// The editor's height in text rows.
const EDITOR_ROWS: usize = 9;

/// Which field of the editor takes the keyboard on the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Title,
    Text,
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
    /// The entry open in the editor, in the file with this uid.
    selected: Option<(u64, u64)>,
    buf: Option<Buffer>,
    pub query: String,
    /// The editor shows the formatted text instead of the field.
    pub preview: bool,
    pub focus: Option<Focus>,
    /// Scroll the list to this entry once.
    scroll_to: Option<u64>,
    /// The card that was just jumped to (its id and the time), drawn with an accent outline.
    pub flash: Option<(u64, f64)>,
    /// The card whose header takes the keyboard once it is drawn: Show on canvas from the keyboard
    /// leaves the keyboard on the card, where the arrows move it and Enter opens it.
    pub card_focus: Option<u64>,
    pub drag: Option<CardDrag>,
    /// The Save a copy dialog: which kind of copy is picked while it is open.
    pub copy: Option<CopyKind>,
    /// A copy that leaves the entries out also writes each text as a `.md` file beside it.
    pub markdown_copy: bool,
}

impl ContextUi {
    /// The entry open in the editor.
    pub fn selected(&self, uid: u64) -> Option<u64> {
        self.selected.filter(|(u, _)| *u == uid).map(|(_, id)| id)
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
        "query": c.query,
        "preview": c.preview,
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
            trf("Linked to {layer} on the page {page}: the card follows it", &[("layer", &node_name(doc, target)), ("page", &node_name(doc, page))])
        }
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
    preview: String,
    site: ContextSite,
    state: String,
}

fn rows(app: &FigApp, query: &str) -> Vec<Row> {
    let Ok(doc) = app.session.doc() else { return Vec::new() };
    let q = query.trim().to_lowercase();
    doc.context
        .iter()
        .map(|e| (e, name(doc, e)))
        .filter(|(e, n)| q.is_empty() || n.to_lowercase().contains(&q) || e.markdown.to_lowercase().contains(&q))
        .map(|(e, n)| Row { id: e.id, name: n, preview: preview_line(&e.markdown), site: doc.context_site(e), state: state_text(doc, e) })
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
    if app.ui.context.selected.is_none_or(|(u, _)| u != current_uid(app)) {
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

/// Open entry `id` in the editor (not the tab: see [`open_editor`]).
pub fn select(app: &mut FigApp, id: Option<u64>) {
    flush(app);
    let uid = current_uid(app);
    app.ui.context.selected = id.map(|i| (uid, i));
    app.ui.context.buf = None;
}

/// Show the Context tab with entry `id` open in the editor and the keyboard in its text.
pub fn open_editor(app: &mut FigApp, id: u64) {
    app.ui.left_tab = LeftTab::Context;
    app.ui.open_left_panel();
    app.ui.versions = Default::default();
    select(app, Some(id));
    app.ui.context.focus = Some(Focus::Text);
    app.ui.context.scroll_to = Some(id);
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
    open_editor(app, id);
    let n = entry_name(app, id);
    app.toast(trf("Added {name}", &[("name", &n)]));
}

/// Jump to the card of entry `id`: the page it is on, the card in view (`context.show`).
pub fn show_on_canvas(app: &mut FigApp, ctx: &egui::Context, id: u64) {
    flush(app);
    let n = entry_name(app, id);
    let Some(r) = app.run("context.show", json!({"id": id})) else { return };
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

/// Idle work, once a frame: send typing after a pause (or when the panel is not showing), forget
/// an entry that is gone, and keep the flash of a jumped-to card going.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let uid = current_uid(app);
    if app.ui.context.selected.is_some_and(|(u, _)| u != uid) {
        // Another file came to the front: what was typed belongs to the one before.
        app.ui.context.selected = None;
        app.ui.context.buf = None;
    }
    if let Some(mut buf) = app.ui.context.buf.take() {
        if buf.dirty {
            let showing = app.ui.left_tab == LeftTab::Context && !app.ui.left_collapsed && !app.ui.versions.open;
            if !showing || now - buf.last_edit > IDLE_SECS {
                commit(app, &mut buf);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(IDLE_SECS));
            }
        }
        let alive = app.session.doc().is_ok_and(|d| d.context_entry(buf.id).is_some());
        if alive {
            app.ui.context.buf = Some(buf);
        } else {
            app.ui.context.selected = None;
        }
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
    if add_plain {
        add(app, None);
    } else if add_bound {
        add(app, layer);
    }

    let rows = rows(app, &app.ui.context.query.clone());
    let total = app.session.doc().map_or(0, |d| d.context.len());
    let selected = app.ui.context.selected(uid);
    let ids: Vec<Id> = rows.iter().map(|r| row_id(r.id)).collect();
    let mut toggle: Option<u64> = None;
    let mut jump: Option<u64> = None;
    egui::ScrollArea::vertical().id_salt("context-list").auto_shrink([false, false]).show(ui, |ui| {
        if total == 0 {
            widgets::note(
                ui,
                tr("No context entries yet. Context is Markdown that travels with the file: design principles, tone, a hint on one frame."),
                t.text_secondary,
            );
        } else if rows.is_empty() {
            widgets::note(ui, tr("No context entry matches the search."), t.text_secondary);
        }
        for (i, row) in rows.iter().enumerate() {
            let open = selected == Some(row.id);
            let resp = list_row(ui, &t, row, open, &ids, i);
            if app.ui.context.scroll_to == Some(row.id) {
                resp.scroll_to_me(Some(Align::Center));
                app.ui.context.scroll_to = None;
            }
            if resp.clicked() {
                toggle = Some(row.id);
            }
            if open && let Some(id) = editor(app, ui, &ctx, &t, row) {
                jump = Some(id);
            }
        }
        if total > 0 && !app.services.downloads() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                let label = if rows.len() == total { tr("Export as Markdown…") } else { tr("Export these as Markdown…") };
                if widgets::button(ui, label, false, true).on_hover_text(tr("Write each text as a .md file into a folder")).clicked() {
                    export_markdown(app, rows.iter().map(|r| r.id).collect(), rows.len() == total);
                }
            });
            ui.add_space(12.0);
        }
    });
    if let Some(id) = toggle {
        select(app, if selected == Some(id) { None } else { Some(id) });
        if selected != Some(id) {
            app.ui.context.preview = false;
        }
    }
    if let Some(id) = jump {
        show_on_canvas(app, &ctx, id);
    }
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

/// Where a row's name is centred: above the start of the text, or in the row's middle (beside the
/// icon) when there is no text, so a row without one has no empty line.
fn name_y(row: Rect, has_preview: bool) -> f32 {
    if has_preview { row.min.y + 15.0 } else { row.center().y }
}

/// One entry of the list: its state icon (with the state as a tooltip), its name and the start of
/// its text. Up and Down move between rows, Enter opens or closes the editor.
fn list_row(ui: &mut Ui, t: &Tokens, row: &Row, open: bool, ids: &[Id], index: usize) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let resp = ui.interact(rect, ids[index], Sense::click());
    if open {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.selected_row);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.hover);
    }
    let icon = Rect::from_center_size(pos2(rect.min.x + PAD + 8.0, rect.center().y), vec2(16.0, 16.0));
    icons::paint(ui.painter(), icon, state_icon(row.site), if open { t.accent_text } else { t.icon });
    ui.interact(icon.expand(4.0), ids[index].with("state"), Sense::hover()).on_hover_text(row.state.as_str());
    let x = rect.min.x + PAD + 28.0;
    let room = (rect.max.x - x - PAD).max(20.0);
    let shown = widgets::elide_font(ui, &row.name, room, semibold(12.0));
    ui.painter().text(pos2(x, name_y(rect, !row.preview.is_empty())), egui::Align2::LEFT_CENTER, shown, semibold(12.0), t.text);
    if !row.preview.is_empty() {
        let shown = widgets::elide_font(ui, &row.preview, room, regular(11.0));
        ui.painter().text(pos2(x, rect.min.y + 31.0), egui::Align2::LEFT_CENTER, shown, regular(11.0), t.text_secondary);
    }
    a11y::list_item(&resp, &row.name, open);
    a11y::describe(&resp, &row.state);
    a11y::ring_around(ui, rect, &resp);
    // Up and Down move the keyboard between the rows.
    if resp.has_focus() {
        let step = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) as isize
            - ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) as isize;
        if let Some(next) = index.checked_add_signed(step).and_then(|n| ids.get(n)).filter(|_| step != 0) {
            ui.memory_mut(|m| m.request_focus(*next));
        }
    }
    resp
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

/// A toolbar button drawn with a glyph in the theme's font: named by its tip for screen readers.
fn tool_button(ui: &mut Ui, t: &Tokens, f: Format, enabled: bool, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    }
    let color = if enabled { t.text } else { t.text_tertiary };
    let font = match f {
        Format::Bold | Format::Heading => semibold(12.0),
        Format::Code | Format::CodeBlock => egui::FontId::monospace(11.0),
        _ => regular(12.0),
    };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, f.glyph(), font, color);
    let tip = f.tip();
    if enabled {
        let resp = resp.tip(tip);
        a11y::ring_around(ui, rect, &resp);
        resp
    } else {
        // Still the button it is, named as its label starts: the reason is its description.
        let reason = tr("Switch to Write to format the text");
        a11y::button(&resp, tip);
        a11y::disabled(&resp);
        a11y::describe(&resp, reason);
        resp.on_hover_text(reason)
    }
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

/// The editor of the open entry, under its row: title, toolbar, text (or its preview) and the
/// buttons that place, link, show, return and delete it. Returns the entry to jump to on the canvas.
fn editor(app: &mut FigApp, ui: &mut Ui, ctx: &egui::Context, t: &Tokens, row: &Row) -> Option<u64> {
    let now = ctx.input(|i| i.time);
    let id = row.id;
    let entry = app.session.doc().ok().and_then(|d| d.context_entry(id)).cloned()?;
    let mut buf = match app.ui.context.buf.take() {
        Some(b) if b.id == id => b,
        _ => Buffer { id, title: entry.title.clone().unwrap_or_default(), text: entry.markdown.clone(), dirty: false, last_edit: now },
    };
    // What another hand changed (undo, an agent, a peer) shows, while nothing typed is waiting.
    refresh(&mut buf, &entry);
    let te_id = text_id(id);
    let mut jump = None;
    let mut status: Option<String> = None;
    egui::Frame::NONE.inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 12 }).show(ui, |ui| {
        let w = ui.available_width();
        a11y::container(ui, egui::accesskit::Role::Group, &trf("Editor for {name}", &[("name", &row.name)]));
        // Title.
        let title_id = Id::unique(("context-title", id));
        let r = widgets::text_input(ui, title_id, &mut buf.title, w, &trf("Title (optional): shows as {name}", &[("name", &row.name)]));
        a11y::text(&r, tr("Title"), &buf.title);
        if r.changed() {
            buf.dirty = true;
            buf.last_edit = now;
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
        ui.add_space(8.0);

        // Write or Preview.
        let mode = usize::from(app.ui.context.preview);
        if let Some(i) = widgets::segmented_text(ui, &[tr("Write"), tr("Preview")], mode) {
            commit(app, &mut buf);
            app.ui.context.preview = i == 1;
        }
        ui.add_space(6.0);

        // The formatting toolbar.
        let writing = !app.ui.context.preview;
        let mut format = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // The buttons share the row (up to 26 pt each): the last one never meets the panel's edge.
            let gaps = 2.0 * (Format::ALL.len() as f32 - 1.0);
            let width = ((ui.available_width() - gaps) / Format::ALL.len() as f32).clamp(18.0, 26.0);
            for f in Format::ALL {
                if tool_button(ui, t, f, writing, width).clicked() {
                    format = Some(f);
                }
            }
        });
        ui.add_space(4.0);

        // Keys while the text has the keyboard.
        let focused = ui.memory(|m| m.has_focus(te_id));
        if focused && writing {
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
        if let (Some(f), true) = (format, writing) {
            let (from, to) = selection(ctx, te_id, &buf.text);
            let edit = f.apply(&buf.text, from, to);
            buf.text = edit.text;
            if clip_bytes(&mut buf.text, MAX_CONTEXT_MARKDOWN) {
                status = Some(trf("The text is cut at {kb} KB", &[("kb", &(MAX_CONTEXT_MARKDOWN / 1024))]));
            }
            buf.dirty = true;
            buf.last_edit = now;
            let mut st = egui::TextEdit::load_state(ctx, te_id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(edit.from), CCursor::new(edit.to))));
            egui::TextEdit::store_state(ctx, te_id, st);
            ctx.memory_mut(|m| m.request_focus(te_id));
            // A toolbar action is one undo step of its own.
            commit(app, &mut buf);
        }

        // The text or its preview.
        egui::Frame::NONE.fill(t.field).corner_radius(CornerRadius::same(crate::theme::RADIUS_CONTROL)).inner_margin(egui::Margin::same(8)).show(
            ui,
            |ui| {
                ui.set_width(w - 16.0);
                if app.ui.context.preview {
                    if buf.text.trim().is_empty() {
                        ui.label(egui::RichText::new(tr("Nothing to preview yet")).font(regular(11.0)).color(t.text_secondary));
                    } else {
                        markdown::show(ui, &buf.text, markdown::MAX_BLOCKS);
                    }
                } else {
                    let out = egui::TextEdit::multiline(&mut buf.text)
                        .id(te_id)
                        .frame(egui::Frame::NONE)
                        .font(regular(12.0))
                        .hint_text(
                            egui::RichText::new(tr("Write Markdown: # heading, - list, **bold**, *italic*, [link](https://…)"))
                                .color(t.text_tertiary),
                        )
                        .desired_rows(EDITOR_ROWS)
                        .desired_width(w - 16.0)
                        .show(ui);
                    let resp = out.response.response;
                    a11y::text(&resp, tr("Markdown text"), &buf.text);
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
                        commit(app, &mut buf);
                    }
                }
            },
        );
        ui.add_space(8.0);

        // Where it sits, and what can be done with it.
        let doc_note = app.session.doc().ok().map(|d| state_text(d, &entry)).unwrap_or_default();
        ui.add(egui::Label::new(egui::RichText::new(&doc_note).font(regular(11.0)).color(t.text_secondary)).wrap());
        ui.add_space(6.0);
        if let Some(j) = actions(app, ui, row, &mut buf) {
            jump = Some(j);
        }
    });
    if let Some(msg) = status {
        app.toast(msg);
    }
    // Typing is kept while the entry still exists (a Delete drops it).
    if app.session.doc().is_ok_and(|d| d.context_entry(id).is_some()) && app.ui.context.selected(current_uid(app)) == Some(id) {
        app.ui.context.buf = Some(buf);
    }
    jump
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

/// The buttons under the editor. Returns the entry to show on the canvas.
fn actions(app: &mut FigApp, ui: &mut Ui, row: &Row, buf: &mut Buffer) -> Option<u64> {
    let id = row.id;
    let n = row.name.clone();
    let layer = selected_layer(app);
    let layer_name = layer.and_then(|l| app.session.doc().ok().map(|d| node_name(d, l)));
    let site = row.site;
    let on_canvas = !matches!(site, ContextSite::Rail);
    let bound = matches!(site, ContextSite::Layer { .. });
    let mut jump = None;
    let mut run: Option<(&str, Value, String)> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if on_canvas {
            if widgets::button(ui, tr("Show on canvas"), true, true).on_hover_text(tr("Go to the page of the card and bring it into view")).clicked()
            {
                jump = Some(id);
            }
        } else if widgets::button(ui, tr("Place on canvas"), true, true).on_hover_text(tr("Put the entry on the page as a free card")).clicked() {
            run = Some(("context.place", json!({"id": id}), trf("{name} is now a free card on the canvas", &[("name", &n)])));
        }
        let link_tip = match &layer_name {
            Some(l) => trf("The card follows {layer}", &[("layer", l)]),
            None => tr("Select a frame, component or other layer first").to_string(),
        };
        let link = widgets::button(ui, if bound { tr("Link to selection") } else { tr("Link to layer") }, false, layer.is_some());
        if link.on_hover_text(link_tip).clicked()
            && let Some(l) = layer
        {
            let target = layer_name.clone().unwrap_or_default();
            run = Some(("context.bind", json!({"id": id, "target": l}), trf("{name} is now linked to {layer}", &[("name", &n), ("layer", &target)])));
        }
        if bound && widgets::button(ui, tr("Unlink"), false, true).on_hover_text(tr("The card stays where it is, free on the page")).clicked() {
            run = Some(("context.unbind", json!({"id": id}), trf("{name} is no longer linked and stays on the canvas", &[("name", &n)])));
        }
        if on_canvas
            && widgets::button(ui, tr("Return to rail"), false, true)
                .on_hover_text(tr("Take the card off the canvas: title, text and id stay"))
                .clicked()
        {
            run = Some(("context.toRail", json!({"id": id}), trf("{name} is back in the rail", &[("name", &n)])));
        }
        if widgets::button(ui, tr("Delete"), false, true).on_hover_text(tr("Delete the entry (undo brings it back)")).clicked() {
            run = Some(("context.remove", json!({"id": id}), trf("Deleted {name}", &[("name", &n)])));
        }
    });
    if let Some((cmd, params, done)) = run {
        commit(app, buf);
        if app.run(cmd, params).is_some() {
            app.toast(done);
            if cmd == "context.remove" {
                app.ui.context.selected = None;
                app.ui.context.buf = None;
            }
        }
    }
    jump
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
    fn a_row_without_text_centres_its_name_beside_the_icon() {
        let row = Rect::from_min_size(pos2(0.0, 100.0), vec2(200.0, ROW_H));
        assert!(name_y(row, true) < row.center().y, "with a text line below, the name sits in the upper half");
        assert_eq!(name_y(row, false), row.center().y, "alone, the name shares the icon's line");
    }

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
