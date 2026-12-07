//! The Fonts window (RSB-112), Text ▸ Fonts: the families installed on this computer and where each
//! comes from (Installed), the font store to search and download from (Font store), and the user's
//! own font files to add (Add fonts). Everything it changes goes through the engine's `font.*`
//! commands (`font.add`, `font.forget`, `font.remove`, `font.download`), so the CLI and MCP do the
//! same; what it shows it reads through the engine's `fonts::manager`. Downloaded fonts are removed
//! from Reißbrett's font cache; the user's own fonts stay where they are and are only taken off the
//! list.
//!
//! Downloading is the user's decision, in this window as in Missing fonts: the first Download asks
//! to turn it on (the setting every Craft app shares), and nothing is requested before that.
//!
//! The Installed tab also offers **Embed in document** for the selected family (RSB-113): it is
//! optional and never on by itself, runs `font.embed` or `font.unembed`, says how much larger the
//! file gets, and is not offered (with the reason) for a font whose licence flags forbid embedding
//! it or that is built into the app.
//!
//! The browser has the same window (RSB-114): fonts are downloaded into the browser's storage, the
//! user's own font files are uploaded (a file picker, no folders) and kept there too, and Remove
//! deletes both kinds. It reads `fonts::web_manager` where the desktop reads `fonts::manager`.

use std::collections::BTreeSet;

use egui::{CornerRadius, Id, RichText, Sense, vec2};
use reissbrett_engine::fonts::embed::{self, Refusal};
use reissbrett_engine::fonts::listing::{Found, Info, Installed, Origin};
#[cfg(not(target_arch = "wasm32"))]
use reissbrett_engine::fonts::manager;
#[cfg(target_arch = "wasm32")]
use reissbrett_engine::fonts::web_manager as manager;
use reissbrett_engine::fonts::{Download, allow_downloads, downloads, downloads_allowed};
use reissbrett_text::fontfile::{Embedding, EmbeddingRights};
use serde_json::{Value, json};

use crate::FigApp;
use crate::dialogs::{FONTS_AT, inset_box, tab_strip, top_window};
use crate::i18n::{tr, tr_noop, trf, trn};
use crate::theme::{Tokens, regular, semibold};
use crate::{a11y, widgets};

/// The most families the font store list shows at once; the search narrows it.
const SHOWN: usize = 100;
const WIDTH: f32 = 520.0;
const LIST_H: f32 = 220.0;
/// A family's row: as tall as a control.
const ROW_H: f32 = 28.0;
/// The most the selected family's details take before they scroll.
const DETAILS_H: f32 = 240.0;
/// The browser keeps fonts in its own storage and takes uploads instead of paths.
const WEB: bool = cfg!(target_arch = "wasm32");

/// The Fonts window's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Installed,
    Store,
    Add,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Installed, Tab::Store, Tab::Add];

    pub fn id(self) -> &'static str {
        match self {
            Tab::Installed => "installed",
            Tab::Store => "store",
            Tab::Add => "add",
        }
    }

    fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == s).unwrap_or_default()
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Installed => tr("Installed"),
            Tab::Store => tr("Font store"),
            Tab::Add => tr("Add fonts"),
        }
    }
}

/// The Fonts window's state.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub tab: Tab,
    /// The Installed tab's search.
    pub query: String,
    /// The Font store tab's search.
    pub store_query: String,
    all: Vec<Installed>,
    found: Vec<Found>,
    total: usize,
    /// The family whose details the Installed tab shows.
    selected: Option<String>,
    info: Option<Info>,
    /// What embedding the selected family offers (bytes it adds), or why it is not offered.
    offer: Option<Result<u64, String>>,
    /// The family waiting for the user to confirm its removal.
    confirm_remove: Option<String>,
    /// The family whose Download asks the user to turn downloading on.
    pub(crate) consent: Option<String>,
    /// What the last Add fonts did, one line per file: (text, a warning).
    added: Vec<(String, bool)>,
    /// Families downloading as of the last frame: when this changes, the lists are read again.
    running: BTreeSet<String>,
    /// The lists are read again in the next frame.
    stale: bool,
    /// What the lists were read at: the installed fonts' generation and the open document's
    /// embedded fonts (files, bytes). When either differs, something outside this window changed
    /// them (`font.forget`, `file.open`, the control channel) and the lists are read again.
    seen: Option<(u64, usize, u64)>,
    store_stale: bool,
    /// The window was just opened or asked for again: it comes to the front and the keyboard moves
    /// to its first control (rule 21: a dialog opened from a menu must not leave the keyboard behind).
    focus: bool,
}

