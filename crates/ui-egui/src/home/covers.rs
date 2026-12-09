//! The covers of Your files' cards: the picture of each file's first page, kept on the server beside
//! the file (`docs/server-accounts.md`, "Covers") and asked for like any other answer of the
//! account, through the commands `account.files.cover` and `account.files.setCover`.
//!
//! Showing: a card that is on screen says which file and when it last changed ([`Covers::picture`]);
//! the next tick asks the server for the ones it hasn't the picture of (one request at a time, the
//! cards in view only), and the picture it answers with is decoded on a thread of its own and made
//! a texture, so neither the network nor the decoding holds a frame. A file the server has no
//! picture of, or can't be asked about, simply keeps the card's placeholder: a cover never fails
//! the list. A file that changed (its date on the server is newer) is asked for again, and the
//! server says `unchanged` for a picture it has already sent.
//!
//! Making: whoever has a file open draws its cover, on the same thread, from the document as it
//! is, once it has been still for [`IDLE`] seconds after a change, and sends it (`setCover`). A file
//! that was only opened is not drawn again; one the server has no cover of is, once.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use egui::TextureId;
use reissbrett_engine::doc::Document;
use reissbrett_engine::live::{CoverRender, MAX_COVER_SIDE, render_cover};
use serde_json::{Value, json};

use crate::FigApp;

const ASK: &str = "account.files.cover";
const SET: &str = "account.files.setCover";

/// Seconds a file has to be unchanged before its cover is drawn again.
const IDLE: f64 = 4.0;

/// What is known of one file's cover.
#[derive(Default)]
struct Cover {
    /// The file's date on the server when the picture was last asked for: a later one asks again.
    asked: Option<u64>,
    /// The version of the picture the texture is.
    version: u64,
    texture: Option<(egui::TextureHandle, [usize; 2])>,
    /// The server has no cover of it.
    missing: bool,
    /// It couldn't be had (asked again when the list is).
    failed: bool,
}

/// A file that is open: when it last changed and what its cover was last drawn for.
struct Watch {
    file: String,
    revision: u64,
    changed_at: f64,
    /// The revision its cover was drawn for (`None`: not yet).
    sent: Option<u64>,
}

/// The state of the covers; part of the section's.
#[derive(Default)]
pub struct Covers {
    files: HashMap<String, Cover>,
    /// The cards in view when the last frame was drawn (id and date), in the order drawn.
    wanted: Vec<(String, u64)>,
    frame: u64,
    watch: HashMap<u64, Watch>,
    /// The open file whose cover is being drawn or sent (one at a time).
    busy: Option<u64>,
    work: Option<Worker>,
}

enum Job {
    Decode(String, u64, Vec<u8>),
    Render(u64, u64, Arc<Document>),
}

enum Reply {
    /// The picture of a file's cover, as pixels (`None`: it couldn't be read).
    Decoded(String, u64, Option<([usize; 2], Vec<u8>)>),
    /// The cover of the open file `uid` drawn for `revision`.
    Rendered(u64, u64, CoverRender),
}

fn run(job: Job) -> Reply {
    match job {
        Job::Decode(id, version, png) => {
            let pixels =
                reissbrett_format::thumbnail::decode_thumbnail(&png, MAX_COVER_SIDE).map(|t| ([t.width as usize, t.height as usize], t.rgba));
            Reply::Decoded(id, version, pixels)
        }
        Job::Render(uid, revision, doc) => Reply::Rendered(uid, revision, render_cover(&doc)),
    }
}

/// Decodes and draws on a thread of its own (on the web, which has none, in place).
struct Worker {
    #[cfg(not(target_arch = "wasm32"))]
    thread: Option<(std::sync::mpsc::Sender<Job>, std::sync::mpsc::Receiver<Reply>)>,
    /// Replies made in place.
    done: Vec<Reply>,
}

