//! OpenRouter in the Agent tab (RSB-151): the model panel on the Connections screen and the model
//! picker dialog behind it.
//!
//! The catalog is read from OpenRouter's `GET /models` (`reissbrett_agent::openrouter`, which also
//! holds every rule: what a model needs, how a search ranks, how a price reads). This file only
//! draws it and keeps the state of the dialog. The listing is asked for only after OpenRouter is
//! connected and the person opens the model list, uses Refresh or sends a message; it is public, so
//! no key goes with it. A choice is saved only with "Use model".

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::{Align, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use reissbrett_agent::openrouter::{self, CatalogModel, Fitness, Item, Library, Query, Requirements, Sort, Status, Support, Tab};

use crate::chat::{self, Chat};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::right::{menu_item, menu_popup};
use crate::theme::{Tokens, regular, semibold};
use crate::{a11y, widgets};

/// A row of the list, and the gap between two.
const ROW_H: f32 = 62.0;
const ROW_GAP: f32 = 6.0;
/// The details beside the list.
const DETAIL_W: f32 = 260.0;
/// Below this width the details give way to the list.
const NARROW: f32 = 520.0;

/// The catalog and the dialog, kept on the Agent tab's state.
#[derive(Default)]
pub struct ModelUi {
    catalog: Option<Loaded>,
    fetch: Option<Fetch>,
    latest: openrouter::Latest,
    /// Why the last request failed.
    error: Option<String>,
    picker: Option<Picker>,
}

/// The catalog as last read, and when.
struct Loaded {
    models: Vec<CatalogModel>,
    at: Instant,
}

/// A request on its way.
struct Fetch {
    request: u64,
    rx: Receiver<Result<Vec<CatalogModel>, String>>,
}

/// The open dialog.
#[derive(Default)]
struct Picker {
    /// The connection it works on: its name and address.
    target: (String, String),
    search: String,
    debounce: openrouter::Debounce,
    tab: Tab,
    req: Requirements,
    sort: Sort,
    /// The model chosen in the list, not yet applied.
    selected: Option<String>,
    focus_search: bool,
    /// Where the keyboard was when the dialog opened, to go back there.
    return_focus: Option<egui::Id>,
    /// The list's scroll offset and height as of the last frame.
    scroll: (f32, f32),
    scroll_to: Option<f32>,
}

/// What the person did in the dialog.
enum Outcome {
    None,
    Close,
    Adopt(String),
    Favorite(String),
    Retry,
}

impl ModelUi {
    fn models(&self) -> &[CatalogModel] {
        match &self.catalog {
            Some(c) => &c.models,
            None => &[],
        }
    }

    fn age(&self) -> Option<Duration> {
        self.catalog.as_ref().map(|c| c.at.elapsed())
    }

    fn status(&self) -> Status {
        openrouter::status(self.age(), self.fetch.is_some(), self.error.is_some())
    }

    /// Ask for the catalog again; an answer to an earlier request is dropped.
    fn refresh(&mut self, base_url: &str, ctx: &egui::Context) {
        let request = self.latest.begin();
        let (tx, rx) = channel();
        let base = base_url.to_string();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(openrouter::fetch_catalog(&base));
            ctx.request_repaint();
        });
        self.fetch = Some(Fetch { request, rx });
        self.error = None;
    }

    /// Take in an answer that arrived.
    fn poll(&mut self) {
        let Some(fetch) = &self.fetch else { return };
        let request = fetch.request;
        match fetch.rx.try_recv() {
            Ok(result) => {
                self.fetch = None;
                if !self.latest.is_current(request) {
                    return;
                }
                match result {
                    Ok(models) => {
                        self.catalog = Some(Loaded { models, at: Instant::now() });
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.fetch = None;
                self.error = Some(tr("the request ended without an answer").to_string());
            }
        }
    }
}

// ---- Before a request ----------------------------------------------------------------------

/// Whether a message to the active OpenRouter model may go out, by the catalog as last read: the
/// reason it may not (the message stays in the composer), else `None`. Without a catalog the model
/// can't be checked, so the request goes and a catalog is asked for in the background; what the
/// catalog leaves unstated is not a reason to stop.
pub(crate) fn before_send(chat: &mut Chat, ctx: &egui::Context) -> Option<String> {
    let p = chat.agents.active().filter(|p| openrouter::is_openrouter(p) && p.ready())?;
    let (model, images, base) = (p.model.clone(), p.vision, p.base_url.clone());
    chat.note_catalog_use();
    chat.models.poll();
    if chat.models.status().wants_fetch() {
        chat.models.refresh(&base, ctx);
    }
    chat.models.catalog.as_ref()?;
    let fit = openrouter::fitness(chat.models.models(), &model, images);
    match fit {
        Fitness::Missing => Some(trf(
            "{model} is no longer listed by OpenRouter. Choose another model under Connections; your message is kept.",
            &[("model", &model)],
        )),
        Fitness::NoText => {
            Some(trf("{model} does not answer in text. Choose another model under Connections; your message is kept.", &[("model", &model)]))
        }
        Fitness::NoTools => Some(trf(
            "{model} cannot call tools, so the agent could not work on the canvas with it. Choose another model under Connections; your message is kept.",
            &[("model", &model)],
        )),
        Fitness::NoImages => Some(trf(
            "{model} does not read images, but the agent sends canvas screenshots. Choose another model, or switch off image reading under Advanced; your message is kept.",
            &[("model", &model)],
        )),
        Fitness::Fine | Fitness::ToolsUnknown | Fitness::ImagesUnknown => None,
    }
}

// ---- The panel on the Connections screen ------------------------------------------------------

/// The model of the active OpenRouter connection: what it is, what it can do and costs, and the
/// way to the picker.
pub(crate) fn panel(chat: &mut Chat, ui: &mut Ui, t: &Tokens) {
    chat.models.poll();
    let Some(p) = chat.agents.active().filter(|p| openrouter::is_openrouter(p)) else { return };
    let (model_id, images, base) = (p.model.clone(), p.vision, p.base_url.clone());
    let status = chat.models.status();
    let age = chat.models.age();
    let error = chat.models.error.clone();
    let known = chat.models.catalog.is_some();
    let current = chat.models.models().iter().find(|m| m.id == model_id).cloned();
    let fits = openrouter::count(chat.models.models(), &Requirements::agent(images));
    let fit = known.then(|| openrouter::fitness(chat.models.models(), &model_id, images));
    let (mut open, mut refresh) = (false, false);

    chat::section(ui, t, tr("OpenRouter model"));
    chat::card(ui, t, "OpenRouter model", false, |ui| {
        ui.label(RichText::new(tr("Model")).font(regular(10.0)).color(t.text_secondary));
        ui.add_space(2.0);
        let (title, subtitle) = match (&current, model_id.is_empty()) {
            (_, true) => (tr("Choose a model").to_string(), tr("Search the catalog by name, provider or ID").to_string()),
            (Some(m), false) => (m.name.clone(), format!("{} · {}", caps_line(m), m.id)),
            (None, false) if known => (model_id.clone(), tr("No longer listed by OpenRouter").to_string()),
            (None, false) => (model_id.clone(), tr("Open the list to check it").to_string()),
        };
        if trigger(ui, t, &title, &subtitle, !model_id.is_empty()).clicked() {
            open = true;
        }
        ui.add_space(6.0);
        let line = status_line(status, age, error.as_deref(), fits, images);
        ui.horizontal_wrapped(|ui| {
            if matches!(status, Status::Loading | Status::Refreshing) {
                crate::loading::inline_activity(ui);
            }
            let resp = ui.add(egui::Label::new(RichText::new(&line).font(regular(10.0)).color(t.text_secondary)).wrap());
            a11y::live_status(&resp, &line);
        });
        ui.add_space(4.0);
        let busy = matches!(status, Status::Loading | Status::Refreshing);
        if widgets::button(ui, if status == Status::Failed { tr("Try again") } else { tr("Refresh the catalog") }, false, !busy).clicked() {
            refresh = true;
        }
        if let Some(m) = &current {
            ui.add_space(8.0);
            needs_box(ui, t, m, images, fit);
            ui.add_space(6.0);
            price_box(ui, t, m);
        } else if fit == Some(Fitness::Missing) {
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr("Choose another model: it is not in the catalog any more. Your chat draft stays as it is."))
                    .font(regular(10.5))
                    .color(t.danger_text),
            );
        }
    });
    if open {
        open_picker(chat, ui.ctx());
    }
    if refresh {
        chat.models.refresh(&base, ui.ctx());
    }
}