impl Shown {
    pub fn new(tab: Tab) -> Self {
        Self { tab, stale: true, store_stale: true, focus: true, ..Self::default() }
    }

    pub fn inspect(&self) -> Value {
        json!({
            "tab": self.tab.id(),
            "installed": self.all.iter().filter(|f| matches(&f.family, &self.query)).map(|f| json!({
                "family": f.family, "sources": f.origins.iter().map(|o| o.name()).collect::<Vec<_>>(), "removable": f.removable(),
            })).collect::<Vec<_>>(),
            "store": self.found.iter().map(|f| json!({"family": f.family, "source": f.source, "installed": f.installed})).collect::<Vec<_>>(),
            "storeTotal": self.total,
            "selected": self.selected,
            "embedOffer": self.offer.as_ref().map(|o| match o {
                Ok(bytes) => json!({"bytes": bytes}),
                Err(why) => json!({"refused": why}),
            }),
            "confirmRemove": self.confirm_remove,
            "consent": self.consent,
            "added": self.added.iter().map(|(t, warn)| json!({"text": t, "warning": warn})).collect::<Vec<_>>(),
        })
    }
}

fn matches(family: &str, query: &str) -> bool {
    family.to_lowercase().contains(&query.trim().to_lowercase())
}

/// `dialog.fonts` (Text ▸ Fonts, `font.manager`): open the window on `tab`.
pub fn request(app: &mut FigApp, tab: &str) {
    let tab = Tab::parse(tab);
    match app.ui.fonts.as_mut() {
        Some(shown) => {
            shown.tab = tab;
            shown.focus = true;
        }
        None => app.ui.fonts = Some(Shown::new(tab)),
    }
}

/// What the user did in the window this frame.
enum Action {
    Close,
    Select(String),
    ConfirmRemove(String),
    Remove(String),
    CancelRemove,
    /// Stop using the font files and folders the user added (the paths `font.add` was given).
    Forget(Vec<String>),
    Download(String),
    /// Embed the family's font files in the open document (`font.embed`).
    Embed(String),
    /// Take them out again (`font.unembed`).
    Unembed(String),
    Consent(bool),
    PickFiles,
    PickFolder,
}

/// The Fonts window's id (which layer it is drawn in).
pub(crate) fn window_id() -> Id {
    Id::unique("fonts_window")
}

pub fn show(app: &mut FigApp, ctx: &egui::Context) {
    let Some(mut shown) = app.ui.fonts.take() else { return };
    if shown.focus {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, window_id()));
    }
    let embedding = EmbedView::of(app, shown.selected.as_deref());
    refresh(&mut shown, ctx, &embedding);
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut action = None;
    let window = top_window(tr("Fonts"), ctx, FONTS_AT).id(window_id()).open(&mut open).show(ctx, |ui| action = body(ui, &t, &mut shown, &embedding));
    crate::dialogs::name_close_button(ctx, egui::LayerId::new(egui::Order::Middle, window_id()), window.map(|w| w.response.rect), tr("Fonts"));
    let close = !open || matches!(action, Some(Action::Close));
    if !close {
        app.ui.fonts = Some(shown);
    }
    if let Some(action) = action.filter(|_| !close) {
        act(app, action);
    }
}

