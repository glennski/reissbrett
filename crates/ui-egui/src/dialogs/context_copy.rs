//! The Save a copy dialog for a file that has context entries (RSB-115): which kind of copy, and what
//! each leaves out. A `.figcraft` copy keeps the entries; a compatibility copy for apps that do not
//! know them, and a `.fig` copy (experimental), do not, so the dialog lists the entries that would
//! be missing and offers to write each text as a `.md` file beside the copy. The file you have open
//! keeps its entries either way.

use crate::dialogs::DialogExt;
use egui::Context;
use serde_json::json;

use super::window;
use crate::FigApp;
use crate::context_panel::{self, CopyKind};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::widgets;

/// The kinds on offer: what is picked, its row and what it writes.
const KINDS: [(CopyKind, &str); 3] = [
    (CopyKind::Native, crate::i18n::tr_noop(".figcraft: everything, with the context entries")),
    (CopyKind::Compat, crate::i18n::tr_noop(".figcraft without context, for apps that do not know it")),
    (CopyKind::Fig, crate::i18n::tr_noop(".fig (experimental): without context")),
];

pub(super) fn copy_dialog(app: &mut FigApp, ctx: &Context) {
    let Some(mut kind) = app.ui.context.copy else { return };
    let Ok(doc) = app.session.ds().map(|d| d.doc.clone()) else {
        app.ui.context.copy = None;
        return;
    };
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut go = false;
    let mut markdown = app.ui.context.markdown_copy;
    window(tr("Save a copy"), ctx).show_dialog(ctx, tr("Save a copy"), &mut open, |ui| {
        ui.set_width(380.0);
        for (k, label) in KINDS {
            if widgets::radio(ui, kind == k, tr(label)) {
                kind = k;
            }
        }
        if kind != CopyKind::Native {
            context_panel::loss_notice(ui, &t, &doc, Some(&mut markdown));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, tr("Choose where to save…"), true, true).clicked() {
                go = true;
            }
        });
    });
    app.ui.context.markdown_copy = markdown;
    if go {
        app.ui.context.copy = None;
        save_copy_pick(app, kind);
    } else {
        app.ui.context.copy = open.then_some(kind);
    }
}

/// Ask where the copy goes and write it: a `.figcraft` copy with or without the entries, or a
/// `.fig` export. The Markdown beside it is written once the copy is.
fn save_copy_pick(app: &mut FigApp, kind: CopyKind) {
    let Ok(name) = app.session.doc().map(|d| d.name.clone()) else { return };
    let ext = if kind == CopyKind::Fig { "fig" } else { "figcraft" };
    let markdown = kind != CopyKind::Native && app.ui.context.markdown_copy;
    app.pick_save(tr("Save a copy"), &format!("{}.{ext}", reissbrett_engine::cmd::file::slug_file_name(&name)), &[ext], move |app, p| {
        let mut params = json!({"path": p.to_string_lossy()});
        if kind == CopyKind::Compat {
            params["compat"] = json!(true);
        }
        let Some(r) = app.run("file.saveCopy", params) else { return };
        let path = r["path"].as_str().unwrap_or_default().to_string();
        let left_out = r["contextLoss"].as_array().map_or(0, Vec::len);
        let message = match left_out {
            0 => crate::i18n::trf("Saved a copy to {path}", &[("path", &path)]),
            n => crate::i18n::trn("Saved a copy to {path}; {n} context entries were left out", n, &[("path", &path)]),
        };
        app.toast(crate::export_panel::with_motion_note(message, &r));
        if markdown {
            context_panel::write_markdown_beside(app, &path);
        }
    });
}

impl FigApp {
    /// Save a copy: when the file has context entries, the dialog asks which kind first.
    pub(crate) fn save_copy_with_context(&mut self) -> bool {
        if self.session.doc().is_ok_and(|d| d.context.is_empty()) {
            return false;
        }
        self.ui.context.copy = Some(CopyKind::Native);
        true
    }
}