/// Open the picker for the active connection when it is OpenRouter's.
pub(crate) fn open_picker(chat: &mut Chat, ctx: &egui::Context) {
    let Some(p) = chat.agents.active().filter(|p| openrouter::is_openrouter(p)) else { return };
    let base = p.base_url.clone();
    chat.models.picker = Some(Picker {
        target: (p.name.clone(), p.base_url.clone()),
        selected: (!p.model.is_empty()).then(|| p.model.clone()),
        req: Requirements::agent(p.vision),
        focus_search: true,
        return_focus: ctx.memory(|m| m.focused()),
        ..Picker::default()
    });
    chat.note_catalog_use();
    if chat.models.status().wants_fetch() {
        chat.models.refresh(&base, ctx);
    }
}

/// The model button: its name, and under it what it is.
fn trigger(ui: &mut Ui, t: &Tokens, title: &str, subtitle: &str, chosen: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    // The name starts with what the button shows.
    let name = if chosen { trf("{model}, change model", &[("model", &title)]) } else { title.to_string() };
    a11y::named_button(&resp, &name);
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.field);
    crate::anim::ring(ui, &resp, rect, CornerRadius::same(8), Stroke::new(1.0, t.field_hover_border));
    let room = rect.width() - 40.0;
    let name = widgets::elide_font(ui, title, room, semibold(11.5));
    let sub = widgets::elide_font(ui, subtitle, room, regular(10.0));
    ui.painter().text(pos2(rect.min.x + 10.0, rect.min.y + 15.0), egui::Align2::LEFT_CENTER, name, semibold(11.5), t.text);
    ui.painter().text(pos2(rect.min.x + 10.0, rect.min.y + 31.0), egui::Align2::LEFT_CENTER, sub, regular(10.0), t.text_secondary);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), vec2(12.0, 12.0)), Icon::Chevron, t.icon_secondary);
    resp
}

/// What the catalog stands at, in a sentence.
fn status_line(status: Status, age: Option<Duration>, error: Option<&str>, fits: usize, images: bool) -> String {
    let count = if images { trn("{n} models call tools and read images", fits, &[]) } else { trn("{n} models call tools", fits, &[]) };
    let when = age.map(ago).unwrap_or_default();
    let reason = error.unwrap_or_default();
    match status {
        Status::Idle => tr("The catalog is read when you open the model list.").to_string(),
        Status::Loading => tr("Reading the catalog from OpenRouter…").to_string(),
        Status::Refreshing => trf("{count}. Updating the catalog…", &[("count", &count)]),
        Status::Fresh => trf("{count}. Updated {when}.", &[("count", &count), ("when", &when)]),
        Status::Old => trf("{count}. Updated {when}; refresh to check again.", &[("count", &count), ("when", &when)]),
        Status::StaleAfterError => {
            trf("Could not refresh the catalog ({error}). Showing the list from {when}.", &[("error", &reason), ("when", &when)])
        }
        Status::Failed => trf("Could not read the catalog: {error}", &[("error", &reason)]),
    }
}

/// How long ago, for a catalog's age.
fn ago(age: Duration) -> String {
    let minutes = usize::try_from(age.as_secs() / 60).unwrap_or(usize::MAX);
    if minutes == 0 { tr("just now").to_string() } else { trn("{n} minutes ago", minutes, &[]) }
}