/// Read the lists again when something changed them, and keep the window repainting while a
/// download runs.
fn refresh(shown: &mut Shown, ctx: &egui::Context, embedding: &EmbedView) {
    let now = (reissbrett_text::layout_generation(), embedding.files, embedding.total);
    if shown.seen != Some(now) {
        // The installed fonts or the document's embedded fonts changed, from here or not.
        shown.seen = Some(now);
        shown.stale = true;
    }
    let jobs = downloads();
    let running: BTreeSet<String> = jobs.iter().filter(|(_, d)| matches!(d, Download::Running { .. })).map(|(f, _)| f.to_lowercase()).collect();
    if running != shown.running {
        // A download ended (the family is installed now) or began.
        shown.running = running;
        shown.stale = true;
        shown.store_stale = true;
    }
    if !shown.running.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    // The system's fonts are indexed in the background: the list waits for them.
    if shown.stale && reissbrett_text::installed_fonts_known() {
        shown.all = manager::installed("");
        shown.info = shown.selected.as_deref().and_then(|f| manager::info(f).ok());
        shown.offer = shown.info.as_ref().map(offer);
        if shown.info.is_none() {
            shown.selected = None;
        }
        shown.stale = false;
    }
    if shown.store_stale {
        (shown.total, shown.found) = manager::search(&shown.store_query, SHOWN);
        shown.store_stale = false;
    }
}

fn body(ui: &mut egui::Ui, t: &Tokens, shown: &mut Shown, embedding: &EmbedView) -> Option<Action> {
    ui.set_width(WIDTH);
    let mut focus = std::mem::take(&mut shown.focus);
    let mut tab = shown.tab;
    tab_strip(ui, t, &Tab::ALL, Tab::label, &mut tab);
    shown.tab = tab;
    ui.add_space(8.0);
    let mut action = match tab {
        Tab::Installed => installed_tab(ui, t, shown, embedding, &mut focus),
        Tab::Store => store_tab(ui, t, shown, &mut focus),
        Tab::Add => add_tab(ui, t, shown, &mut focus),
    };
    if shown.consent.is_some()
        && let Some(allow) = crate::dialogs::missing_fonts::consent_prompt(ui, t)
    {
        action = Some(Action::Consent(allow));
    }
    ui.add_space(16.0);
    if widgets::button(ui, tr("Close"), false, true).clicked() {
        action = Some(Action::Close);
    }
    action
}

/// A search field named for screen readers; whether its text changed. It takes the keyboard when
/// `focus` is asked for (and clears it).
fn search_field(ui: &mut egui::Ui, id: &str, text: &mut String, name: &str, focus: &mut bool) -> bool {
    let (field, _) = ui.allocate_exact_size(vec2(WIDTH, widgets::FIELD_H), Sense::hover());
    let resp = widgets::search_box(ui, field, Id::unique(id), text, tr("Search"));
    if std::mem::take(focus) {
        resp.request_focus();
    }
    a11y::text(&resp, name, text);
    resp.changed()
}

fn origin_label(o: Origin) -> &'static str {
    match o {
        Origin::Own => tr("Added by you"),
        Origin::Store => tr("Downloaded"),
        Origin::Upload => tr("Uploaded by you"),
        Origin::System => tr("System"),
        Origin::BuiltIn => tr("Built in"),
        Origin::Session => tr("This session only"),
        Origin::Document => tr("In document"),
    }
}

/// The names of a family's font files, each once: the same file name from two folders (an added
/// font that the system has too) is one name in the list.
pub(crate) fn file_names(files: &[reissbrett_engine::fonts::listing::FileInfo]) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for f in files {
        if !names.contains(&f.name.as_str()) {
            names.push(&f.name);
        }
    }
    names
}

/// Only the open document provides the family: no other copy is installed here.
fn only_in_document(origins: &[Origin]) -> bool {
    origins == [Origin::Document]
}

const ONLY_HERE: &str =
    tr_noop("This family comes only from this document. Unchecking \"Embed in document\" removes it, and the document would then lack the font.");

fn origins_text(origins: &[Origin]) -> String {
    origins.iter().map(|o| origin_label(*o)).collect::<Vec<_>>().join(", ")
}

