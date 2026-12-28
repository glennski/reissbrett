//! Home ▸ Your files: the files of the account the browser build is signed in to
//! (`docs/server-accounts.md`; `account.files.*`). Shown when a `reissbrett-server` with accounts
//! serves the page. A row opens its file, which saves into the account as you edit (nothing to
//! save, nothing to download); New file makes an empty one on the server and opens it; a row's menu
//! renames or deletes (confirmed). Everything is a command, so a script or an agent does the same;
//! the list is asked for in the background each time the section shows again after a gap, and
//! says so while it waits or when the server can't be reached.

use crate::dialogs::DialogExt;
use std::collections::{HashMap, HashSet};

use egui::{Align2, Rect, RichText, Ui, pos2, vec2};
use reissbrett_engine::live::{Row, SyncState, utc_date};
use serde_json::{Value, json};

use super::account_cards;
use super::account_list::{self, Act, Listing};
use super::folders::{self, Item, Source};
use super::home_recents::{Sort, View};
use super::presence;
use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::icons::Icon;
use crate::notices::Origin;
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

const LIST: &str = "account.files.list";
const CREATE: &str = "account.files.create";
const OPEN: &str = "account.files.open";
const RENAME: &str = "account.files.rename";
const DELETE: &str = "account.files.delete";
const MOVE: &str = "account.files.move";
/// The folder commands: nothing is moved or dragged while one is on its way.
const FOLDER_CHANGES: [&str; 5] = [MOVE, "account.folders.create", "account.folders.rename", "account.folders.move", "account.folders.delete"];

/// The section whose view this is (`Prefs::home_views`).
const SECTION: &str = "account";

/// The view the preferences keep for Your files: the list it always was, until someone chooses cards.
pub fn view_of(prefs: &reissbrett_engine::Prefs) -> View {
    View::of_section(prefs, SECTION, View::List)
}

/// Keep `view` as Your files' view.
pub fn set_view(prefs: &mut reissbrett_engine::Prefs, view: View) {
    view.store_section(prefs, SECTION);
}

/// UI-only state of the section.
#[derive(Default)]
pub struct AccountUi {
    /// The frame the section last drew in: it asks the server when it shows again after a gap.
    drawn: Option<u64>,
    /// Rename… was chosen for this file (id) and the name being typed.
    pub rename: Option<(String, String)>,
    focus_rename: bool,
    /// Delete… was chosen for this file: (id, name), until confirmed or cancelled.
    pub remove: Option<(String, String)>,
    /// The section came to the front once since signing in (it is where a signed-in page starts).
    pub shown: bool,
    /// The file the keyboard or a click last chose (by id): kept when the view changes.
    pub selected: Option<String>,
    /// What the files are ordered by (names or the date they last changed), this run.
    pub sort: Sort,
    /// The pictures on the cards.
    pub covers: super::covers::Covers,
    /// When (input time) the server was last asked who is in the files.
    pub(super) presence_asked: Option<f64>,
}

/// `bytes` as a person reads a file size.
pub(super) fn size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        trf("{n} bytes", &[("n", &bytes.to_string())])
    } else if b < KB * KB {
        trf("{n} KB", &[("n", &format!("{:.0}", b / KB))])
    } else {
        trf("{n} MB", &[("n", &format!("{:.1}", b / (KB * KB)))])
    }
}

/// What a row says after the file's name: its size and when it changed.
pub(super) fn detail(f: &Value) -> String {
    let date = utc_date(f["updated"].as_u64().unwrap_or_default());
    let day = date.get(..10).unwrap_or(&date);
    trf("{size} · Changed {date}", &[("size", &size(f["bytes"].as_u64().unwrap_or_default())), ("date", &day)])
}

/// How the file stands with the server, in words (the mark before the name is not the only sign).
pub(super) fn state_words(s: SyncState) -> &'static str {
    match s {
        SyncState::Synced => tr("Synced"),
        SyncState::Syncing => tr("Syncing…"),
        SyncState::Offline => tr("Offline"),
        SyncState::Waiting => tr("Changes waiting to be sent"),
        SyncState::NotUploaded => tr("Not uploaded yet"),
    }
}