/// "Tools · Images · 1M context" for a row: each capability as the catalog states it.
fn caps_line(m: &CatalogModel) -> String {
    let tools = match m.tools {
        Support::Yes => tr("Tools"),
        Support::No => tr("No tools"),
        Support::Unknown => tr("Tools not stated"),
    };
    let images = match m.images {
        Support::Yes => tr("Images"),
        Support::No => tr("No images"),
        Support::Unknown => tr("Images not stated"),
    };
    let context = match m.context {
        Some(c) => trf("{size} context", &[("size", &openrouter::context_text(c))]),
        None => tr("Context not stated").to_string(),
    };
    format!("{tools} · {images} · {context}")
}

/// "$0.0503 / $0.48", a price the catalog does not state as "Not specified", never as zero.
fn price_pair(m: &CatalogModel) -> String {
    let one = |p: Option<f64>| p.map(openrouter::price_text).unwrap_or_else(|| tr("Not specified").to_string());
    format!("{} / {}", one(m.price_in), one(m.price_out))
}

/// A label with its value at the right.
fn kv(ui: &mut Ui, t: &Tokens, key: &str, value: &str, value_color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).font(regular(10.5)).color(t.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(regular(10.5)).color(value_color));
        });
    });
}

fn support_word(s: Support) -> &'static str {
    match s {
        Support::Yes => tr("Supported"),
        Support::No => tr("Not supported"),
        Support::Unknown => tr("Not stated"),
    }
}

/// What the canvas agent needs, checked against the model.
fn needs_box(ui: &mut Ui, t: &Tokens, m: &CatalogModel, images: bool, fit: Option<Fitness>) {
    ui.label(RichText::new(tr("What the canvas agent needs")).font(semibold(10.5)).color(t.text));
    ui.add_space(2.0);
    let line = |ui: &mut Ui, s: Support, yes: &str, no: &str, unknown: &str| {
        let (mark, text, color) = match s {
            Support::Yes => ("✓", yes, t.success),
            Support::No => ("!", no, t.danger_text),
            Support::Unknown => ("?", unknown, t.text_secondary),
        };
        ui.label(RichText::new(format!("{mark} {text}")).font(regular(10.5)).color(color));
    };
    line(ui, m.tools, tr("Calls tools"), tr("Does not call tools"), tr("Tool calls are not stated"));
    if images {
        line(ui, m.images, tr("Reads canvas images"), tr("Does not read images"), tr("Image input is not stated"));
    }
    if let Some(c) = m.context {
        ui.label(RichText::new(trf("{size} tokens of context", &[("size", &openrouter::thousands(c))])).font(regular(10.5)).color(t.text_secondary));
    }
    if let Some(fit) = fit.filter(|f| f.blocks()) {
        ui.add_space(2.0);
        let text = match fit {
            Fitness::NoTools => tr("The agent cannot use this model."),
            Fitness::NoImages => tr("Images are sent with requests; this model cannot read them."),
            _ => tr("The catalog says this model cannot serve the agent."),
        };
        ui.label(RichText::new(text).font(regular(10.5)).color(t.danger_text));
    }
}

/// The prices, per million tokens.
fn price_box(ui: &mut Ui, t: &Tokens, m: &CatalogModel) {
    ui.label(RichText::new(tr("From price per 1M tokens")).font(semibold(10.5)).color(t.text));
    ui.add_space(2.0);
    let price = |p: Option<f64>| p.map(openrouter::price_text).unwrap_or_else(|| tr("Not specified").to_string());
    kv(ui, t, tr("Input"), &price(m.price_in), t.text);
    kv(ui, t, tr("Output"), &price(m.price_out), t.text);
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(tr("The price can differ by route and context size.")).font(regular(10.0)).color(t.text_secondary)).wrap());
}

// ---- The dialog ----------------------------------------------------------------------------

/// Draw the dialog when it is open and apply what the person did. Called every frame by the
/// Agent tab.
pub(crate) fn show(chat: &mut Chat, ctx: &egui::Context) {
    chat.models.poll();
    let Some(picker) = chat.models.picker.as_ref() else { return };
    let target = picker.target.clone();
    let Some(provider) = chat.agents.providers.iter().find(|p| p.name == target.0 && p.base_url == target.1) else {
        chat.models.picker = None;
        return;
    };
    let favorites = provider.favorites.clone();
    let recent = provider.recent.clone();
    let current = provider.model.clone();
    let vision = provider.vision;
    let status = chat.models.status();
    let age = chat.models.age();
    let error = chat.models.error.clone();
    let t = Tokens::get(ctx);
    let ModelUi { catalog, picker, .. } = &mut chat.models;
    let (Some(p), models) = (picker.as_mut(), catalog.as_ref().map(|c| c.models.as_slice()).unwrap_or_default()) else { return };
    let inputs = Inputs { models, status, error: error.as_deref(), age, favorites: &favorites, recent: &recent, current: &current, vision };
    let out = draw(ctx, &t, p, &inputs);
    match out {
        Outcome::None => {}
        Outcome::Retry => chat.models.refresh(&target.1, ctx),
        Outcome::Favorite(id) => {
            if let Some(p) = chat.agents.providers.iter_mut().find(|p| p.name == target.0 && p.base_url == target.1) {
                openrouter::toggle_favorite(&mut p.favorites, &id);
            }
            chat.save();
        }
        Outcome::Adopt(id) => {
            let model = chat.models.models().iter().find(|m| m.id == id).cloned();
            if let Some(model) = model {
                if let Some(p) = chat.agents.providers.iter_mut().find(|p| p.name == target.0 && p.base_url == target.1) {
                    openrouter::adopt(p, &model);
                }
                chat.push_provider();
                chat.error = None;
            }
            close(chat, ctx);
        }
        Outcome::Close => close(chat, ctx),
    }
}