fn installed_tab(ui: &mut egui::Ui, t: &Tokens, shown: &mut Shown, embedding: &EmbedView, focus: &mut bool) -> Option<Action> {
    let mut action = None;
    search_field(ui, "fonts_installed_search", &mut shown.query, tr("Search installed fonts"), focus);
    ui.add_space(8.0);
    if shown.stale {
        ui.label(tr("Checking the fonts installed on this computer…"));
        return action;
    }
    let rows: Vec<&Installed> = shown.all.iter().filter(|f| matches(&f.family, &shown.query)).collect();
    if rows.is_empty() {
        ui.label(RichText::new(tr("No installed font matches")).color(t.text_secondary));
    } else {
        // The count, read out when a search changes it.
        let count = trn("{n} families", rows.len(), &[]);
        let resp = ui.label(RichText::new(&count).font(regular(11.0)).color(t.text_secondary));
        a11y::live_status(&resp, &count);
        ui.add_space(2.0);
    }
    egui::ScrollArea::vertical().id_salt("fonts_installed").max_height(LIST_H).auto_shrink([false, true]).show_rows(
        ui,
        ROW_H,
        rows.len(),
        |ui, range| {
            for f in rows.iter().skip(range.start).take(range.len()) {
                let on = shown.selected.as_deref() == Some(f.family.as_str());
                let origins = origins_text(&f.origins);
                let text = format!("{}  ·  {origins}", f.family);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                a11y::list_item(&resp, &text, on);
                if on || resp.hovered() {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
                }
                a11y::ring_around(ui, r, &resp);
                ui.painter().text(r.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &f.family, regular(12.0), t.text);
                ui.painter().text(r.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, &origins, regular(11.0), t.text_secondary);
                if resp.clicked() {
                    action = Some(Action::Select(f.family.clone()));
                }
            }
        },
    );
    if let Some(info) = &shown.info {
        ui.add_space(8.0);
        let row = shown.all.iter().find(|f| f.family == info.family);
        // A box of its own that scrolls when the family has a lot to say, so the window stays on screen.
        inset_box(ui, t, |ui| {
            egui::ScrollArea::vertical().id_salt("fonts_details").max_height(DETAILS_H).auto_shrink([false, true]).show(ui, |ui| {
                if let Some(a) = details(ui, t, info, shown.confirm_remove.as_deref(), row, embedding, shown.offer.as_ref()) {
                    action = Some(a);
                }
            });
        });
    }
    action
}

/// What the font manager knows about the selected family, Remove for a downloaded one and Stop using
/// for one the user added.
fn details(
    ui: &mut egui::Ui,
    t: &Tokens,
    info: &Info,
    confirm: Option<&str>,
    row: Option<&Installed>,
    view: &EmbedView,
    offer: Option<&Result<u64, String>>,
) -> Option<Action> {
    let mut action = None;
    ui.label(RichText::new(&info.family).font(semibold(12.0)));
    let styles = trn("{n} styles", info.styles.len(), &[]);
    let mut line = format!("{}  ·  {styles}", origins_text(&info.origins));
    if let Some(license) = &info.license {
        line.push_str(&format!("  ·  {}", trf("License: {license}", &[("license", license)])));
    }
    ui.label(RichText::new(line).color(t.text_secondary).font(regular(11.0)));
    if let Some(rights) = &info.rights {
        let (text, warn) = embedding_text(rights);
        let color = if warn { t.danger_text } else { t.text_secondary };
        ui.add(egui::Label::new(RichText::new(text).color(color).font(regular(11.0))).wrap());
    }
    if !info.files.is_empty() {
        let names = file_names(&info.files);
        let more = if info.more_files { "…" } else { "" };
        ui.add(egui::Label::new(RichText::new(format!("{}{more}", names.join(", "))).color(t.text_tertiary).font(regular(11.0))).wrap());
    }
    if let Some(a) = embed_section(ui, t, &info.family, view, offer, only_in_document(&info.origins)) {
        action = Some(a);
    }
    ui.add_space(6.0);
    let removable = row.is_some_and(Installed::removable);
    if let Some(row) = row.filter(|r| r.forgettable()) {
        let paths: Vec<String> = row.user_paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        ui.add(egui::Label::new(RichText::new(paths.join(", ")).color(t.text_tertiary).font(regular(11.0))).wrap());
        if widgets::button(ui, &trf("Stop using {family}", &[("family", &info.family)]), false, true).clicked() {
            action = Some(Action::Forget(paths));
        }
        ui.label(
            RichText::new(tr("The font files stay where they are; only the list of added fonts changes."))
                .color(t.text_secondary)
                .font(regular(11.0)),
        );
    }
    if !removable {
        if only_in_document(&info.origins) {
            // The checkbox's own warning says this already while the font is embedded.
            if view.embedded.is_none() || !view.doc {
                ui.add(egui::Label::new(RichText::new(tr(ONLY_HERE)).color(t.text_secondary).font(regular(11.0))).wrap());
            }
        } else if !row.is_some_and(Installed::forgettable) {
            ui.label(RichText::new(tr("System and built-in fonts can't be removed here.")).color(t.text_secondary).font(regular(11.0)));
        }
    } else if confirm == Some(info.family.as_str()) {
        let text = if WEB {
            trf("Remove {family} from this browser? Text that uses it is drawn in another font.", &[("family", &info.family)])
        } else {
            trf("Remove {family} from this computer? Text that uses it is drawn in another font.", &[("family", &info.family)])
        };
        ui.add(egui::Label::new(RichText::new(text).font(regular(11.0)).color(t.text)).wrap());
        ui.horizontal(|ui| {
            if widgets::button(ui, tr("Remove"), true, true).clicked() {
                action = Some(Action::Remove(info.family.clone()));
            }
            if widgets::button(ui, tr("Cancel"), false, true).clicked() {
                action = Some(Action::CancelRemove);
            }
        });
    } else if widgets::button(ui, tr("Remove…"), false, true).clicked() {
        action = Some(Action::ConfirmRemove(info.family.clone()));
    }
    action
}

