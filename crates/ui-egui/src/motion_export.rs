//! GIF and video export off the UI thread (RSB-24): the window stays usable while the frames are
//! drawn and encoded, and a card at the top says how far it is and can stop it. The Export dialog
//! and the control channel both start theirs here; the engine does the work
//! ([`reissbrett_engine::cmd::motion::RenderedExport`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use egui::Context;
use reissbrett_engine::cmd::motion::{RenderedExport, is_rendered_export};
use reissbrett_engine::file_access::{Roots, confined};
use serde_json::{Value, json};

use crate::FigApp;
use crate::control::{ControlReply, ControlRequest};
use crate::i18n::{tr, trf};

/// The export under way.
pub(crate) struct Running {
    /// The file's name, or the format of one asked for without a file.
    name: String,
    /// Steps done and in all.
    progress: Arc<(AtomicU32, AtomicU32)>,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Result<Value, String>>,
    /// Who asked over the control channel; `None`: the window, which says how it went.
    reply: Option<(Sender<ControlReply>, Value)>,
}

const BUSY: &str = "an export is already running: wait for it or cancel it in the window";

fn start(
    app: &mut FigApp,
    job: RenderedExport,
    name: String,
    roots: Option<Arc<Roots>>,
    reply: Option<(Sender<ControlReply>, Value)>,
) -> Result<(), String> {
    let progress = Arc::new((AtomicU32::new(0), AtomicU32::new(0)));
    let stop = Arc::new(AtomicBool::new(false));
    let (seen, stopped) = (progress.clone(), stop.clone());
    let run = move || {
        confined(roots.as_ref(), || {
            job.run(&mut |done, all| {
                seen.0.store(done, Ordering::Relaxed);
                seen.1.store(all, Ordering::Relaxed);
                !stopped.load(Ordering::Relaxed)
            })
        })
        .map_err(|e| e.to_string())
    };
    let thread = std::thread::Builder::new()
        .name("reissbrett-motion-export".into())
        .stack_size(reissbrett_render::RENDER_STACK)
        .spawn(run)
        .map_err(|e| e.to_string())?;
    app.ui.motion_export = Some(Running { name, progress, stop, thread, reply });
    if let Some(ctx) = &app.ui_context {
        ctx.request_repaint();
    }
    Ok(())
}

/// Asks where to save the GIF or video `params` (of `motion.export`) describe, and starts it. A
/// call that can't work is said before the save dialog.
pub(crate) fn save(app: &mut FigApp, mut params: Value, file: String) {
    // (`map`: the web's `RenderedExport` can't exist, which would make the pattern irrefutable.)
    if let Err(e) = RenderedExport::prepare(&app.session, &params).map(drop) {
        app.toast(e.to_string());
        return;
    }
    let format = params["format"].as_str().unwrap_or_default().to_string();
    app.pick_save(tr("Export"), &file, &[&format], move |app, path| {
        params["path"] = json!(path.to_string_lossy());
        let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let started = match app.ui.motion_export {
            Some(_) => Err(BUSY.to_string()),
            None => RenderedExport::prepare(&app.session, &params).map_err(|e| e.to_string()).and_then(|job| start(app, job, name, None, None)),
        };
        if let Err(e) = started {
            app.toast(e);
        }
    });
}

/// Whether a control request is a GIF or video export, which is answered by [`answer`].
pub(crate) fn takes(r: &ControlRequest) -> bool {
    r.method == "engine.execute"
        && r.params.get("command").and_then(Value::as_str).is_some_and(|c| is_rendered_export(c, r.params.get("params").unwrap_or(&Value::Null)))
}

/// Starts the export a control request asks for; it is replied to when the file is done.
pub(crate) fn answer(app: &mut FigApp, r: ControlRequest) {
    let params = r.params.get("params").cloned().unwrap_or_else(|| json!({}));
    let prepared = match app.ui.motion_export {
        Some(_) => Err(BUSY.to_string()),
        None => confined(r.roots.as_ref(), || {
            crate::control::in_document(app, &r.params, |s| RenderedExport::prepare(s, &params).map_err(|e| e.to_string()))
        }),
    };
    let text = |key| params.get(key).and_then(Value::as_str);
    let file = text("path").and_then(|p| std::path::Path::new(p).file_name()).map(|f| f.to_string_lossy().into_owned());
    let name = file.unwrap_or_else(|| text("format").unwrap_or("animation").to_ascii_uppercase());
    let ControlRequest { id, reply, roots, .. } = r;
    let failed = match prepared {
        Ok(job) => start(app, job, name, roots, Some((reply.clone(), id.clone()))).err(),
        Err(e) => Some(e),
    };
    if let Some(e) = failed {
        let _ = reply.send(ControlReply { id, result: Err(e) });
    }
}

/// Takes a finished export: replies to who asked, or says how it went.
pub(crate) fn tick(app: &mut FigApp, ctx: &Context) {
    let Some(run) = app.ui.motion_export.take_if(|r| r.thread.is_finished()) else {
        if app.ui.motion_export.is_some() {
            crate::clock::repaint_in(ctx, 0.1);
        }
        return;
    };
    let cancelled = run.stop.load(Ordering::Relaxed);
    let result = run.thread.join().unwrap_or_else(|_| Err("the export failed unexpectedly: no file was written".to_string()));
    match (run.reply, result) {
        (Some((reply, id)), result) => {
            let _ = reply.send(ControlReply { id, result });
        }
        (None, Ok(done)) => app.toast(crate::dialogs::motion_exported(&run.name, &done)),
        (None, Err(_)) if cancelled => app.toast(tr("Export cancelled")),
        (None, Err(e)) => app.toast(trf("Couldn't export {name}: {error}", &[("name", &run.name), ("error", &e)])),
    }
    ctx.request_repaint();
}

/// The progress card of the export under way, with its Cancel button.
pub(crate) fn show(app: &mut FigApp, ctx: &Context) {
    let motion = !app.reduce_motion();
    let Some(run) = &app.ui.motion_export else { return };
    let (done, all) = (run.progress.0.load(Ordering::Relaxed), run.progress.1.load(Ordering::Relaxed));
    let percent = u64::from(done) * 100 / u64::from(all.max(1));
    let title = trf("Exporting {name}", &[("name", &run.name)]);
    let body = format!("{percent} %");
    let cancel = [tr("Cancel")];
    let card =
        crate::notice_card::Card { kind: crate::notice_card::Kind::Progress, title: &title, body: &body, actions: &cancel, left: None, motion };
    let canvas = if app.canvas.rect.width() > 0.0 { app.canvas.rect } else { ctx.content_rect() };
    let below = (crate::notice_card::taken_above(ctx, Some(crate::notice_card::Slot::Export)) - canvas.min.y).max(0.0);
    let reply = crate::notice_card::show(ctx, egui::Id::unique("motion_export_progress"), canvas, below, &card, 0.0);
    crate::notice_card::note(ctx, crate::notice_card::Slot::Export, reply.bottom + 8.0);
    if reply.action == Some(0) {
        run.stop.store(true, Ordering::Relaxed);
    }
}