/// Close the dialog and give the keyboard back to what opened it.
fn close(chat: &mut Chat, ctx: &egui::Context) {
    if let Some(p) = chat.models.picker.take()
        && let Some(id) = p.return_focus
    {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

/// What the dialog shows, read before drawing.
struct Inputs<'a> {
    models: &'a [CatalogModel],
    status: Status,
    error: Option<&'a str>,
    age: Option<Duration>,
    favorites: &'a [String],
    recent: &'a [String],
    /// The model in use now.
    current: &'a str,
    /// The agent is sent canvas screenshots.
    vision: bool,
}

/// The row after `selected` in `rows` in the direction asked, and where the list should scroll to
/// show it.
fn step(p: &mut Picker, models: &[CatalogModel], rows: &[Item], down: bool) {
    let ids: Vec<(usize, &str)> = rows
        .iter()
        .enumerate()
        .filter_map(|(k, r)| match r {
            Item::Model(n) => models.get(*n).map(|m| (k, m.id.as_str())),
            Item::Gone(_) => None,
        })
        .collect();
    let at = ids.iter().position(|(_, id)| Some(*id) == p.selected.as_deref());
    let next = match (at, down) {
        (Some(a), true) => (a + 1).min(ids.len().saturating_sub(1)),
        (Some(a), false) => a.saturating_sub(1),
        (None, _) => 0,
    };
    if let Some((k, id)) = ids.get(next) {
        p.selected = Some((*id).to_string());
        p.scroll_to = scroll_into_view(*k, p.scroll.0, p.scroll.1);
    }
}

/// The scroll offset that brings row `row` into a list scrolled to `offset` and `view` tall;
/// `None` when it is in view already.
fn scroll_into_view(row: usize, offset: f32, view: f32) -> Option<f32> {
    let top = row as f32 * (ROW_H + ROW_GAP);
    let bottom = top + ROW_H;
    if top < offset {
        Some(top)
    } else if bottom > offset + view {
        Some((bottom - view).max(0.0))
    } else {
        None
    }
}

fn draw(ctx: &egui::Context, t: &Tokens, p: &mut Picker, i: &Inputs) -> Outcome {
    let now = Instant::now();
    let text = p.debounce.settled(now).to_string();
    let rows = openrouter::view(
        i.models,
        &Query { text: &text, tab: p.tab, req: &p.req, sort: p.sort },
        &Library { favorites: i.favorites, recent: i.recent },
    );
    if let Some(wait) = p.debounce.pending(now) {
        ctx.request_repaint_after(wait);
    }
    // The arrow keys move through the list unless a menu of the dialog is open.
    if !egui::Popup::is_any_open(ctx) {
        let (down, up) = ctx.input_mut(|inp| {
            (inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
        });
        if down || up {
            step(p, i.models, &rows, down);
        }
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 32.0).clamp(300.0, 860.0);
    let height = (screen.height() - 48.0).clamp(320.0, 640.0);
    let frame =
        egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(28)).inner_margin(Margin::same(24));
    let modal = egui::Modal::new(egui::Id::unique("openrouter_model_picker")).frame(frame).show(ctx, |ui| {
        ui.set_width(width - 48.0);
        let top = ui.next_widget_position().y;
        a11y::container(ui, egui::accesskit::Role::Dialog, tr("Choose a model"));
        let mut out = Outcome::None;
        header(ui, t, &mut out);
        ui.add_space(12.0);
        let enter = search_field(ui, p, ctx);
        ui.add_space(10.0);
        tabs_row(ui, t, p, i, &rows, &text);
        ui.add_space(8.0);
        filters_row(ui, t, p, i);
        ui.add_space(4.0);
        requirement_note(ui, t, p);
        ui.add_space(6.0);
        let body_h = (top + (height - 48.0) - 64.0 - ui.next_widget_position().y).max(120.0);
        ui.horizontal_top(|ui| {
            let narrow = width < NARROW;
            let list_w = if narrow { ui.available_width() } else { (ui.available_width() - DETAIL_W - 16.0).max(160.0) };
            ui.allocate_ui_with_layout(vec2(list_w, body_h), Layout::top_down(Align::Min), |ui| {
                list(ui, t, p, i, &Rows { items: &rows, text: &text, height: body_h }, &mut out);
            });
            if !narrow {
                ui.add_space(16.0);
                ui.allocate_ui_with_layout(vec2(DETAIL_W, body_h), Layout::top_down(Align::Min), |ui| detail(ui, t, p, i));
            }
        });
        ui.add_space(10.0);
        footer(ui, t, p, i, &mut out);
        if enter && matches!(out, Outcome::None) && can_use(p, i) {
            out = Outcome::Adopt(p.selected.clone().unwrap_or_default());
        }
        out
    });
    crate::motion::modal(&modal.response);
    let close = modal.should_close();
    match modal.inner {
        Outcome::None if close => Outcome::Close,
        other => other,
    }
}

fn header(ui: &mut Ui, t: &Tokens, out: &mut Outcome) {
    ui.horizontal(|ui| {
        let resp = ui.label(RichText::new(tr("Choose a model")).font(semibold(15.0)).color(t.text));
        a11y::heading(&resp, tr("Choose a model"), 2);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, Icon::Close, tr("Close")) {
                *out = Outcome::Close;
            }
            // The API provider: the connection, apart from the model provider in each id.
            ui.label(RichText::new("OpenRouter").font(regular(11.0)).color(t.text_secondary));
        });
    });
}

/// The search field, 40 px tall; whether Enter was pressed in it.
fn search_field(ui: &mut Ui, p: &mut Picker, ctx: &egui::Context) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let id = egui::Id::unique("openrouter_model_search");
    let resp = widgets::search_box(ui, rect, id, &mut p.search, tr("Search by name, provider or model ID"));
    a11y::text(&resp, tr("Search models"), &p.search);
    if p.focus_search {
        resp.request_focus();
        p.focus_search = false;
    }
    p.debounce.set(&p.search, Instant::now());
    resp.lost_focus() && ctx.input(|inp| inp.key_pressed(egui::Key::Enter))
}

const TABS: [Tab; 4] = [Tab::Suited, Tab::Favorites, Tab::Recent, Tab::All];