/// What a row of the app's own list says after the file's name: its size, when it changed and how
/// it stands with the server; offline, when the server last had everything.
pub(super) fn detail_of(r: &Row) -> String {
    let v = json!({"bytes": r.bytes, "updated": r.updated});
    match r.state {
        SyncState::NotUploaded => tr("Not uploaded yet: kept on this computer until you are back online").to_string(),
        SyncState::Offline if r.synced > 0 => {
            trf("{details} · Offline, last synced {when}", &[("details", &detail(&v)), ("when", &utc_date(r.synced))])
        }
        state => trf("{details} · {state}", &[("details", &detail(&v)), ("state", &state_words(state))]),
    }
}

/// The mark before a file's name for how it stands with the server, and its colour.
pub(super) fn state_mark(s: SyncState, t: &Tokens) -> (Icon, egui::Color32) {
    match s {
        SyncState::Synced => (Icon::Check, t.success),
        SyncState::Syncing | SyncState::Waiting => (Icon::Clock, t.text_secondary),
        SyncState::Offline => (Icon::LiveDisconnected, t.warning),
        SyncState::NotUploaded => (Icon::Page, t.icon_secondary),
    }
}

/// The page is signed in to an account: its files are the section to show.
pub fn available(app: &FigApp) -> bool {
    app.session.account().is_some()
}

/// Ask the server for the files (in the background).
fn refresh(app: &mut FigApp, ctx: &egui::Context) {
    if available(app) && !app.session.waiting_for(LIST) {
        // Covers that couldn't be had are asked for again with the list.
        app.ui.home_view.account.covers.retry_failed();
        app.run_background(ctx, LIST, json!({}), Box::new(|_, _, _| {}));
    }
}

/// Open the account's file `id`; its tab shows once the file arrives.
fn open(app: &mut FigApp, id: &str) {
    let Some(r) = app.run(OPEN, json!({"id": id})) else { return };
    // Its tab is there already (it was open, opens from the copy kept here, or is a draft).
    if (r["alreadyOpen"] == true || r["fromCopy"] == true || r["draft"] == true) && !r["document"].is_null() {
        app.ui.home = false;
    } else {
        app.ui.live.home_join = r["session"].as_u64();
        app.ui.live.home_join_retry = Some((OPEN, json!({"id": id})));
    }
}

/// A new, empty file: made on the server and opened.
fn create(app: &mut FigApp, ctx: &egui::Context) {
    if app.session.unified() {
        return crate::unified::new_file(app, ctx);
    }
    let done: crate::Done = Box::new(|app, _, r| {
        if let Some(session) = r["opened"]["session"].as_u64() {
            app.ui.live.home_join = Some(session);
            // Retry belongs to the file opened before, not to this one.
            app.ui.live.home_join_retry = None;
        }
        folder_problem(app, &r);
    });
    app.run_background(ctx, CREATE, new_file_params(app), done);
}

/// `account.files.create`'s params for a new file: in the folder the home screen shows.
pub(crate) fn new_file_params(app: &FigApp) -> Value {
    let mut params = json!({"name": tr("Untitled")});
    if let Some(folder) = folders::target(app) {
        params["folder"] = json!(folder);
    }
    params
}

/// A new file that was made but couldn't be put in its folder says so.
pub(crate) fn folder_problem(app: &mut FigApp, result: &Value) {
    if let Some(why) = result["folderProblem"].as_str() {
        app.toast(trf("The file was made, but it couldn't be put in the folder: {why}", &[("why", &why)]));
    }
}

/// The files show (as the section or as search hits): after something else did, ask the server.
fn shown(app: &mut FigApp, ctx: &egui::Context) {
    presence::tick(app, ctx);
    let frame = ctx.cumulative_frame_nr();
    if app.ui.home_view.account.drawn.replace(frame).is_none_or(|d| d.saturating_add(1) < frame) {
        refresh(app, ctx);
    }
}

/// Whether the account's list is known (nothing to know without an account): until it is, a search
/// can't say that no file matches.
pub(super) fn listed(app: &FigApp) -> bool {
    app.session.account().is_none_or(|a| a.files.is_some())
}

