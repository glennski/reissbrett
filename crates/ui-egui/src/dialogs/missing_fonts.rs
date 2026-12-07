//! The Missing fonts window (#752): the fonts a file uses that aren't installed, whose text is
//! drawn in a fallback font. It opens by itself after the user opens a file that has any (once
//! the installed fonts are indexed and any import report is closed), and from Text ▸ Missing fonts.
//!
//! A family the font store has (Google Fonts, Noto) gets a Download button (#754): the first
//! one asks the user to turn downloading on, then `font.download` installs it on a thread of its
//! own, and once it's installed the file's text fits the real font and the family leaves the list.
//! Picking such a family from a font menu ([`fetch`]) opens the window on its download.
//!
//! Each missing family also has a dropdown of the installed families and a Replace button (RSB-113),
//! which runs `font.replace {family, with}`: the file's text then uses the replacement. The window
//! remembers what it replaced, so the family stays listed as missing (and downloadable) until the
//! window closes, and once it is installed *Use it again* puts it back on the layers it replaced.
//! The window can simply be closed: the family stays missing and nothing changes.
//!
//! A family the file carries itself (embedded fonts, RSB-113) is not missing: it is listed apart as
//! *Provided by this document*, with the source "In document". It needs no download and no consent.

use std::collections::BTreeMap;

use egui::RichText;
use reissbrett_doc::NodeId;
use reissbrett_engine::fonts::{Download, Missing, allow_downloads, downloads, downloads_allowed, embed, missing, source};
use serde_json::{Value, json};

use crate::FigApp;
use crate::dialogs::{MISSING_FONTS_AT, top_window};
use crate::i18n::{tr, trf, trn};
use crate::theme::{Tokens, regular};

#[derive(Clone, Debug)]
pub struct Shown {
    /// The document it lists: the window goes when that document closes.
    pub uid: u64,
    pub families: Vec<Missing>,
    /// Families only the document's own embedded fonts provide here (source "in document").
    pub in_document: Vec<String>,
    /// Asked for before the installed fonts were indexed: the list comes once they are.
    pub indexing: bool,
    /// The family whose Download asks the user to turn downloading fonts on.
    pub consent: Option<String>,
    /// What this window replaced: the families it still lists as missing, though no text names
    /// them now.
    pub replaced: Vec<Replacement>,
    /// The replacement chosen in each family's dropdown (by lower-case family), not yet applied.
    pub choice: BTreeMap<String, String>,
    /// The document's revision the list was read at: the list is read again when it moves on, so
    /// text added or changed while the window is open shows.
    pub revision: u64,
    /// The families in the order the window first listed them (lower case): a family keeps its
    /// row when it is replaced or restored.
    pub order: Vec<String>,
    /// The window was just opened or asked for again: it comes to the front and the keyboard
    /// moves to its first control.
    pub focus: bool,
}

/// A family this window replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub family: String,
    pub with: String,
    /// The layers that used it (`font.replace` returned them).
    pub layers: Vec<NodeId>,
    /// Every place that changed (`font.replace`'s `edits`: layers, styled ranges, text styles and
    /// font family variables), for putting exactly these back.
    pub edits: Value,
}

impl Shown {
    pub fn new(uid: u64, families: Vec<Missing>, indexing: bool) -> Self {
        Self {
            uid,
            families,
            in_document: Vec::new(),
            indexing,
            consent: None,
            replaced: Vec::new(),
            choice: BTreeMap::new(),
            revision: 0,
            order: Vec::new(),
            focus: true,
        }
    }

    pub fn inspect(&self) -> Value {
        let mut v = json!({
            "families": self.families.iter().map(|m| json!({"family": m.family, "layers": m.layers, "source": m.source})).collect::<Vec<_>>(),
            "indexing": self.indexing,
            "consent": self.consent,
        });
        if !self.replaced.is_empty() {
            v["replaced"] =
                json!(self.replaced.iter().map(|r| json!({"family": r.family, "with": r.with, "layers": r.layers.len()})).collect::<Vec<_>>());
        }
        if !self.choice.is_empty() {
            v["choice"] = json!(self.choice);
        }
        if !self.in_document.is_empty() {
            v["inDocument"] = json!(self.in_document);
        }
        v
    }
}

/// After the user opened a file, or imported pages into one (results with a `summary`; not a
/// placed image or SVG, a file that was open already, or Clear recent): look for missing fonts in
/// it once that can be told ([`show`]).
pub fn check_later(app: &mut FigApp, command: &str, result: Option<&Value>) {
    if matches!(command, "file.open" | "file.openRecent" | "file.import")
        && result.is_some_and(|r| r.get("summary").is_some())
        && let Ok(ds) = app.session.ds()
    {
        app.ui.font_checks.push(ds.uid);
    }
}