fn tabs_row(ui: &mut Ui, t: &Tokens, p: &mut Picker, i: &Inputs, rows: &[Item], text: &str) {
    ui.horizontal(|ui| {
        let labels = [tr("Suited"), tr("Favorites"), tr("Recent"), tr("All models")];
        // A search looks through the whole catalog, so it shows as that tab.
        let active = if text.trim().is_empty() { TABS.iter().position(|x| *x == p.tab).unwrap_or(0) } else { 3 };
        if let Some(k) =
            ui.allocate_ui(vec2(380.0_f32.min(ui.available_width()), widgets::FIELD_H), |ui| widgets::segmented_text(ui, &labels, active)).inner
        {
            p.tab = TABS.get(k).copied().unwrap_or_default();
            p.search.clear();
            p.debounce.clear();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let n = if text.trim().is_empty() { openrouter::count(i.models, &p.req) } else { rows.len() };
            let line = if text.trim().is_empty() {
                trn("{n} models match the filters", n, &[])
            } else {
                trn("{n} matches for “{query}”", n, &[("query", &text.trim())])
            };
            let resp = ui.label(RichText::new(&line).font(regular(10.5)).color(t.text_secondary));
            a11y::live_status(&resp, &line);
        });
    });
}

/// A toggle that narrows the list.
fn chip(ui: &mut Ui, t: &Tokens, label: &str, on: bool) -> bool {
    let galley = ui.painter().layout_no_wrap(label.to_string(), regular(11.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 36.0, widgets::FIELD_H), Sense::click());
    a11y::toggle(&resp, label, on);
    let fill = if on {
        t.selected_row
    } else if resp.hovered() {
        t.hover
    } else {
        t.field
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    if on {
        ui.painter().rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 12.0, rect.center().y), vec2(11.0, 11.0)), Icon::Check, t.icon);
    }
    ui.painter().galley(pos2(rect.min.x + 22.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    resp.clicked()
}

fn filters_row(ui: &mut Ui, t: &Tokens, p: &mut Picker, i: &Inputs) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if chip(ui, t, tr("Tools"), p.req.tools) {
            p.req.tools = !p.req.tools;
        }
        if chip(ui, t, tr("Images"), p.req.images) {
            p.req.images = !p.req.images;
        }
        context_menu(ui, p);
        budget_menu(ui, p);
        vendor_menu(ui, p, i.models);
        if p.req.has_extra() && widgets::button(ui, tr("Reset filters"), false, true).clicked() {
            p.req = p.req.without_extra();
        }
        if p.tab == Tab::All || !p.search.trim().is_empty() {
            let label = match p.sort {
                Sort::Relevance => tr("Sort: relevance"),
                Sort::PriceIn => tr("Sort: input price"),
                Sort::PriceOut => tr("Sort: output price"),
                Sort::Context => tr("Sort: context"),
                Sort::Newest => tr("Sort: newest"),
            };
            let resp = widgets::dropdown(ui, label, 150.0, None);
            menu_popup(&resp).show(|ui| {
                for (sort, name) in [
                    (Sort::Relevance, tr("Relevance")),
                    (Sort::PriceIn, tr("Input price, lowest first")),
                    (Sort::PriceOut, tr("Output price, lowest first")),
                    (Sort::Context, tr("Context, largest first")),
                    (Sort::Newest, tr("Newest first")),
                ] {
                    if menu_item(ui, &chat::check_mark(p.sort == sort, name), "") {
                        p.sort = sort;
                        ui.close();
                    }
                }
            });
        }
    });
}

fn context_menu(ui: &mut Ui, p: &mut Picker) {
    let label = match p.req.min_context {
        Some(c) => trf("Context {size}+", &[("size", &openrouter::context_text(c))]),
        None => tr("Context").to_string(),
    };
    let resp = widgets::dropdown(ui, &label, 120.0, None);
    menu_popup(&resp).show(|ui| {
        if menu_item(ui, &chat::check_mark(p.req.min_context.is_none(), tr("Any context size")), "") {
            p.req.min_context = None;
            ui.close();
        }
        for size in [32_000u32, 128_000, 200_000, 1_000_000] {
            let label = trf("At least {size}", &[("size", &openrouter::context_text(size))]);
            if menu_item(ui, &chat::check_mark(p.req.min_context == Some(size), &label), "") {
                p.req.min_context = Some(size);
                ui.close();
            }
        }
    });
}

/// The price limits, in dollars per million tokens.
const LIMITS: [f64; 5] = [0.1, 0.5, 1.0, 5.0, 20.0];

fn budget_menu(ui: &mut Ui, p: &mut Picker) {
    let label = if p.req.max_price_in.is_some() || p.req.max_price_out.is_some() { tr("Budget set") } else { tr("Budget") };
    let resp = widgets::dropdown(ui, label, 110.0, None);
    menu_popup(&resp).show(|ui| {
        for (input, title, any) in
            [(true, tr("Input price per 1M tokens"), tr("Any input price")), (false, tr("Output price per 1M tokens"), tr("Any output price"))]
        {
            ui.label(RichText::new(title).font(semibold(10.0)));
            let slot = if input { &mut p.req.max_price_in } else { &mut p.req.max_price_out };
            if menu_item(ui, &chat::check_mark(slot.is_none(), any), "") {
                *slot = None;
                ui.close();
            }
            for limit in LIMITS {
                let label = trf("Up to {price}", &[("price", &openrouter::price_text(limit))]);
                let slot = if input { &mut p.req.max_price_in } else { &mut p.req.max_price_out };
                if menu_item(ui, &chat::check_mark(*slot == Some(limit), &label), "") {
                    *slot = Some(limit);
                    ui.close();
                }
            }
            ui.separator();
        }
    });
}