/// The account's files with `query` (lower case) in their name, as a group of the Home search. A
/// file whose open document has it too is listed with the open files, not again. How many are listed.
pub(super) fn search(app: &mut FigApp, ui: &mut Ui, t: &Tokens, query: &str) -> usize {
    let ctx = ui.ctx().clone();
    shown(app, &ctx);
    status(app, ui, t);
    let Some(who) = app.session.account().cloned() else { return 0 };
    let listed_open =
        |i: usize| app.session.docs.get(i).is_some_and(|d| super::file_matches(&d.doc.name, d.path.as_deref().unwrap_or_default(), query));
    let mut rows = account_list::sorted(app.session.unified_rows(), app.ui.home_view.account.sort);
    let stamps: HashMap<String, u64> = rows.iter().map(|r| (r.id.clone(), r.updated)).collect();
    rows.retain(|f| f.name.to_lowercase().contains(query) && !f.document.is_some_and(listed_open));
    let folder_count = search_folders(app, ui, t, query, &stamps);
    if rows.is_empty() {
        return folder_count;
    }
    super::subheading(ui, t, tr("Your files"));
    let open_tabs: HashSet<String> = app.session.live.iter().filter(|l| l.status.active()).filter_map(|l| l.account.clone()).collect();
    let present = app.session.account_presence().cloned();
    let listing = Listing { who: &who, open: &open_tabs, busy: false, can_move: false, selected: None, present: present.as_ref() };
    let mut act = None;
    for f in &rows {
        let out_of_reach = listing.out_of_reach(f);
        let detail = account_list::cells(f, &who, out_of_reach).details;
        let here = listing.present(f);
        let row = super::FileRow {
            mark: Some(listing.mark(f, t)),
            name: &f.name,
            ink: if out_of_reach { t.text_tertiary } else { t.text },
            detail: &detail,
            detail_size: 11.0,
            detail_ink: t.text_secondary,
            trailing: if here.is_empty() { 0.0 } else { presence::width(here.len(), 2) + 8.0 },
        };
        let top = ui.cursor().min;
        let width = ui.available_width().min(640.0);
        if super::listed(ui, t, ui.scope_id().with(("search_account", &f.id)), account_list::ROW, &row) {
            act = Some(Act::Open(f.id.clone()));
        }
        let end = if crate::i18n::right_to_left() { top.x + 8.0 } else { top.x + width - 8.0 };
        let at = pos2(end, top.y + account_list::ROW / 2.0);
        presence::group(ui, t, ui.scope_id().with(("search_presence", &f.id)), at, 2, here, false);
    }
    if let Some(act) = act {
        apply(app, &ctx, &rows, &listing, act);
    }
    rows.len() + folder_count
}

/// The account's folders with `query` in their name, as part of the Home search; choosing one
/// shows it in Your files. How many are listed.
fn search_folders(app: &mut FigApp, ui: &mut Ui, t: &Tokens, query: &str, stamps: &HashMap<String, u64>) -> usize {
    let ctx = ui.ctx().clone();
    let moving = FOLDER_CHANGES.iter().any(|c| app.session.waiting_for(c));
    let view = view_of(&app.session.prefs);
    let Some(tree) = app.session.account_folders() else { return 0 };
    let tiles = folders::matching(tree, query, &|id| stamps.get(id).copied());
    if tiles.is_empty() {
        return 0;
    }
    ui.add_space(28.0);
    let section = folders::Section { source: Source::Account, tree, current: None, tiles: &tiles, view, can_create: false, busy: moving };
    let act = folders::section(ui, t, &section, &mut |_| None);
    let count = tiles.len();
    if let Some(act) = act {
        if matches!(act, folders::Act::Open(_)) {
            app.ui.home_view.file_query.clear();
            app.ui.home_view.section = crate::home::Section::Account;
        }
        folders::apply(app, &ctx, Source::Account, act);
    }
    count
}