/// The window for document `uid`, listing what it misses (even nothing, when asked for).
fn list(app: &mut FigApp, uid: u64) -> Option<Vec<Missing>> {
    let ds = app.session.docs.iter().find(|d| d.uid == uid)?;
    let mut families = missing(&ds.doc);
    let in_document = embed::provided_by_document(&ds.doc);
    let revision = ds.revision;
    let before = app.ui.missing_fonts.take().filter(|m| m.uid == uid);
    let focus = before.as_ref().is_none_or(|m| m.focus);
    let (consent, replaced, choice, mut order) = before.map(|m| (m.consent, m.replaced, m.choice, m.order)).unwrap_or_default();
    // A family this window replaced is missing still, though no text names it now.
    for r in &replaced {
        if !families.iter().any(|m| m.family.eq_ignore_ascii_case(&r.family)) {
            families.push(Missing { family: r.family.clone(), layers: r.layers.len(), source: source(&r.family) });
        }
    }
    // Rows keep their place: a family listed before stays where it was, new ones follow.
    for m in &families {
        if !order.contains(&m.family.to_lowercase()) {
            order.push(m.family.to_lowercase());
        }
    }
    families.sort_by_key(|m| order.iter().position(|f| *f == m.family.to_lowercase()));
    app.ui.missing_fonts = Some(Shown { consent, replaced, choice, in_document, revision, order, focus, ..Shown::new(uid, families.clone(), false) });
    Some(families)
}

/// Text ▸ Missing fonts (`dialog.missingFonts`): the window for the file in front.
pub fn request(app: &mut FigApp) {
    let Ok(uid) = app.session.ds().map(|d| d.uid) else { return };
    if reissbrett_text::installed_fonts_known() {
        list(app, uid);
        // Asked for again while it is open: it comes to the front.
        if let Some(shown) = app.ui.missing_fonts.as_mut() {
            shown.focus = true;
        }
    } else {
        app.ui.missing_fonts = Some(Shown::new(uid, Vec::new(), true));
    }
}

/// The Missing fonts window's id (which layer it is drawn in).
pub(crate) fn window_id() -> egui::Id {
    egui::Id::unique("missing_fonts_window")
}

pub fn show(app: &mut FigApp, ctx: &egui::Context) {
    finish_downloads(app, ctx);
    list_when_known(app);
    refresh_when_changed(app);
    let Some(shown) = &app.ui.missing_fonts else { return };
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut clicks = Clicks::default();
    let focus = shown.focus;
    if focus {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, window_id()));
    }
    let window =
        top_window(tr("Missing fonts"), ctx, MISSING_FONTS_AT).id(window_id()).open(&mut open).show(ctx, |ui| clicks = body(ui, &t, shown, focus));
    let layer = egui::LayerId::new(egui::Order::Middle, window_id());
    crate::dialogs::name_close_button(ctx, layer, window.map(|w| w.response.rect), tr("Missing fonts"));
    let close = !open || clicks.close;
    if focus
        && clicks.focused
        && let Some(shown) = app.ui.missing_fonts.as_mut()
    {
        shown.focus = false;
    }
    act(app, clicks);
    if close {
        app.ui.missing_fonts = None;
    }
}

/// Reads the list again when the file changed since: text layers, styled ranges or styles added,
/// changed or removed while the window is open show in it.
fn refresh_when_changed(app: &mut FigApp) {
    let Some(shown) = app.ui.missing_fonts.as_ref().filter(|m| !m.indexing) else { return };
    let uid = shown.uid;
    if app.session.docs.iter().any(|d| d.uid == uid && d.revision != shown.revision) {
        list(app, uid);
    }
}

/// Lists the fonts of a window that waits for the installed fonts to be indexed, and of a file
/// opened since, once they are; a window whose file closed goes.
fn list_when_known(app: &mut FigApp) {
    // Whether the installed fonts are indexed is asked only while a list waits for it.
    let waiting = app.ui.missing_fonts.as_ref().filter(|m| m.indexing).map(|m| m.uid);
    if (waiting.is_some() || !app.ui.font_checks.is_empty()) && reissbrett_text::installed_fonts_known() {
        if let Some(uid) = waiting {
            list(app, uid);
        }
        if !app.ui.font_checks.is_empty() && app.ui.import_report.is_none() && app.ui.missing_fonts.is_none() {
            let uid = app.ui.font_checks.remove(0);
            if list(app, uid).is_some_and(|f| f.is_empty()) {
                app.ui.missing_fonts = None;
            }
        }
    }
    if app.ui.missing_fonts.as_ref().is_some_and(|m| !app.session.docs.iter().any(|d| d.uid == m.uid)) {
        app.ui.missing_fonts = None;
    }
}