/// The model provider filter: the vendors the catalog names.
fn vendor_menu(ui: &mut Ui, p: &mut Picker, models: &[CatalogModel]) {
    let label = match &p.req.vendor {
        Some(v) => v.clone(),
        None => tr("Provider").to_string(),
    };
    let resp = widgets::dropdown(ui, &label, 130.0, None);
    menu_popup(&resp).show(|ui| {
        if menu_item(ui, &chat::check_mark(p.req.vendor.is_none(), tr("All providers")), "") {
            p.req.vendor = None;
            ui.close();
        }
        for vendor in openrouter::vendors(models) {
            if menu_item(ui, &chat::check_mark(p.req.vendor.as_deref() == Some(vendor.as_str()), &vendor), "") {
                p.req.vendor = Some(vendor);
                ui.close();
            }
        }
    });
}

/// Said under the filters: what the agent needs, and a warning when a need is off.
fn requirement_note(ui: &mut Ui, t: &Tokens, p: &Picker) {
    let (text, color) = match (p.req.tools, p.req.images) {
        (true, true) => (tr("For canvas work: call tools and read images. More filters are optional."), t.text_secondary),
        (true, false) => (tr("For canvas work: call tools. Reading images is not required."), t.text_secondary),
        (false, _) => (tr("Without tool calls the agent cannot change the canvas. Models without them are listed, but not usable."), t.danger_text),
    };
    ui.add(egui::Label::new(RichText::new(text).font(regular(10.5)).color(color)).wrap());
}

/// What the list shows: the rows, the search that made them and the height it may take.
struct Rows<'a> {
    items: &'a [Item],
    text: &'a str,
    height: f32,
}

fn list(ui: &mut Ui, t: &Tokens, p: &mut Picker, i: &Inputs, r: &Rows, out: &mut Outcome) {
    let (rows, text, height) = (r.items, r.text, r.height);
    let searching = !text.trim().is_empty();
    // Not read yet, or failed with nothing to show.
    if i.models.is_empty() {
        match i.status {
            Status::Failed => {
                ui.label(
                    RichText::new(trf("Could not read the catalog: {error}", &[("error", &i.error.unwrap_or_default())]))
                        .font(regular(11.0))
                        .color(t.danger_text),
                );
                ui.add_space(6.0);
                if widgets::button(ui, tr("Try again"), true, true).clicked() {
                    *out = Outcome::Retry;
                }
            }
            Status::Idle => {
                ui.label(RichText::new(tr("The catalog has not been read yet.")).font(regular(11.0)).color(t.text_secondary));
            }
            _ => {
                ui.horizontal(|ui| {
                    crate::loading::inline_activity(ui);
                    ui.label(RichText::new(tr("Reading the catalog from OpenRouter…")).font(regular(11.0)).color(t.text_secondary));
                });
            }
        }
        return;
    }
    // A list from earlier, or one being renewed: said above it, the rows stay.
    let note = match i.status {
        Status::StaleAfterError => Some(trf(
            "Could not refresh the catalog ({error}). Showing the list from {when}.",
            &[("error", &i.error.unwrap_or_default()), ("when", &i.age.map(ago).unwrap_or_default())],
        )),
        Status::Refreshing => Some(tr("Updating the catalog…").to_string()),
        _ => None,
    };
    if let Some(note) = note {
        ui.horizontal_wrapped(|ui| {
            let resp = ui.add(egui::Label::new(RichText::new(&note).font(regular(10.5)).color(t.text_secondary)).wrap());
            a11y::live_status(&resp, &note);
            if i.status == Status::StaleAfterError && widgets::button(ui, tr("Try again"), false, true).clicked() {
                *out = Outcome::Retry;
            }
        });
        ui.add_space(4.0);
    }
    if rows.is_empty() {
        empty(ui, t, p, searching, text);
        return;
    }
    if !searching && p.tab == Tab::Suited {
        ui.label(RichText::new(tr("Suited for this request")).font(semibold(11.5)).color(t.text));
    } else if !searching && p.tab == Tab::Favorites {
        ui.label(RichText::new(tr("Your favorites")).font(semibold(11.5)).color(t.text));
    } else if !searching && p.tab == Tab::Recent {
        ui.label(RichText::new(tr("Used before")).font(semibold(11.5)).color(t.text));
    }
    ui.add_space(4.0);
    let view_h = (height - ui.min_rect().height() - 28.0).max(60.0);
    let mut area = egui::ScrollArea::vertical().id_salt("openrouter_model_rows").auto_shrink([false, false]).max_height(view_h);
    if let Some(offset) = p.scroll_to.take() {
        area = area.vertical_scroll_offset(offset);
    }
    let width = ui.available_width();
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    let shown = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
        for k in range {
            let Some(item) = rows.get(k) else { continue };
            match item {
                Item::Model(n) => {
                    let Some(m) = i.models.get(*n) else { continue };
                    let selected = p.selected.as_deref() == Some(m.id.as_str());
                    let favorite = i.favorites.contains(&m.id);
                    match row(ui, t, width, m, selected, favorite, i.current == m.id) {
                        RowClick::Select => p.selected = Some(m.id.clone()),
                        RowClick::Star => *out = Outcome::Favorite(m.id.clone()),
                        RowClick::None => {}
                    }
                }
                Item::Gone(id) => {
                    if let RowClick::Star = gone_row(ui, t, width, id) {
                        *out = Outcome::Favorite(id.clone());
                    }
                }
            }
        }
    });
    p.scroll = (shown.state.clamped_offset().y, shown.inner_rect.height());
    ui.add_space(2.0);
    let hint = match (searching, p.tab) {
        (true, _) => tr("Search also finds exact model IDs."),
        (false, Tab::Suited) => tr("Favorites and recent models come first."),
        _ => "",
    };
    if !hint.is_empty() {
        ui.label(RichText::new(hint).font(regular(10.0)).color(t.text_secondary));
    }
}