/// The section, in `main`: the folder shown of the account's files (the top level, or one the
/// person went into), its folders and its files.
pub fn section(app: &mut FigApp, ui: &mut Ui, main: Rect, t: &Tokens) {
    let ctx = ui.ctx().clone();
    shown(app, &ctx);
    let folder = folders::current(app, Source::Account);
    let named = folder.as_deref().and_then(|id| app.session.account_folders()?.get(id)).map(|f| f.name.clone());
    let title = named.as_deref().unwrap_or(tr("Your files"));
    let title = widgets::elide_font(ui, title, main.width(), semibold(18.0));
    ui.painter().text(main.min, Align2::LEFT_TOP, title, semibold(18.0), t.text);
    let Some(who) = app.session.account().cloned() else { return };
    let body = Rect::from_min_max(pos2(main.min.x, main.min.y + 40.0), pos2(main.min.x + main.width().min(1000.0), main.max.y));
    ui.scope_builder(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut from_folders = None;
        if let (Some(id), Some(tree)) = (folder.as_deref(), app.session.account_folders()) {
            from_folders = folders::breadcrumb(ui, t, Source::Account, tree, id, tr("Your files"));
        } else {
            let host = reissbrett_engine::online::server_host(&who.server).to_string();
            let args: [(&str, &dyn std::fmt::Display); 2] = [("name", &who.name), ("server", &host)];
            let intro = if who.desktop {
                trf("Signed in as {name} on {server}. Your files are saved to your account as you work, and each is kept on this computer too: they open without the server, and what you change is sent when it is back.", &args)
            } else {
                trf("Signed in as {name} on {server}. Your files are saved to your account as you work: there is nothing to save or download.", &args)
            };
            widgets::label(ui, &intro, t.text_secondary);
        }
        let creating = app.session.waiting_for(CREATE);
        ui.horizontal(|ui| {
            if widgets::button(ui, tr("New file"), true, !creating).clicked() {
                create(app, &ctx);
            }
            if who.desktop && widgets::button(ui, tr("Import a file from this computer…"), false, true).clicked() {
                app.import_to_account_dialog();
            }
        });
        status(app, ui, t);
        if let Some(session) = app.ui.live.home_join {
            crate::live::join_status(app, ui, t, session);
        }
        ui.add_space(6.0);
        let (view, sort) = (view_of(&app.session.prefs), app.ui.home_view.account.sort);
        let all = account_list::sorted(app.session.unified_rows(), sort);
        // Folder cards show the covers of what changed last.
        let stamps: HashMap<String, (u64, bool)> = all.iter().map(|r| (r.id.clone(), (r.updated, r.draft))).collect();
        let rows: Vec<Row> = all.into_iter().filter(|r| r.folder == folder).collect();
        let busy = app.session.waiting_for(RENAME) || app.session.waiting_for(DELETE);
        let moving = FOLDER_CHANGES.iter().any(|c| app.session.waiting_for(c));
        let open: HashSet<String> = app.session.live.iter().filter(|l| l.status.active()).filter_map(|l| l.account.clone()).collect();
        let selected = app.ui.home_view.account.selected.clone();
        let can_move = app.session.account_folders().is_some_and(|f| !f.folders.is_empty()) && !moving;
        let present = app.session.account_presence().cloned();
        let listing = Listing { who: &who, open: &open, busy, can_move, selected: selected.as_deref(), present: present.as_ref() };
        let mut from_files = None;
        egui::ScrollArea::vertical().id_salt(("account_files", &folder)).auto_shrink([false, false]).show(ui, |ui| {
            let mut folder_count = 0;
            if let Some(tree) = app.session.account_folders() {
                let rank = |id: &str| stamps.get(id).map(|(updated, draft)| if *draft { u64::MAX } else { *updated });
                let tiles = folders::tiles(tree, folder.as_deref(), &rank);
                folder_count = tiles.len();
                let covers = &mut app.ui.home_view.account.covers;
                let mut preview = |id: &str| {
                    // Only a file the server has can have a cover.
                    let (updated, _) = stamps.get(id).filter(|(_, draft)| !draft)?;
                    let (texture, size) = covers.picture(&ctx, id, *updated)?;
                    Some(folders::Preview { page: None, texture: Some((texture, vec2(size[0] as f32, size[1] as f32))) })
                };
                let section = folders::Section {
                    source: Source::Account,
                    tree,
                    current: folder.as_deref(),
                    tiles: &tiles,
                    view,
                    can_create: true,
                    busy: moving,
                };
                from_folders = folders::section(ui, t, &section, &mut preview).or(from_folders.take());
                ui.add_space(8.0);
            }
            if rows.is_empty() {
                if folder.is_some() && folder_count == 0 {
                    folders::empty_folder(ui, t);
                } else if folder.is_none() && folder_count == 0 && who.files.is_some() && who.problem.is_none() {
                    widgets::label(ui, tr("No files in your account yet. Choose New file to make one."), t.text_secondary);
                }
                return;
            }
            from_files = account_list::toolbar(ui, t, view, sort);
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            let chosen = match view {
                View::List => account_list::list(ui, t, &rows, &listing, sort),
                View::Grid => account_cards::grid(ui, t, &rows, &listing, &mut app.ui.home_view.account.covers),
            };
            from_files = chosen.or(from_files.take());
        });
        if let Some(act) = from_files {
            apply(app, &ctx, &rows, &listing, act);
        }
        if let Some(act) = from_folders {
            folders::apply(app, &ctx, Source::Account, act);
        }
    });
}