impl Worker {
    fn new(ctx: &egui::Context) -> Worker {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, jobs) = std::sync::mpsc::channel::<Job>();
            let (done_tx, rx) = std::sync::mpsc::channel::<Reply>();
            let ctx = ctx.clone();
            let spawned = std::thread::Builder::new().name("reissbrett-covers".into()).spawn(move || {
                while let Ok(job) = jobs.recv() {
                    // A picture that crashes the decoder is one card without a cover, not a crash; the
                    // job still answers (as failed), or the one that waits for it would wait for good.
                    let failed = match &job {
                        Job::Decode(id, version, _) => Reply::Decoded(id.clone(), *version, None),
                        Job::Render(uid, revision, _) => Reply::Rendered(*uid, *revision, CoverRender::Failed),
                    };
                    let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job))).unwrap_or(failed);
                    if done_tx.send(reply).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            let thread = match spawned {
                Ok(_) => Some((tx, rx)),
                Err(e) => {
                    log::warn!("covers: no worker thread ({e}); working in place");
                    None
                }
            };
            Worker { thread, done: Vec::new() }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            Worker { done: Vec::new() }
        }
    }

    fn submit(&mut self, job: Job) {
        #[cfg(not(target_arch = "wasm32"))]
        let job = match &self.thread {
            Some((tx, _)) => match tx.send(job) {
                Ok(()) => return,
                Err(std::sync::mpsc::SendError(job)) => job,
            },
            None => job,
        };
        self.done.push(run(job));
    }

    fn poll(&mut self) -> Vec<Reply> {
        let out = std::mem::take(&mut self.done);
        #[cfg(not(target_arch = "wasm32"))]
        let out = match &self.thread {
            Some((_, rx)) => out.into_iter().chain(rx.try_iter()).collect(),
            None => out,
        };
        out
    }
}

impl Covers {
    /// The picture of the cover of file `id`, last changed at `updated`: asked for when it isn't
    /// here yet (or is of an older state of the file). `None` shows the placeholder.
    pub fn picture(&mut self, ctx: &egui::Context, id: &str, updated: u64) -> Option<(TextureId, [usize; 2])> {
        let frame = ctx.cumulative_frame_nr();
        if self.frame != frame {
            self.frame = frame;
            self.wanted.clear();
        }
        let cover = self.files.entry(id.to_string()).or_default();
        if cover.asked != Some(updated) && !self.wanted.iter().any(|(w, _)| w == id) {
            self.wanted.push((id.to_string(), updated));
        }
        cover.texture.as_ref().map(|(t, size)| (t.id(), *size))
    }

    /// Ask again for the covers that couldn't be had (the list was asked again).
    pub fn retry_failed(&mut self) {
        for c in self.files.values_mut().filter(|c| c.failed) {
            c.failed = false;
            c.asked = None;
        }
    }

    /// Forget everything (signed out).
    fn reset(&mut self) {
        self.files.clear();
        self.wanted.clear();
        self.watch.clear();
        self.busy = None;
    }

    /// How file `id`'s cover stands, for `ui.inspect`: `picture`, `none` (the server has none),
    /// `failed`, or `loading` (not asked or not here yet).
    pub fn state(&self, id: &str) -> &'static str {
        match self.files.get(id) {
            Some(c) if c.texture.is_some() => "picture",
            Some(c) if c.failed => "failed",
            Some(c) if c.missing => "none",
            _ => "loading",
        }
    }

    fn worker(&mut self, ctx: &egui::Context) -> &mut Worker {
        self.work.get_or_insert_with(|| Worker::new(ctx))
    }
}

/// Once a frame, with the others of `background_tick`: take in what the thread made, ask for the
/// next cover in view, and draw the cover of an open file that has been still for a while.
pub fn tick(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    if !super::account::available(app) {
        if !app.ui.home_view.account.covers.files.is_empty() || !app.ui.home_view.account.covers.watch.is_empty() {
            app.ui.home_view.account.covers.reset();
        }
        return;
    }
    take_in(app, ctx);
    ask_next(app, ctx);
    watch_open_files(app, ctx, now);
}

/// Textures of the pictures the thread decoded; the covers the thread drew, sent on.
fn take_in(app: &mut FigApp, ctx: &egui::Context) {
    let replies = match app.ui.home_view.account.covers.work.as_mut() {
        Some(w) => w.poll(),
        None => return,
    };
    for reply in replies {
        match reply {
            Reply::Decoded(id, version, pixels) => {
                let c = app.ui.home_view.account.covers.files.entry(id.clone()).or_default();
                match pixels {
                    Some((size, rgba)) => {
                        let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                        c.texture = Some((ctx.load_texture(format!("cover:{id}"), image, egui::TextureOptions::LINEAR), size));
                        c.version = version;
                        c.failed = false;
                    }
                    None => c.failed = true,
                }
            }
            Reply::Rendered(uid, revision, drawn) => send(app, ctx, uid, revision, drawn),
        }
    }
}