/// Nothing to list: why, and what the person can do about it.
fn empty(ui: &mut Ui, t: &Tokens, p: &mut Picker, searching: bool, text: &str) {
    let message = if searching {
        trf("No models match “{query}”.", &[("query", &text.trim())])
    } else {
        match p.tab {
            Tab::Favorites => tr("You have no favorites that fit the filters. Star a model to find it here.").to_string(),
            Tab::Recent => tr("No model used before fits the filters.").to_string(),
            Tab::Suited | Tab::All => tr("No model fits these requirements.").to_string(),
        }
    };
    let resp = ui.add(egui::Label::new(RichText::new(&message).font(regular(11.0)).color(t.text)).wrap());
    a11y::live_status(&resp, &message);
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if searching && widgets::button(ui, tr("Clear search"), false, true).clicked() {
            p.search.clear();
            p.debounce.clear();
        }
        if p.req.has_extra() && widgets::button(ui, tr("Reset filters"), false, true).clicked() {
            p.req = p.req.without_extra();
        }
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr("The capabilities the agent needs stay on until you switch them off above.")).font(regular(10.0)).color(t.text_secondary),
    );
}

enum RowClick {
    None,
    Select,
    Star,
}

/// One model of the list.
fn row(ui: &mut Ui, t: &Tokens, width: f32, m: &CatalogModel, selected: bool, favorite: bool, in_use: bool) -> RowClick {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    let star_rect = Rect::from_center_size(pos2(rect.max.x - 22.0, rect.center().y), vec2(26.0, 26.0));
    let star = ui.interact(star_rect, resp.id.with("star"), Sense::click());
    let fill = if selected {
        t.selected_row
    } else if resp.hovered() {
        t.hover
    } else {
        t.panel
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, if selected { t.border_strong } else { t.border }),
        egui::StrokeKind::Inside,
    );
    // The radio: a ring, filled when chosen.
    let radio = pos2(rect.min.x + 18.0, rect.center().y);
    ui.painter().circle_stroke(radio, 7.0, Stroke::new(1.0, t.border_strong));
    if selected {
        ui.painter().circle_filled(radio, 3.5, t.text);
    }
    let price_w = 128.0;
    let text_x = rect.min.x + 36.0;
    let room = (rect.max.x - price_w - 44.0 - text_x).max(40.0);
    let name = if in_use { trf("{name} (in use)", &[("name", &m.name)]) } else { m.name.clone() };
    let name_shown = widgets::elide_font(ui, &name, room, semibold(12.0));
    let id_shown = widgets::elide_middle_font(ui, &m.id, room, regular(10.0));
    let caps = caps_line(m);
    let caps_shown = widgets::elide_font(ui, &caps, room, regular(10.0));
    ui.painter().text(pos2(text_x, rect.min.y + 14.0), egui::Align2::LEFT_CENTER, name_shown, semibold(12.0), t.text);
    ui.painter().text(pos2(text_x, rect.min.y + 30.0), egui::Align2::LEFT_CENTER, id_shown, regular(10.0), t.text_secondary);
    ui.painter().text(pos2(text_x, rect.min.y + 46.0), egui::Align2::LEFT_CENTER, caps_shown, regular(10.0), t.text_secondary);
    let price = price_pair(m);
    let price_x = rect.max.x - 44.0;
    let price_shown = widgets::elide_font(ui, &price, price_w, semibold(11.0));
    ui.painter().text(pos2(price_x, rect.min.y + 22.0), egui::Align2::RIGHT_CENTER, price_shown, semibold(11.0), t.text);
    ui.painter().text(pos2(price_x, rect.min.y + 38.0), egui::Align2::RIGHT_CENTER, tr("In / Out · per 1M"), regular(9.5), t.text_secondary);
    paint_star(ui, star_rect, favorite, crate::anim::mix(t.icon_secondary, t.text, crate::anim::hover(ui, &star, true)));
    let label = format!("{name}, {}, {}, {}", m.id, caps, price);
    a11y::list_item(&resp, &label, selected);
    a11y::toggle(&star, &trf("Favorite {name}", &[("name", &m.name)]), favorite);
    let star = star.on_hover_text(if favorite { tr("Remove from favorites") } else { tr("Add to favorites") });
    if star.clicked() {
        RowClick::Star
    } else if resp.clicked() {
        RowClick::Select
    } else {
        RowClick::None
    }
}

/// A favorite or recent model the catalog no longer lists: said so, never chosen.
fn gone_row(ui: &mut Ui, t: &Tokens, width: f32, id: &str) -> RowClick {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let star_rect = Rect::from_center_size(pos2(rect.max.x - 22.0, rect.center().y), vec2(26.0, 26.0));
    let star = ui.interact(star_rect, resp.id.with("star"), Sense::click());
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let room = (rect.width() - 80.0).max(40.0);
    let shown = widgets::elide_middle_font(ui, id, room, semibold(11.5));
    ui.painter().text(pos2(rect.min.x + 16.0, rect.min.y + 22.0), egui::Align2::LEFT_CENTER, shown, semibold(11.5), t.text_secondary);
    ui.painter().text(
        pos2(rect.min.x + 16.0, rect.min.y + 42.0),
        egui::Align2::LEFT_CENTER,
        tr("No longer listed by OpenRouter"),
        regular(10.0),
        t.danger_text,
    );
    paint_star(ui, star_rect, true, crate::anim::mix(t.icon_secondary, t.text, crate::anim::hover(ui, &star, true)));
    a11y::list_item(&resp, &trf("{model}, no longer listed by OpenRouter", &[("model", &id)]), false);
    a11y::toggle(&star, &trf("Favorite {name}", &[("name", &id)]), true);
    let star = star.on_hover_text(tr("Remove from favorites"));
    if star.clicked() { RowClick::Star } else { RowClick::None }
}

/// The star: an outline, with its middle filled for a favorite.
fn paint_star(ui: &Ui, rect: Rect, on: bool, color: egui::Color32) {
    let glyph = Rect::from_center_size(rect.center(), vec2(16.0, 16.0));
    if on {
        let c = pos2(glyph.center().x, glyph.min.y + 8.6);
        let points: Vec<egui::Pos2> = (0..5)
            .map(|k| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (2.0 * k as f32 + 1.0) / 5.0;
                pos2(c.x + 2.7 * a.cos(), c.y + 2.7 * a.sin())
            })
            .collect();
        ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    icons::paint(ui.painter(), glyph, Icon::Star, color);
}