/// What the user clicked in the window this frame.
#[derive(Default)]
struct Clicks {
    /// The family whose Download (or Try again) was clicked.
    download: Option<String>,
    /// The family and the replacement picked in its dropdown.
    choose: Option<(String, String)>,
    /// The family whose Replace was clicked.
    replace: Option<String>,
    /// The family whose Use it again was clicked.
    restore: Option<String>,
    /// The answer to the consent prompt.
    consent: Option<bool>,
    close: bool,
    /// The keyboard was moved to the window's first control this frame.
    focused: bool,
}

fn body(ui: &mut egui::Ui, t: &Tokens, shown: &Shown, mut focus: bool) -> Clicks {
    let mut clicks = Clicks::default();
    ui.set_width(440.0);
    if shown.indexing {
        ui.label(tr("Checking the fonts installed on this computer…"));
    } else if shown.families.is_empty() {
        // The document's own embedded fonts are not installed here, so "installed" would not be true.
        ui.label(if shown.in_document.is_empty() {
            tr("All the fonts this file uses are installed")
        } else {
            tr("No font this file uses is missing")
        });
    } else {
        ui.label(
            RichText::new(tr(
                "This file uses fonts that aren't installed on this computer. Their text is drawn in a fallback font until you install them.",
            ))
            .color(t.text_secondary)
            .font(regular(11.0)),
        );
        ui.add_space(6.0);
        let jobs = downloads();
        egui::ScrollArea::vertical().id_salt("missing_fonts").max_height(260.0).show(ui, |ui| {
            for m in &shown.families {
                let job = jobs.iter().find(|(f, _)| f.eq_ignore_ascii_case(&m.family)).map(|(_, d)| d);
                let replaced = shown.replaced.iter().find(|r| r.family.eq_ignore_ascii_case(&m.family));
                let choice = shown.choice.get(&m.family.to_lowercase()).map(String::as_str);
                let c = row(ui, t, m, job, replaced, choice, &mut focus);
                if c.download {
                    clicks.download = Some(m.family.clone());
                }
                if c.replace {
                    clicks.replace = Some(m.family.clone());
                }
                if c.restore {
                    clicks.restore = Some(m.family.clone());
                }
                if let Some(with) = c.choose {
                    clicks.choose = Some((m.family.clone(), with));
                }
            }
        });
    }
    in_document_list(ui, t, &shown.in_document);
    if shown.consent.is_some() {
        clicks.consent = consent_prompt(ui, t);
    }
    ui.add_space(12.0);
    let close = crate::widgets::button(ui, tr("Close"), true, true);
    if std::mem::take(&mut focus) {
        close.request_focus();
    }
    clicks.close = close.clicked();
    clicks.focused = shown.focus && !focus;
    clicks
}

/// The families the document carries itself: not missing, so no Download and no consent, and the
/// source says where they come from.
fn in_document_list(ui: &mut egui::Ui, t: &Tokens, families: &[String]) {
    if families.is_empty() {
        return;
    }
    ui.add_space(10.0);
    ui.label(RichText::new(tr("Provided by this document")).strong());
    ui.add(
        egui::Label::new(
            RichText::new(tr("These fonts are not installed on this computer. The document carries them, so its text uses them."))
                .color(t.text_secondary)
                .font(regular(11.0)),
        )
        .wrap(),
    );
    for family in families {
        ui.horizontal(|ui| {
            ui.label(RichText::new(family).strong());
            ui.label(RichText::new(tr("In document")).color(t.text_tertiary).font(regular(11.0)));
        });
    }
}

/// The user picked `family` from a font menu: one the font store has that isn't installed
/// downloads as its Download button would, in the window for the file in front (its progress
/// shows there).
pub fn fetch(app: &mut FigApp, family: &str) {
    if !reissbrett_text::has_family(family) && source(family).is_some() {
        request(app);
        download(app, family.to_string());
    }
}

/// Download starts at once while downloading is on, else asks the user first.
fn download(app: &mut FigApp, family: String) {
    if downloads_allowed() {
        start(app, &family);
    } else if let Some(shown) = app.ui.missing_fonts.as_mut() {
        shown.consent = Some(family);
    }
}