/// The server's answer about file `id`'s cover.
fn answered(app: &mut FigApp, ctx: &egui::Context, id: &str, r: &Value) {
    let covers = &mut app.ui.home_view.account.covers;
    let c = covers.files.entry(id.to_string()).or_default();
    match r["state"].as_str() {
        Some("ready") => {
            let version = r["version"].as_u64().unwrap_or_default();
            c.missing = false;
            match r["png"].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok()) {
                Some(png) => covers.worker(ctx).submit(Job::Decode(id.to_string(), version, png)),
                None => c.failed = true,
            }
        }
        // What is shown is the server's picture still.
        Some("unchanged") => c.missing = false,
        Some("none") => {
            c.texture = None;
            c.missing = true;
            c.failed = false;
            // An open file the server has no cover of gets one drawn.
            for w in covers.watch.values_mut().filter(|w| w.file == id) {
                w.sent = None;
            }
        }
        _ => c.failed = true,
    }
}

/// Ask the server for the next cover of a card in view, when nothing is being asked.
fn ask_next(app: &mut FigApp, ctx: &egui::Context) {
    if app.session.waiting_for(ASK) {
        return;
    }
    let covers = &mut app.ui.home_view.account.covers;
    // Cards that were in view the last frame drawn; a section that isn't shown asks for nothing.
    if covers.frame.saturating_add(1) < ctx.cumulative_frame_nr() {
        covers.wanted.clear();
    }
    let Some(i) = covers.wanted.iter().position(|(id, updated)| covers.files.get(id).is_none_or(|c| c.asked != Some(*updated))) else { return };
    let (id, updated) = covers.wanted.remove(i);
    let c = covers.files.entry(id.clone()).or_default();
    c.asked = Some(updated);
    let mut params = json!({"id": id, "png": true});
    if c.texture.is_some() {
        params["since"] = json!(c.version);
    }
    app.run_background(ctx, ASK, params, Box::new(move |app, ctx, r| answered(app, ctx, &id, &r)));
}

/// The open files of the account: draw the cover of one that changed and has been still.
fn watch_open_files(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    let open: Vec<(String, u64)> =
        app.session.live.iter().filter(|l| l.status.active()).filter_map(|l| Some((l.account.clone()?, l.doc_uid?))).collect();
    let covers = &mut app.ui.home_view.account.covers;
    covers.watch.retain(|uid, _| open.iter().any(|(_, u)| u == uid));
    for (file, uid) in open {
        let Some(d) = app.session.docs.iter().find(|d| d.uid == uid) else { continue };
        let revision = d.revision;
        let missing = covers.files.get(&file).is_some_and(|c| c.missing);
        let w =
            covers.watch.entry(uid).or_insert_with(|| Watch { file, revision, changed_at: now, sent: if missing { None } else { Some(revision) } });
        if w.revision != revision {
            w.revision = revision;
            w.changed_at = now;
        }
        if w.sent == Some(w.revision) || covers.busy.is_some() {
            continue;
        }
        let (still, revision) = (now - w.changed_at, w.revision);
        if still < IDLE {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(IDLE - still + 0.05));
            continue;
        }
        covers.busy = Some(uid);
        let doc = d.document_itself().clone();
        covers.worker(ctx).submit(Job::Render(uid, revision, doc));
    }
}

/// The cover of open file `uid`, drawn for `revision`: sent to the server, unless there is nothing
/// to send (a page with nothing on it, and the server has no cover either), or it couldn't be drawn.
fn send(app: &mut FigApp, ctx: &egui::Context, uid: u64, revision: u64, drawn: CoverRender) {
    let covers = &mut app.ui.home_view.account.covers;
    // Marked at once: a cover that fails is drawn again after the next change, not in a loop.
    let Some(w) = covers.watch.get_mut(&uid) else {
        covers.busy = None;
        return;
    };
    w.sent = Some(revision);
    let file = w.file.clone();
    let missing = covers.files.get(&file).is_some_and(|c| c.missing);
    let png = match drawn {
        CoverRender::Png(png) => base64::engine::general_purpose::STANDARD.encode(png),
        CoverRender::Empty if !missing => String::new(),
        CoverRender::Empty | CoverRender::Failed => {
            covers.busy = None;
            return;
        }
    };
    let id = file.clone();
    let done: crate::Done = Box::new(move |app, _, r| {
        let covers = &mut app.ui.home_view.account.covers;
        covers.busy = None;
        let c = covers.files.entry(id).or_default();
        match r["state"].as_str() {
            // Asked for again, and the server says what is new.
            Some("set") => c.asked = None,
            Some("cleared") => {
                c.texture = None;
                c.missing = true;
                c.asked = None;
            }
            _ => {}
        }
    });
    app.run_background(ctx, SET, json!({"id": file, "png": png}), done);
    // It didn't start (an error was shown): nothing will say it is over.
    if !app.session.waiting_for(SET) {
        app.ui.home_view.account.covers.busy = None;
    }
}