/// What the Installed tab shows about embedding the selected family in the open document.
#[derive(Clone, Debug, Default)]
struct EmbedView {
    /// A document is open to embed in.
    doc: bool,
    /// The bytes of the selected family's files in the document (`None`: not embedded).
    embedded: Option<u64>,
    /// The files and bytes of all the fonts the document embeds.
    files: usize,
    total: u64,
}

impl EmbedView {
    fn of(app: &FigApp, family: Option<&str>) -> Self {
        let Ok(doc) = app.session.doc() else { return Self::default() };
        let fonts = &doc.embedded_fonts;
        let embedded = family.filter(|f| fonts.has_family(f)).map(|f| fonts.for_family(f).map(|x| x.bytes.len() as u64).sum());
        Self { doc: true, embedded, files: fonts.len(), total: fonts.total_bytes() }
    }
}

/// A size for a person, in the user's language.
fn size_text(bytes: u64) -> String {
    let kb = bytes.div_ceil(1 << 10);
    if kb < 1024 { trf("{kb} KB", &[("kb", &kb)]) } else { trf("{mb} MB", &[("mb", &bytes.div_ceil(1 << 20))]) }
}

/// What embedding the family offers: the bytes it adds, or why it is not offered. The licence
/// flags are the font's own (`fsType`): a font that forbids embedding is not offered.
fn offer(info: &Info) -> Result<u64, String> {
    match embed::plan(&info.family) {
        Ok(plan) => Ok(plan.bytes()),
        Err(Refusal::BuiltIn) => Err(tr("This font is built into Reißbrett and every copy has it: there is nothing to embed.").to_string()),
        Err(Refusal::NotInstalled) => Err(tr("This family isn't installed here, so there is no font file to embed.").to_string()),
        Err(Refusal::Limit(why)) => Err(trf("Embedding this font would pass a limit of the document: {why}", &[("why", &why)])),
        Err(Refusal::Licence(_)) => Err(match info.rights.as_ref().map(|r| (r.embedding, r.bitmap_only)) {
            Some((Embedding::Restricted, _)) => tr("The licence forbids embedding this font in a document, so it is not offered.").to_string(),
            Some((Embedding::PreviewPrint, _)) => {
                tr("The licence allows embedding this font to view and print only, and a design file is opened to be edited, so it is not offered.")
                    .to_string()
            }
            _ => {
                tr("The licence allows embedding only bitmaps of this font's glyphs, which a document cannot use, so it is not offered.").to_string()
            }
        }),
    }
}