/// Download (see [`download`]); the user's Allow turns downloading on (the only place that does)
/// and starts it.
fn act(app: &mut FigApp, clicks: Clicks) {
    if let Some(family) = clicks.download {
        download(app, family);
    }
    if let (Some((family, with)), Some(shown)) = (clicks.choose, app.ui.missing_fonts.as_mut()) {
        shown.choice.insert(family.to_lowercase(), with);
    }
    if let Some(family) = clicks.replace {
        replace(app, &family);
    }
    if let Some(family) = clicks.restore {
        restore(app, &family);
    }
    let Some(allow) = clicks.consent else { return };
    let Some(family) = app.ui.missing_fonts.as_mut().and_then(|m| m.consent.take()) else { return };
    if allow {
        match allow_downloads() {
            Ok(()) => start(app, &family),
            Err(e) => app.show_error(e),
        }
    }
}

/// What was clicked in a family's row.
#[derive(Default)]
struct RowClicks {
    /// Download (or Try again).
    download: bool,
    /// Replace, with what the dropdown has.
    replace: bool,
    /// Use it again.
    restore: bool,
    /// A family picked in the dropdown.
    choose: Option<String>,
}

/// One missing family: its name, where the file uses it, and for a family the font store has,
/// where it comes from and its Download button (its progress while it downloads, and why it
/// failed). Below, the dropdown of installed families to replace it with and the Replace button, or
/// what it was replaced with (and, once it is installed, Use it again).
fn row(
    ui: &mut egui::Ui,
    t: &Tokens,
    m: &Missing,
    job: Option<&Download>,
    replaced: Option<&Replacement>,
    choice: Option<&str>,
    focus: &mut bool,
) -> RowClicks {
    let mut clicks = RowClicks::default();
    let back = replaced.is_some() && reissbrett_text::has_family(&m.family);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&m.family).strong());
        let used = if m.layers == 0 { tr("only in a text style or variable").to_string() } else { trn("{n} text layers", m.layers, &[]) };
        ui.label(RichText::new(used).color(t.text_secondary));
        if !back && m.source.is_none() {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if back {
                let again = crate::widgets::button(ui, &trf("Use {family} again", &[("family", &m.family)]), false, true);
                take_focus(focus, &again);
                clicks.restore = again.clicked();
                return;
            }
            match job {
                Some(Download::Running { done, total }) => {
                    let percent = if *total == 0 { 0 } else { done.saturating_mul(100) / total };
                    ui.label(RichText::new(trf("Downloading… {percent}%", &[("percent", &percent)])).color(t.text_secondary));
                }
                Some(Download::Installed) => {}
                Some(Download::Failed(_)) => {
                    let again = crate::widgets::button(ui, tr("Try again"), false, true);
                    take_focus(focus, &again);
                    clicks.download = again.clicked();
                }
                None => {
                    let download = crate::widgets::button(ui, tr("Download"), false, true);
                    take_focus(focus, &download);
                    clicks.download = download.clicked();
                }
            }
            if let Some(source) = &m.source {
                ui.label(RichText::new(source).color(t.text_tertiary).font(regular(11.0)));
            }
        });
    });
    if let Some(Download::Failed(error)) = job {
        ui.add(egui::Label::new(RichText::new(error).color(t.danger).font(regular(11.0))).wrap());
    }
    ui.horizontal(|ui| match replaced {
        Some(r) => {
            let said = if back { "Replaced with {with}. {family} is installed now." } else { "Replaced with {with}. It is still missing." };
            ui.label(RichText::new(trf(said, &[("with", &r.with), ("family", &m.family)])).color(t.text_secondary).font(regular(11.0)));
        }
        None => {
            ui.label(RichText::new(tr("Replace with")).color(t.text_secondary).font(regular(11.0)));
            let shown = choice.unwrap_or_else(|| tr("Choose a font"));
            let resp = crate::widgets::dropdown(ui, shown, 190.0, None);
            take_focus(focus, &resp);
            crate::a11y::combo(&resp, &trf("Replace with (for {family})", &[("family", &m.family)]), shown, crate::a11y::menu_open(&resp));
            // Only an installed family replaces: the picker also lists the store's, which download instead.
            let pick = crate::typography::font_picker(ui, &resp, choice, 260.0, |_| false);
            if let Some(f) = pick.and_then(|p| p.picked).filter(|f| reissbrett_text::has_family(f)) {
                clicks.choose = Some(f);
            }
            let replace = crate::widgets::button(ui, tr("Replace"), false, choice.is_some());
            if choice.is_none() {
                crate::a11y::disabled(&replace);
            }
            clicks.replace = replace.clicked();
        }
    });
    clicks
}

