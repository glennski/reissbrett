//! A file changed under its tab (RSB-118): the file was saved by another window or app, or moved,
//! renamed or deleted. A banner over the canvas says so as soon as the app notices (it polls the
//! open files, see `file_refresh_tick`), and the dialog behind its Resolve button, which also opens
//! when a Save is refused, offers the three ways out: reload the file (dropping what is open here),
//! save anyway (replacing the file), or save a copy (keeping both). Every choice runs an engine
//! command (`file.revert`, `file.save {overwrite}`, `file.saveCopy`), so the CLI and MCP have the
//! same choices. Until one is made the tab keeps its changes, and the save can be tried again.

use crate::dialogs::DialogExt;
use egui::{Context, Id, Rect, RichText};
use reissbrett_engine::DiskChange;
use serde_json::json;

use crate::FigApp;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

/// The open dialog: the tab it is about (its uid), and whether the keyboard went to its button yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    uid: u64,
    focused: bool,
}

/// What the dialog's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Reload,
    SaveAnyway,
    SaveCopy,
}

/// Open the dialog for the tab `uid`.
pub fn open(app: &mut FigApp, uid: u64) {
    app.ui.file_conflict = Some(Shown { uid, focused: false });
}

/// After a Save that failed: when the file changed under the tab, the dialog opens for it.
pub fn after_refused_save(app: &mut FigApp) {
    let tab = reissbrett_engine::branches::file_tab(&app.session);
    if let Some(ds) = app.session.docs.get(tab).filter(|d| d.disk_change().is_some()) {
        let uid = ds.uid;
        open(app, uid);
    }
}

/// The tab's file is not what the tab read or wrote last, in a line.
fn headline(change: DiskChange, file: &str) -> String {
    match change {
        DiskChange::Changed => trf("{file} was changed by another window or app", &[("file", &file)]),
        DiskChange::Missing => trf("{file} was moved, renamed or deleted", &[("file", &file)]),
    }
}

/// The banner of the active tab, if it has one: its tab (uid), what happened and the line it says.
fn banner_of(app: &FigApp) -> Option<(u64, DiskChange, String)> {
    let ds = app.session.ds().ok()?;
    let change = ds.disk_change()?;
    // A branch tab saves its main file: the banner is on the main file's tab.
    if ds.branch_of.is_some() || app.ui.file_conflict.is_some_and(|s| s.uid == ds.uid) {
        return None;
    }
    Some((ds.uid, change, headline(change, &ds.file_name())))
}

/// The window's title: what happened to the file.
fn title(change: DiskChange) -> &'static str {
    match change {
        DiskChange::Changed => tr("File changed on disk"),
        DiskChange::Missing => tr("File missing from disk"),
    }
}

/// The buttons of the dialog: what each does, its label, why in a line, and whether it is offered.
fn options(change: DiskChange, dirty: bool) -> [(Choice, &'static str, &'static str, bool); 3] {
    [
        (
            Choice::Reload,
            if dirty { tr("Reload (discard my changes)") } else { tr("Reload") },
            tr("Take the file as it is on disk. What you changed here since you last saved is dropped and cannot be undone."),
            change == DiskChange::Changed,
        ),
        (
            Choice::SaveAnyway,
            if change == DiskChange::Missing { tr("Save here again") } else { tr("Save anyway (overwrite)") },
            if change == DiskChange::Missing {
                tr("Write this window's version to the old place again. If the file was moved or renamed, you will have two files.")
            } else {
                tr("Replace the file on disk with this window's version. What the other window or app saved is lost.")
            },
            true,
        ),
        (
            Choice::SaveCopy,
            tr("Save as copy…"),
            tr("Keep this window's version in a new file and leave the file on disk as it is. This window stays on the original."),
            true,
        ),
    ]
}

/// What `ui.inspect` reports (`fileConflict`): the banner (its role and the line a screen reader
/// reads) and the open dialog (its title and the buttons in Tab order), so automation can check
/// both without a screenshot. Null while no tab has a changed file and no dialog is open.
pub fn inspect(app: &FigApp) -> serde_json::Value {
    let banner = banner_of(app).map(|(uid, change, text)| {
        let tab = app.session.docs.iter().find(|d| d.uid == uid).map(|d| d.file_name());
        json!({"tab": tab, "change": change_id(change), "role": "status", "name": text, "button": tr("Resolve…")})
    });
    let dialog = app.ui.file_conflict.and_then(|shown| {
        let ds = app.session.docs.iter().find(|d| d.uid == shown.uid)?;
        let change = ds.disk_change()?;
        let buttons: Vec<&str> = options(change, ds.is_dirty()).iter().filter(|o| o.3).map(|o| o.1).chain(std::iter::once(tr("Cancel"))).collect();
        Some(json!({"tab": ds.file_name(), "change": change_id(change), "title": title(change), "buttons": buttons, "keyboardInside": shown.focused}))
    });
    if banner.is_none() && dialog.is_none() {
        return serde_json::Value::Null;
    }
    json!({"banner": banner, "dialog": dialog})
}

fn change_id(change: DiskChange) -> &'static str {
    match change {
        DiskChange::Changed => "changed",
        DiskChange::Missing => "missing",
    }
}