/// Embed in document (RSB-113): a checkbox for the selected family, never on by itself, and a line
/// that says what embedding does to the file. A family that cannot be embedded gets the reason
/// instead of the checkbox. Not shown without an open document.
fn embed_section(
    ui: &mut egui::Ui,
    t: &Tokens,
    family: &str,
    view: &EmbedView,
    offer: Option<&Result<u64, String>>,
    only_here: bool,
) -> Option<Action> {
    if !view.doc {
        return None;
    }
    let mut action = None;
    ui.add_space(6.0);
    let line = match (view.embedded, offer) {
        (Some(_), _) | (None, Some(Ok(_))) => {
            if widgets::checkbox(ui, view.embedded.is_some(), tr("Embed in document")) {
                action = Some(if view.embedded.is_some() { Action::Unembed(family.to_string()) } else { Action::Embed(family.to_string()) });
            }
            match (view.embedded, offer) {
                (Some(bytes), _) => trf("Embedded: {size} of font files travel with this file.", &[("size", &size_text(bytes))]),
                (None, Some(Ok(bytes))) => trf(
                    "Not embedded. Embedding adds about {size} to the file, so it can be opened where this font is not installed.",
                    &[("size", &size_text(*bytes))],
                ),
                _ => String::new(),
            }
        }
        (None, Some(Err(why))) => why.clone(),
        (None, None) => String::new(),
    };
    if !line.is_empty() {
        let warn = matches!(offer, Some(Err(_))) && view.embedded.is_none();
        let resp =
            ui.add(egui::Label::new(RichText::new(&line).color(if warn { t.danger_text } else { t.text_secondary }).font(regular(11.0))).wrap());
        // A change made from the keyboard or away from it is read out.
        a11y::live_status(&resp, &line);
    }
    if only_here && view.embedded.is_some() {
        // Unchecking leaves the document without this font: said where the box is, in words.
        let warning =
            tr("No other copy of this font is installed here. If you uncheck this, the document loses it and its text is drawn in another font.");
        let resp = ui.add(egui::Label::new(RichText::new(warning).color(t.danger_text).font(regular(11.0))).wrap());
        a11y::label(&resp, warning);
    }
    if view.files > 0 {
        ui.label(
            RichText::new(trn("This document embeds {n} font files ({size}).", view.files, &[("size", &size_text(view.total))]))
                .color(t.text_secondary)
                .font(regular(11.0)),
        );
    }
    action
}

/// What a font's licence flags say about the PDF and SVG exports that carry its glyphs, and
/// whether that is a warning (said in words, not only in colour).
fn embedding_text(r: &EmbeddingRights) -> (&'static str, bool) {
    match r.embedding {
        Embedding::Restricted => (tr("The licence forbids embedding this font: a PDF or SVG export that carries its glyphs may break it."), true),
        Embedding::PreviewPrint => (tr("The licence allows embedding this font to view and print only."), true),
        _ if r.bitmap_only => (tr("The licence allows embedding only bitmaps of this font's glyphs."), true),
        _ if r.no_subsetting => (tr("The licence allows embedding the whole font only, not a subset of its glyphs."), true),
        Embedding::Allowed => (tr("The licence allows embedding this font in exports."), false),
        Embedding::Unflagged => (tr("This font has no licence flags: nothing in the file forbids embedding it."), false),
    }
}

fn store_tab(ui: &mut egui::Ui, t: &Tokens, shown: &mut Shown, focus: &mut bool) -> Option<Action> {
    let mut action = None;
    if search_field(ui, "fonts_store_search", &mut shown.store_query, tr("Search the font store"), focus) {
        shown.store_stale = true;
    }
    ui.add_space(4.0);
    if !downloads_allowed() {
        ui.add(
            egui::Label::new(
                RichText::new(tr("Downloading fonts is off until you allow it. Download asks first.")).color(t.text_secondary).font(regular(11.0)),
            )
            .wrap(),
        );
    }
    ui.add_space(4.0);
    if shown.found.is_empty() {
        ui.label(RichText::new(tr("No font in the store matches")).color(t.text_secondary));
    }
    let jobs = downloads();
    egui::ScrollArea::vertical().id_salt("fonts_store").max_height(LIST_H + 40.0).auto_shrink([false, true]).show(ui, |ui| {
        for f in &shown.found {
            let job = jobs.iter().find(|(name, _)| name.eq_ignore_ascii_case(&f.family)).map(|(_, d)| d);
            if store_row(ui, t, f, job) {
                action = Some(Action::Download(f.family.clone()));
            }
        }
    });
    if shown.total > shown.found.len() {
        let (shown_n, total) = (shown.found.len(), shown.total);
        ui.label(
            RichText::new(trf("Showing {shown} of {total} fonts; search to narrow the list.", &[("shown", &shown_n), ("total", &total)]))
                .color(t.text_secondary)
                .font(regular(11.0)),
        );
    }
    action
}