/// What the server is being asked, or why it couldn't say. A status: screen readers announce it
/// when it changes.
fn status(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    let working = [
        (LIST, tr("Loading your files…")),
        (CREATE, tr("Making the file…")),
        (RENAME, tr("Renaming…")),
        (DELETE, tr("Deleting…")),
        (MOVE, tr("Moving…")),
        ("account.folders.create", tr("Making the folder…")),
        ("account.folders.rename", tr("Renaming…")),
        ("account.folders.move", tr("Moving…")),
        ("account.folders.delete", tr("Deleting…")),
    ];
    if let Some((_, text)) = working.iter().find(|(c, _)| app.session.waiting_for(c)) {
        return crate::loading::busy_line(ui, text);
    }
    // The desktop app can't reach the server: the list is the one kept, and what is done goes on.
    if let Some(a) = app.session.account().filter(|a| a.desktop && a.offline) {
        let last = a.listed.map(|at| trf("The files are as they were at {when}.", &[("when", &utc_date(at))]));
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            let text = crate::unified::offline_text();
            let resp = ui.label(RichText::new(text).font(regular(12.0)).color(t.warning));
            a11y::live_status(&resp, text);
            if let Some(last) = last {
                ui.label(RichText::new(last).font(regular(12.0)).color(t.text_secondary));
            }
            again = widgets::button(ui, tr("Try again"), false, true).clicked();
        });
        if again {
            refresh(app, &ui.ctx().clone());
        }
        return;
    }
    let Some(why) = app.session.account().and_then(|a| a.problem.clone()) else { return };
    let mut again = false;
    ui.horizontal(|ui| {
        let text = trf("Couldn't reach your account's files: {why}", &[("why", &why)]);
        let resp = ui.label(RichText::new(&text).font(regular(12.0)).color(t.danger));
        a11y::status(&resp, &text, "");
        again = widgets::button(ui, tr("Try again"), false, true).clicked();
    });
    if again {
        refresh(app, &ui.ctx().clone());
    }
}

/// What the user did in the list: choose a file, open it (a file that was never opened here can't
/// be while the server is away), or start renaming or deleting it.
fn apply(app: &mut FigApp, ctx: &egui::Context, rows: &[Row], listing: &Listing, act: Act) {
    if let Act::Move(id, name) = act {
        return folders::apply(app, ctx, Source::Account, folders::Act::Move(Item::File(id), name));
    }
    let a = &mut app.ui.home_view.account;
    match act {
        Act::Select(id) => a.selected = Some(id),
        Act::Open(id) => {
            a.selected = Some(id.clone());
            if rows.iter().find(|f| f.id == id).is_some_and(|f| listing.out_of_reach(f)) {
                app.toast(tr("This file isn't on this computer yet: open it once while you are online"));
            } else {
                open(app, &id);
            }
        }
        Act::Rename(id, name) => {
            a.rename = Some((id, name));
            a.focus_rename = true;
        }
        Act::Delete(id, name) => a.remove = Some((id, name)),
        Act::Move(..) => {}
        Act::Sort(sort) => a.sort = sort,
        Act::View(view) => {
            set_view(&mut app.session.prefs, view);
            app.services.save_prefs(&app.session.prefs);
        }
    }
}

/// Escape closes the section's dialogs.
pub fn dialog_keys(app: &mut FigApp, ctx: &egui::Context) {
    let a = &mut app.ui.home_view.account;
    if (a.remove.is_some() || a.rename.is_some()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        a.remove = None;
        a.rename = None;
    }
}