/// The model chosen in the list, in full.
fn detail(ui: &mut Ui, t: &Tokens, p: &Picker, i: &Inputs) {
    egui::Frame::NONE.fill(t.bg).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).show(
        ui,
        |ui| {
            ui.set_width(DETAIL_W - 30.0);
            let shown = p.selected.as_deref().or((!i.current.is_empty()).then_some(i.current));
            let Some(m) = shown.and_then(|id| i.models.iter().find(|m| m.id == id)) else {
                ui.label(RichText::new(tr("Select a model to see what it can do and costs.")).font(regular(10.5)).color(t.text_secondary));
                return;
            };
            ui.label(RichText::new(tr("Selected model")).font(regular(10.0)).color(t.text_secondary));
            ui.add_space(2.0);
            let name = ui.add(egui::Label::new(RichText::new(&m.name).font(semibold(15.0)).color(t.text)).wrap());
            a11y::heading(&name, &m.name, 3);
            ui.add(egui::Label::new(RichText::new(&m.id).font(regular(10.0)).color(t.text_secondary)).wrap());
            ui.add_space(6.0);
            widgets::separator(ui);
            ui.add_space(4.0);
            kv(ui, t, tr("Tools"), support_word(m.tools), t.text);
            kv(ui, t, tr("Canvas images"), support_word(m.images), t.text);
            let context =
                m.context.map(|c| trf("{size} tokens", &[("size", &openrouter::thousands(c))])).unwrap_or_else(|| tr("Not stated").to_string());
            kv(ui, t, tr("Context"), &context, t.text);
            if let Some(out) = m.max_output {
                kv(ui, t, tr("Longest answer"), &trf("{size} tokens", &[("size", &openrouter::thousands(out))]), t.text);
            }
            if !m.vendor.is_empty() {
                kv(ui, t, tr("Model provider"), &m.vendor, t.text);
            }
            ui.add_space(6.0);
            ui.label(RichText::new(tr("From price per 1M tokens")).font(semibold(10.5)).color(t.text));
            let price = |v: Option<f64>| v.map(openrouter::price_text).unwrap_or_else(|| tr("Not specified").to_string());
            kv(ui, t, tr("Input"), &price(m.price_in), t.text);
            kv(ui, t, tr("Output"), &price(m.price_out), t.text);
            ui.add_space(6.0);
            let (says, color) = verdict(t, m, i.vision, p.req.images);
            ui.add(egui::Label::new(RichText::new(says).font(regular(10.5)).color(color)).wrap());
            ui.add_space(4.0);
            let mut notes = vec![tr("The price can differ by route and context size.").to_string()];
            if m.price_varies {
                notes.push(tr("This model lists several prices, for example by context size. The default price is shown.").to_string());
            }
            if let Some(date) = &m.expires {
                notes.push(trf("OpenRouter may remove this model after {date}.", &[("date", date)]));
            }
            notes.push(tr("OpenRouter sends the request on to an inference provider, which can have its own price and limits.").to_string());
            for note in notes {
                ui.add(egui::Label::new(RichText::new(note).font(regular(10.0)).color(t.text_secondary)).wrap());
                ui.add_space(2.0);
            }
        },
    );
}

/// Whether the model suits the canvas agent, in words.
fn verdict(t: &Tokens, m: &CatalogModel, vision: bool, wants_images: bool) -> (&'static str, egui::Color32) {
    match fitness_of(m, vision || wants_images) {
        Fitness::Fine => (tr("Fits what your canvas agent needs."), t.success),
        Fitness::ToolsUnknown | Fitness::ImagesUnknown => {
            (tr("The catalog does not say everything the agent needs; it may not work."), t.text_secondary)
        }
        Fitness::NoImages => (tr("This model cannot read images, so image reading is switched off if you use it."), t.text_secondary),
        Fitness::NoText => (tr("The agent cannot use this model: it does not answer in text."), t.danger_text),
        Fitness::NoTools | Fitness::Missing => (tr("The agent cannot use this model: it cannot call tools."), t.danger_text),
    }
}

/// [`openrouter::fitness`] for one model that is at hand.
fn fitness_of(m: &CatalogModel, images: bool) -> Fitness {
    openrouter::fitness(std::slice::from_ref(m), &m.id, images)
}

/// Whether "Use model" applies: a model other than the one in use, which can serve the agent.
fn can_use(p: &Picker, i: &Inputs) -> bool {
    let Some(id) = p.selected.as_deref().filter(|id| *id != i.current) else { return false };
    i.models.iter().find(|m| m.id == id).is_some_and(|m| !matches!(fitness_of(m, false), Fitness::NoTools | Fitness::NoText))
}

fn footer(ui: &mut Ui, t: &Tokens, p: &Picker, i: &Inputs, out: &mut Outcome) {
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(RichText::new(tr("Your choice changes only when you use the model.")).font(regular(10.5)).color(t.text_secondary))
                .wrap(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, tr("Use model"), true, can_use(p, i)).clicked() {
                *out = Outcome::Adopt(p.selected.clone().unwrap_or_default());
            }
            if widgets::button(ui, tr("Cancel"), false, true).clicked() {
                *out = Outcome::Close;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_keys_keep_the_chosen_row_in_view() {
        let step = ROW_H + ROW_GAP;
        // In view: nothing to do.
        assert_eq!(scroll_into_view(1, 0.0, 300.0), None);
        // Below the view: scrolled so that the row's bottom edge is the view's.
        let below = scroll_into_view(10, 0.0, 300.0).expect("scrolls down");
        assert!(below > 0.0 && 10.0 * step + ROW_H - below <= 300.0 + 0.01);
        // Above the view: scrolled to the row's top.
        assert_eq!(scroll_into_view(2, 400.0, 300.0), Some(2.0 * step));
    }
}