/// One family of the font store: its name, source, licence and size, and what can be done with it.
/// Returns whether Download (or Try again) was clicked.
fn store_row(ui: &mut egui::Ui, t: &Tokens, f: &Found, job: Option<&Download>) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(&f.family).font(semibold(12.0)).color(t.text));
        let size = trf("{mb} MB", &[("mb", &(f.bytes.div_ceil(1 << 20)))]);
        ui.label(RichText::new(format!("{}  ·  {}  ·  {size}", f.source, f.license)).color(t.text_secondary).font(regular(11.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match job {
            Some(Download::Running { done, total }) => {
                let percent = if *total == 0 { 0 } else { done.saturating_mul(100) / total };
                let text = trf("Downloading… {percent}%", &[("percent", &percent)]);
                let resp = ui.label(RichText::new(&text).color(t.text_secondary));
                a11y::live_status(&resp, &text);
            }
            Some(Download::Failed(_)) => clicked = widgets::button(ui, tr("Try again"), false, true).clicked(),
            _ if f.installed => {
                ui.label(RichText::new(tr("Installed")).color(t.text_secondary));
            }
            _ => clicked = widgets::button(ui, &trf("Download {family}", &[("family", &f.family)]), false, true).clicked(),
        });
    });
    if let Some(Download::Failed(error)) = job {
        ui.add(egui::Label::new(RichText::new(error).color(t.danger_text).font(regular(11.0))).wrap());
    }
    clicked
}

fn add_tab(ui: &mut egui::Ui, t: &Tokens, shown: &Shown, focus: &mut bool) -> Option<Action> {
    let mut action = None;
    let help = if WEB {
        tr(
            "Upload font files (.ttf, .otf, .woff2) from this computer. Reißbrett keeps a copy in this browser, only for you and only here, and loads it again the next time. Check a font's license before you put it in an export: a PDF or SVG carries its glyphs.",
        )
    } else {
        tr(
            "Use font files (.ttf, .otf, .ttc, .otc) or a folder of them from this computer. They are not copied: Reißbrett remembers where they are. Check a font's license before you put it in an export: a PDF or SVG carries its glyphs.",
        )
    };
    ui.add(egui::Label::new(RichText::new(help).color(t.text_secondary).font(regular(11.0))).wrap());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let pick = widgets::button(ui, tr("Choose a font file…"), true, true);
        if std::mem::take(focus) {
            pick.request_focus();
        }
        if pick.clicked() {
            action = Some(Action::PickFiles);
        }
        if !WEB && widgets::button(ui, tr("Choose a folder…"), false, true).clicked() {
            action = Some(Action::PickFolder);
        }
    });
    if !shown.added.is_empty() {
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("fonts_added").max_height(LIST_H).auto_shrink([false, true]).show(ui, |ui| {
            for (text, warn) in &shown.added {
                let color = if *warn { t.danger_text } else { t.text_secondary };
                let resp = ui.add(egui::Label::new(RichText::new(text).color(color).font(regular(11.0))).wrap());
                a11y::live_status(&resp, text);
            }
        });
    }
    action
}