/// On the tab whose file changed: a warning notice over the canvas ([`crate::notice_card`]) with what
/// happened and a Resolve button. It stays until the tab is settled; the canvas stays usable under it.
pub fn banner(app: &mut FigApp, ctx: &Context, canvas: Rect) {
    let Some((uid, _, text)) = banner_of(app) else { return };
    let Ok(ds) = app.session.ds() else { return };
    // Below the bar of a shown version or a focus view and a lost connection's notice.
    let below = (crate::notice_card::taken_above(ctx, Some(crate::notice_card::Slot::Conflict)) - canvas.min.y).max(0.0);
    let card = crate::notice_card::Card {
        kind: crate::notice_card::Kind::Warning,
        title: &text,
        body: "",
        actions: &[tr("Resolve…")],
        left: None,
        motion: !app.reduce_motion(),
    };
    let reply = crate::notice_card::show(ctx, Id::unique("file_changed_banner"), canvas, below, &card, 0.0);
    crate::notice_card::note(ctx, crate::notice_card::Slot::Conflict, reply.bottom + 8.0);
    if reply.action.is_some() {
        open(app, uid);
    }
}

/// The dialog, while open. Escape and the close button leave the tab as it is (the banner stays).
pub fn show(app: &mut FigApp, ctx: &Context) {
    let Some(mut shown) = app.ui.file_conflict else { return };
    let Some(i) = app.session.docs.iter().position(|d| d.uid == shown.uid) else {
        app.ui.file_conflict = None;
        return;
    };
    let ds = &app.session.docs[i];
    // Settled meanwhile (the file is as the tab has it again, or the tab was reloaded).
    let Some(change) = ds.disk_change() else {
        app.ui.file_conflict = None;
        return;
    };
    let (file, path, dirty) = (ds.file_name(), ds.path.clone().unwrap_or_default(), ds.is_dirty());
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut chosen = None;
    let mut cancelled = false;
    let mut safe_button = None;
    super::window(title(change), ctx).show_dialog(ctx, title(change), &mut open, |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new(headline(change, &file)).font(semibold(12.0)).color(t.text));
        ui.add_space(6.0);
        let what = match (change, dirty) {
            (DiskChange::Changed, true) => {
                tr("It was saved after you opened or last saved it here. Your changes in this window are still here: nothing has been lost, and nothing is replaced until you choose.")
            }
            (DiskChange::Changed, false) => {
                tr("It was saved after you opened or last saved it here, and this window could not take that in yet. You have no unsaved changes here.")
            }
            (DiskChange::Missing, _) => {
                tr("There is no file at its place any more. Your changes in this window are still here: nothing has been lost until you choose.")
            }
        };
        ui.label(RichText::new(what).font(regular(11.0)).color(t.text_secondary));
        if !path.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&path).font(regular(11.0)).color(t.text_secondary));
        }
        ui.add_space(12.0);
        let options = options(change, dirty);
        for (choice, label, why, shown_here) in &options {
            if !shown_here {
                continue;
            }
            let resp = widgets::button(ui, label, false, true);
            if *choice == Choice::SaveCopy {
                safe_button = Some(resp.clone());
            }
            if resp.clicked() {
                chosen = Some(*choice);
            }
            ui.label(RichText::new(*why).font(regular(11.0)).color(t.text_secondary));
            ui.add_space(8.0);
        }
        cancelled = widgets::button(ui, tr("Cancel"), false, true).clicked();
    });
    if cancelled {
        open = false;
    }
    // The keyboard starts in the dialog, on the choice that neither drops changes nor replaces the file.
    // Asked for again each frame until it is there: the window is only measured in its first frame,
    // and a request made then can be lost, which `keyboardInside` must not claim.
    if !shown.focused
        && let Some(resp) = safe_button.take()
    {
        if resp.has_focus() {
            shown.focused = true;
        } else {
            resp.request_focus();
        }
    }
    app.ui.file_conflict = open.then_some(shown);
    if let Some(choice) = chosen {
        resolve(app, i, choice);
    }
}

/// What the toast says after Save anyway: a plain "Saved", unless the file was gone and has been
/// written to its old place again, which can leave a second copy where it was moved to.
fn saved_text(saved: &serde_json::Value, name: &str) -> String {
    match (saved["recreated"].as_bool(), saved["path"].as_str()) {
        (Some(true), Some(path)) => trf(
            "Saved {name} at its old place again: {path}. If the file was moved or renamed, you now have two files.",
            &[("name", &name), ("path", &path)],
        ),
        _ => tr("Saved").to_string(),
    }
}

/// Carry out what the dialog's buttons asked for on tab `i`. A choice that fails leaves the dialog
/// open with the engine's reason shown, so it can be tried again.
fn resolve(app: &mut FigApp, i: usize, choice: Choice) {
    if app.session.active != i {
        app.run("doc.switch", json!({"index": i}));
    }
    let name = app.session.docs.get(i).map(|d| d.file_name()).unwrap_or_default();
    match choice {
        Choice::Reload => {
            if app.run("file.revert", json!({})).is_some() {
                app.ui.file_conflict = None;
                app.toast(trf("Reloaded {name} from disk", &[("name", &name)]));
            }
        }
        Choice::SaveAnyway => {
            if let Some(saved) = app.run("file.save", json!({"overwrite": true})) {
                app.ui.file_conflict = None;
                app.toast(saved_text(&saved, &name));
            }
        }
        Choice::SaveCopy => {
            app.ui.file_conflict = None;
            app.save_copy_dialog();
        }
    }
}