/// The confirmation of Delete…, and Rename….
pub fn dialogs(app: &mut FigApp, ctx: &egui::Context) {
    folders::dialogs(app, ctx);
    dialog_keys(app, ctx);
    let t = Tokens::get(ctx);
    if let Some((id, name)) = app.ui.home_view.account.remove.take() {
        let (mut open, mut cancel, mut go) = (true, false, false);
        crate::dialogs::window(tr("Delete file"), ctx).id(egui::Id::unique("Delete account file")).show_dialog(ctx, tr("Delete file"), &mut open, |ui| {
            ui.set_width(380.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            widgets::label(ui, &trf("Delete {name} from your account?", &[("name", &name)]), t.text);
            widgets::label(
                ui,
                tr("The file is deleted from the server for good: nobody can open it again, and this can't be undone. Copies that are open stay with whoever has them."),
                t.danger,
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                go = widgets::button(ui, tr("Delete"), true, true).clicked();
                cancel = widgets::button(ui, tr("Cancel"), false, true).clicked();
            });
        });
        if go {
            let said = trf("{name} was deleted", &[("name", &name)]);
            app.run_background(ctx, DELETE, json!({"id": id}), Box::new(move |app, _, _| app.toast_from(Origin::Server, said)));
        } else if open && !cancel {
            app.ui.home_view.account.remove = Some((id, name));
        }
    }
    if let Some((id, mut name)) = app.ui.home_view.account.rename.take() {
        let (mut open, mut cancel, mut go) = (true, false, false);
        let focus = std::mem::take(&mut app.ui.home_view.account.focus_rename);
        crate::dialogs::window(tr("Rename file"), ctx).id(egui::Id::unique("Rename account file")).show_dialog(
            ctx,
            tr("Rename file"),
            &mut open,
            |ui| {
                ui.set_width(380.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                widgets::label(ui, tr("The name in your list of files. The document inside keeps its own name."), t.text_secondary);
                let resp = widgets::text_input(ui, egui::Id::unique("account_rename"), &mut name, 380.0, tr("File name"));
                a11y::text(&resp, tr("File name"), &name);
                if focus {
                    resp.request_focus();
                }
                go = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    go |= widgets::button(ui, tr("Rename"), true, !name.trim().is_empty()).clicked();
                    cancel = widgets::button(ui, tr("Cancel"), false, true).clicked();
                });
            },
        );
        if go && !name.trim().is_empty() {
            app.run_background(ctx, RENAME, json!({"id": id, "name": name.trim()}), Box::new(|_, _, _| {}));
        } else if open && !cancel {
            app.ui.home_view.account.rename = Some((id, name));
        }
    }
}

/// The section's state for `ui.inspect`.
pub fn inspect(app: &FigApp) -> Value {
    let Some(a) = app.session.account() else { return json!({"signedIn": false}) };
    let files: Option<Vec<Value>> = a.files.as_ref().map(|_| {
        app.session
            .unified_rows()
            .iter()
            .map(|r| {
                let details = if a.desktop { detail_of(r) } else { detail(&json!({"bytes": r.bytes, "updated": r.updated})) };
                let cover = app.ui.home_view.account.covers.state(&r.id);
                let here = app.session.account_presence().and_then(|p| p.get(&r.id));
                json!({"id": r.id, "name": r.name, "detail": details, "state": r.state.id(), "local": r.local, "cover": cover, "folder": r.folder, "present": here})
            })
            .collect()
    });
    let sort = app.ui.home_view.account.sort;
    json!({
        "signedIn": true,
        "open": app.ui.home_view.section == crate::home::Section::Account,
        "view": view_of(&app.session.prefs).id(),
        "sort": sort.key.id(),
        "order": if sort.descending { "desc" } else { "asc" },
        "selected": app.ui.home_view.account.selected,
        "name": a.name,
        "files": files,
        "folder": folders::current(app, Source::Account),
        "folders": app.session.account_folders().map(|f| f.folders.iter().map(|x| json!({"id": x.id, "name": x.name, "parent": x.parent})).collect::<Vec<_>>()),
        "problem": a.problem,
        "offline": a.desktop && a.offline,
        "loading": app.session.waiting_for(LIST),
        "confirmDelete": app.ui.home_view.account.remove.as_ref().map(|r| &r.1),
        "rename": app.ui.home_view.account.rename.as_ref().map(|r| &r.1),
    })
}