fn act(app: &mut FigApp, action: Action) {
    match action {
        Action::Close => {}
        Action::Select(family) => select(app, &family),
        Action::ConfirmRemove(family) => set(app, |s| s.confirm_remove = Some(family)),
        Action::CancelRemove => set(app, |s| s.confirm_remove = None),
        Action::Remove(family) => {
            set(app, |s| s.confirm_remove = None);
            if app.run("font.remove", json!({"family": family})).is_some() {
                app.toast(trf("Removed {family}", &[("family", &family)]));
                set(app, |s| s.stale = true);
            }
        }
        Action::Embed(family) => {
            if let Some(r) = app.run("font.embed", json!({"family": family})) {
                let size = size_text(r["addedBytes"].as_u64().unwrap_or(0));
                app.toast(trf("Embedded {family} in this document ({size} added)", &[("family", &family), ("size", &size)]));
            }
        }
        Action::Unembed(family) => {
            if app.run("font.unembed", json!({"family": family})).is_some() {
                app.toast(trf("Stopped embedding {family}", &[("family", &family)]));
            }
        }
        Action::Forget(paths) => {
            let mut gone = false;
            for path in paths {
                gone |= app.run("font.forget", json!({"path": path})).is_some();
            }
            if gone {
                app.toast(tr("Stopped using the added fonts").to_string());
                set(app, |s| {
                    s.info = None;
                    s.selected = None;
                    s.stale = true;
                });
            }
        }
        Action::Download(family) => {
            if downloads_allowed() {
                app.run("font.download", json!({"family": family}));
            } else {
                set(app, |s| s.consent = Some(family));
            }
        }
        Action::Consent(allow) => {
            let Some(family) = app.ui.fonts.as_mut().and_then(|s| s.consent.take()) else { return };
            if !allow {
                return;
            }
            match allow_downloads() {
                Ok(()) => {
                    app.run("font.download", json!({"family": family}));
                }
                Err(e) => app.show_error(e),
            }
        }
        Action::PickFiles => {
            let kinds: &[&str] = if WEB { &["ttf", "otf", "woff2"] } else { &["ttf", "otf", "ttc", "otc"] };
            app.pick_file(tr("Add a font file"), kinds, false, add);
        }
        Action::PickFolder => app.pick_folder(tr("Add a folder of fonts"), |app, dir| add(app, json!({"path": dir.to_string_lossy()}))),
    }
}

/// Show the details of `family` in the Installed tab (what a click on its row does).
pub(crate) fn select(app: &mut FigApp, family: &str) {
    if let Some(s) = app.ui.fonts.as_mut() {
        s.confirm_remove = None;
        s.info = manager::info(family).ok();
        s.offer = s.info.as_ref().map(offer);
        s.selected = s.info.as_ref().map(|i| i.family.clone());
    }
}

fn set(app: &mut FigApp, f: impl FnOnce(&mut Shown)) {
    if let Some(s) = app.ui.fonts.as_mut() {
        f(s);
    }
}

/// `font.add` with what the picker gave, and what it did, line by line.
fn add(app: &mut FigApp, params: Value) {
    let result = app.run("font.add", params);
    let Some(r) = result else { return };
    let mut lines = Vec::new();
    for f in r["files"].as_array().into_iter().flatten() {
        let file = f["file"].as_str().unwrap_or_default();
        let families = f["families"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        match f["state"].as_str() {
            Some("added") => {
                lines.push((trf("Added {file}: {families}", &[("file", &file), ("families", &families)]), false));
                if let Some(rights) =
                    f["licence"].as_object().filter(|l| matches!(l.get("embedding").and_then(Value::as_str), Some("restricted" | "preview-print")))
                {
                    let level = rights.get("embedding").and_then(Value::as_str).unwrap_or_default();
                    let text = if level == "restricted" {
                        trf("{families}: the license forbids embedding it in exports", &[("families", &families)])
                    } else {
                        trf("{families}: the license allows embedding it to view and print only", &[("families", &families)])
                    };
                    lines.push((text, true));
                }
            }
            Some("unchanged") => lines.push((trf("{file} is added already", &[("file", &file)]), false)),
            _ => {
                let why = f["reason"].as_str().unwrap_or_default();
                lines.push((trf("Skipped {file}: {why}", &[("file", &file), ("why", &why)]), true));
            }
        }
    }
    set(app, |s| {
        s.added = lines;
        s.stale = true;
    });
}