/// The first control the window draws takes the keyboard when it was asked for (and the ask is done).
fn take_focus(focus: &mut bool, resp: &egui::Response) {
    if std::mem::take(focus) {
        resp.request_focus();
    }
}

/// Asks the user to turn downloading fonts on (the setting every Craft app shares): `Some(true)`
/// when they allow it, `Some(false)` for Not now.
pub(crate) fn consent_prompt(ui: &mut egui::Ui, t: &Tokens) -> Option<bool> {
    ui.add_space(8.0);
    crate::dialogs::inset_box(ui, t, |ui| {
        let head = ui.label(RichText::new(tr("Allow downloading fonts?")).font(crate::theme::semibold(12.0)).color(t.text));
        crate::a11y::heading(&head, tr("Allow downloading fonts?"), 2);
        let what = if cfg!(target_arch = "wasm32") {
            tr(
                "Free fonts come from Google Fonts and Noto. Your browser fetches a font from cdn.jsdelivr.net (or raw.githubusercontent.com, GitHub) only when you download it; those sites see your internet address. Each file is checked against the font index and kept in this browser. Nothing is downloaded until you allow it.",
            )
        } else {
            tr(
                "Free fonts come from Google Fonts and Noto, through jsDelivr and GitHub. Each file is checked against the font index before it is installed into Reißbrett's font cache folder. Nothing is downloaded until you allow it.",
            )
        };
        ui.add(egui::Label::new(RichText::new(what).color(t.text_secondary).font(regular(11.0))).wrap());
        if !cfg!(target_arch = "wasm32") {
            // The privacy note the browser's text says in its own words: whoever serves a file sees who asks.
            ui.add(
                egui::Label::new(
                    RichText::new(tr("jsDelivr and GitHub see your internet address when you download a font."))
                        .color(t.text_secondary)
                        .font(regular(11.0)),
                )
                .wrap(),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if crate::widgets::button(ui, tr("Allow and download"), true, true).clicked() {
                Some(true)
            } else if crate::widgets::button(ui, tr("Not now"), false, true).clicked() {
                Some(false)
            } else {
                None
            }
        })
        .inner
    })
}

/// Replace (RSB-113): `font.replace` with the replacement chosen for `family`; the window keeps the
/// family listed as missing, and what layers it replaced.
fn replace(app: &mut FigApp, family: &str) {
    let Some(shown) = app.ui.missing_fonts.as_ref() else { return };
    let (uid, Some(with)) = (shown.uid, shown.choice.get(&family.to_lowercase()).cloned()) else { return };
    let Some(result) = app.run("font.replace", json!({"family": family, "with": with})) else { return };
    let layers: Vec<NodeId> = result["layers"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(NodeId).collect();
    let edits = result["edits"].clone();
    if let Some(shown) = app.ui.missing_fonts.as_mut() {
        shown.choice.remove(&family.to_lowercase());
        shown.replaced.retain(|r| !r.family.eq_ignore_ascii_case(family));
        shown.replaced.push(Replacement { family: family.to_string(), with, layers, edits });
    }
    list(app, uid);
}

/// Use it again: exactly the places `family` was replaced in (layers, styled ranges, text styles and
/// font family variables) use it once more (`font.replace` the other way, with the `edits` it
/// returned): text that named the replacement before stays as it is.
fn restore(app: &mut FigApp, family: &str) {
    let Some(shown) = app.ui.missing_fonts.as_ref() else { return };
    let uid = shown.uid;
    let Some(r) = shown.replaced.iter().find(|r| r.family.eq_ignore_ascii_case(family)).cloned() else { return };
    if app.run("font.replace", json!({"family": r.with, "with": r.family, "edits": r.edits})).is_none() {
        return;
    }
    if let Some(shown) = app.ui.missing_fonts.as_mut() {
        shown.replaced.retain(|x| !x.family.eq_ignore_ascii_case(family));
    }
    list(app, uid);
}

fn start(app: &mut FigApp, family: &str) {
    app.run("font.download", json!({"family": family}));
}

/// A download that finished fits the open file's text to its font (`font.download` again) and
/// leaves the list; one under way repaints the window as it progresses.
fn finish_downloads(app: &mut FigApp, ctx: &egui::Context) {
    let jobs = downloads();
    for (family, _) in jobs.iter().filter(|(_, d)| *d == Download::Installed) {
        start(app, family);
        if let Some(uid) = app.ui.missing_fonts.as_ref().filter(|m| !m.indexing).map(|m| m.uid) {
            list(app, uid);
        }
    }
    if jobs.iter().any(|(_, d)| matches!(d, Download::Running { .. })) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}
