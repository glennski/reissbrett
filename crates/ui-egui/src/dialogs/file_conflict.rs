//! A file changed under its tab (RSB-118): the file was saved by another window or app, or moved,
//! renamed or deleted. A banner over the canvas says so as soon as the app notices (it polls the
//! open files, see `file_refresh_tick`), and the dialog behind its Resolve button, which also opens
//! when a Save is refused, offers the three ways out: reload the file (dropping what is open here),
//! save anyway (replacing the file), or save a copy (keeping both). Every choice runs an engine
//! command (`file.revert`, `file.save {overwrite}`, `file.saveCopy`), so the CLI and MCP have the
//! same choices. Until one is made the tab keeps its changes, and the save can be tried again.

use egui::{Context, Id, Rect, RichText};
use reissbrett_engine::DiskChange;
use serde_json::json;

use crate::FigApp;
use crate::a11y;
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

/// On the tab whose file changed: a banner over the canvas with what happened and a Resolve button.
/// It stays until the tab is settled; the canvas stays usable under it.
pub fn banner(app: &mut FigApp, ctx: &Context, canvas: Rect) {
    let Ok(ds) = app.session.ds() else { return };
    let Some(change) = ds.disk_change() else { return };
    // A branch tab saves its main file: the banner is on the main file's tab.
    if ds.branch_of.is_some() || app.ui.file_conflict.is_some_and(|s| s.uid == ds.uid) {
        return;
    }
    let (uid, text) = (ds.uid, headline(change, &ds.doc.name));
    // Below the banner of a shown version or a focus view, which float in the same place.
    let canvas = if ds.preview.is_some() || ds.focus.is_some() { canvas.with_min_y(canvas.min.y + 52.0) } else { canvas };
    let t = Tokens::get(ctx);
    let resolve = widgets::canvas_banner(ctx, Id::unique("file_changed_banner"), canvas, |ui| {
        let said = ui.label(RichText::new(&text).font(semibold(11.0)).color(t.text));
        // Read out when it appears, wherever the keyboard is.
        a11y::live_status(&said, &text);
        ui.add_space(4.0);
        widgets::button(ui, tr("Resolve…"), true, true).clicked()
    });
    if resolve {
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
    let (file, path, dirty) = (ds.doc.name.clone(), ds.path.clone().unwrap_or_default(), ds.is_dirty());
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut chosen = None;
    let mut cancelled = false;
    let mut safe_button = None;
    super::window(tr("File changed on disk"), ctx).open(&mut open).show(ctx, |ui| {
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
        let options: &[(Choice, &str, &str, bool)] = &[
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
        ];
        for (choice, label, why, shown_here) in options {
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
    if !shown.focused
        && let Some(resp) = safe_button.take()
    {
        resp.request_focus();
        shown.focused = true;
    }
    app.ui.file_conflict = open.then_some(shown);
    if let Some(choice) = chosen {
        resolve(app, i, choice);
    }
}

/// Carry out what the dialog's buttons asked for on tab `i`. A choice that fails leaves the dialog
/// open with the engine's reason shown, so it can be tried again.
fn resolve(app: &mut FigApp, i: usize, choice: Choice) {
    if app.session.active != i {
        app.run("doc.switch", json!({"index": i}));
    }
    let name = app.session.docs.get(i).map(|d| d.doc.name.clone()).unwrap_or_default();
    match choice {
        Choice::Reload => {
            if app.run("file.revert", json!({})).is_some() {
                app.ui.file_conflict = None;
                app.toast(trf("Reloaded {name} from disk", &[("name", &name)]));
            }
        }
        Choice::SaveAnyway => {
            if app.run("file.save", json!({"overwrite": true})).is_some() {
                app.ui.file_conflict = None;
                app.toast(tr("Saved"));
            }
        }
        Choice::SaveCopy => {
            app.ui.file_conflict = None;
            app.save_copy_dialog();
        }
    }
}
