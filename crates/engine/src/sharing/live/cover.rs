//! The cover of a file of the account (`docs/server-accounts.md`, "Covers"): a small picture of the
//! file's first page that the home screen's cards show, kept on the server beside the file so a
//! browser, which has no copy of the file, shows it too.
//!
//! A cover is drawn by whoever has the file open (the app, from the document it has), never by the
//! server: the first page in the file's stored page order, fitted whole in a picture at most
//! [`COVER_PX`] on its longer side, on the page's own colour. It is the page's content and nothing
//! of the canvas (no dot grid, no selection, no cursors): it is rendered with the options an export
//! uses. A page with nothing on it has no cover (the server's is removed), and the cards show a
//! neutral placeholder for a file without one.
//!
//! `account.files.cover` asks the server for a file's cover, `account.files.setCover` draws it from
//! the open file (or takes a PNG) and sends it. Neither ever fails the command: a cover that can't
//! be had answers with a `state` saying why, so a cover failure never breaks the file list.

use base64::Engine as _;
use reissbrett_doc::Document;
use reissbrett_geom::Rect;
use serde_json::{Value, json};

use super::types::{CoverAnswer, FilesReply, FilesReq, NetReply, NetRequest};
use super::{CommandSpec, EngineError, Result, Session, bad, req_string, spec};

/// Longest side of a cover, in pixels, when it is drawn.
pub const COVER_PX: f64 = 640.0;
/// Largest cover a server keeps or a client reads (bytes of PNG).
pub const MAX_COVER_BYTES: usize = 256 * 1024;
/// Widest or tallest cover a server keeps or a client reads (pixels).
pub const MAX_COVER_SIDE: u32 = 1024;
/// How much taller than wide, or wider than tall, a page may be and still be drawn whole; past it
/// the cover shows the top (or the left) of the page, as wide as that.
const MAX_STRETCH: f64 = 3.0;

/// What drawing a document's cover gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverRender {
    /// The cover, a PNG within [`MAX_COVER_BYTES`] and [`MAX_COVER_SIDE`].
    Png(Vec<u8>),
    /// The first page has nothing on it (or the file has no page): no cover.
    Empty,
    /// The page couldn't be drawn or its picture is too large.
    Failed,
}

/// The part of a page whose content fills `bounds` that its cover shows: all of it, unless it is
/// more than [`MAX_STRETCH`] times taller than wide (or wider than tall), when the top (or the left)
/// of it, as far as that goes. `None` for bounds that are not finite.
pub fn cover_area(bounds: Rect) -> Option<Rect> {
    if ![bounds.x0, bounds.y0, bounds.x1, bounds.y1].iter().all(|v| v.is_finite()) {
        return None;
    }
    // A line, or a layer without size, still has some.
    let (w, h) = (bounds.width().abs().max(1.0), bounds.height().abs().max(1.0));
    let h = h.min(w * MAX_STRETCH);
    let w = w.min(h * MAX_STRETCH);
    let (x, y) = (bounds.x0.min(bounds.x1), bounds.y0.min(bounds.y1));
    Some(Rect::new(x, y, x + w, y + h))
}

/// The cover of `doc`: its first page (in the stored page order, not the one last opened; a divider
/// isn't a page) as it is drawn for an export, without the canvas's dot grid.
pub fn render(doc: &Document) -> CoverRender {
    let Some(page) = doc.first_open_page() else { return CoverRender::Empty };
    let shown = doc.node(page).is_some_and(|p| p.children.iter().any(|c| doc.node(*c).is_some_and(|n| n.visible)));
    let area = doc.page_content_bounds(page).and_then(cover_area).filter(|_| shown);
    let Some(area) = area else { return CoverRender::Empty };
    let mut scale = (COVER_PX / area.width()).min(COVER_PX / area.height()).min(2.0);
    // A picture past the cap is drawn once more, smaller.
    for _ in 0..2 {
        let view = reissbrett_render::View {
            origin: (area.x0, area.y0),
            scale,
            width: (area.width() * scale).ceil().max(1.0) as u32,
            height: (area.height() * scale).ceil().max(1.0) as u32,
        };
        // No `dots`: the canvas's dot grid is a view option, never part of the page.
        let Some(pix) = reissbrett_render::render_view(doc, page, &view, &reissbrett_render::Options::default()) else {
            return CoverRender::Failed;
        };
        match reissbrett_render::encode_png(&pix) {
            Ok(png) if png.len() <= MAX_COVER_BYTES => return CoverRender::Png(png),
            Ok(_) => scale *= 0.6,
            Err(_) => return CoverRender::Failed,
        }
    }
    CoverRender::Failed
}

/// The size of the picture `bytes` if they are a PNG a cover may be: the PNG signature and an
/// `IHDR` that names a size within [`MAX_COVER_SIDE`], at most [`MAX_COVER_BYTES`] long. The
/// picture itself isn't decoded.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() > MAX_COVER_BYTES || bytes.get(..8)? != SIGNATURE || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let side = |from: usize| bytes.get(from..from + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).map(u32::from_be_bytes);
    let (w, h) = (side(16)?, side(20)?);
    let fits = |n: u32| (1..=MAX_COVER_SIDE).contains(&n);
    (fits(w) && fits(h)).then_some((w, h))
}

/// What a server's JSON answer to `GET /api/v1/files/{id}/cover` says: `{"version": N, "png":
/// "<base64>"}` is the cover, `{"version": N, "unchanged": true}` that the asker's version is
/// current, and anything else (`{"version": 0}`) that the file has none. The same for the app's
/// native and its browser client, so both read the wire the same way.
pub fn answer_from_json(v: &Value) -> std::result::Result<CoverAnswer, String> {
    let version = v.get("version").and_then(Value::as_u64).unwrap_or(0);
    if v.get("unchanged").and_then(Value::as_bool) == Some(true) {
        return Ok(CoverAnswer::Unchanged { version });
    }
    match v.get("png").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        None => Ok(CoverAnswer::None),
        Some(b64) => {
            let png = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| "the server's cover couldn't be read".to_string())?;
            Ok(CoverAnswer::Picture { version, png })
        }
    }
}

/// The body of `POST /api/v1/files/{id}/cover`: `{"png": "<base64>"}`, an empty string to remove the cover.
pub fn request_body(png: &[u8]) -> Value {
    json!({"png": base64::engine::general_purpose::STANDARD.encode(png)})
}

/// The version a server's answer to a `POST` of a cover (`{"version": N}`) names.
pub fn version_from_json(v: &Value) -> std::result::Result<u64, String> {
    v.get("version").and_then(Value::as_u64).ok_or_else(|| "the server's answer to the cover couldn't be read".to_string())
}

impl Session {
    /// Ask the server `req` about a cover. Unlike the other questions about the account's files it
    /// leaves the account's own state alone: a cover that can't be had says nothing about the list.
    fn cover_ask(&mut self, req: FilesReq) -> Result<FilesReply> {
        match self.net(NetRequest::AccountFiles(req))?.0 {
            NetReply::AccountFiles(Ok(reply)) => Ok(reply),
            NetReply::AccountFiles(Err(why)) => Err(EngineError::Other(why)),
            _ => Err(EngineError::Other("the server answered something else".into())),
        }
    }
}

/// A file id taken from `p`, or why not.
fn file_id(cmd: &str, p: &Value) -> Result<String> {
    let id = req_string(cmd, p, "id")?.trim().to_string();
    if super::account::valid_id(&id) { Ok(id) } else { Err(bad(cmd, "`id` must be the id of one of your files (`account.files.list`)")) }
}

/// A true-or-false parameter, false when it isn't there.
fn flag(cmd: &str, p: &Value, key: &str) -> Result<bool> {
    match p.get(key) {
        None => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| bad(cmd, format!("`{key}` must be true or false"))),
    }
}

/// An answer that says the cover couldn't be had, and why (never an error).
fn failed(id: &str, why: impl std::fmt::Display) -> Value {
    json!({"id": id, "state": "failed", "why": why.to_string()})
}

fn cover(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.files.cover";
    s.signed(CMD)?;
    let id = file_id(CMD, p)?;
    let (since, with_png) = (p.get("since").and_then(Value::as_u64), flag(CMD, p, "png")?);
    // A file made without the server isn't there to have a cover.
    if s.unified() && s.live.unified.is_draft(&id) {
        return Ok(json!({"id": id, "state": "none"}));
    }
    let answer = match s.cover_ask(FilesReq::Cover { id: id.clone(), since }) {
        Err(EngineError::Waiting) => return Err(EngineError::Waiting),
        Err(e) => return Ok(failed(&id, e)),
        Ok(FilesReply::Cover(answer)) => answer,
        Ok(_) => return Ok(failed(&id, "the server answered something else")),
    };
    Ok(match answer {
        CoverAnswer::None => json!({"id": id, "state": "none"}),
        CoverAnswer::Unchanged { version } => json!({"id": id, "state": "unchanged", "version": version}),
        CoverAnswer::Picture { version, png } => match png_size(&png) {
            None => failed(&id, "the server's picture isn't a PNG a cover may be"),
            Some((width, height)) => {
                let mut r = json!({"id": id, "state": "ready", "version": version, "width": width, "height": height, "bytes": png.len()});
                if with_png {
                    r["png"] = json!(base64::engine::general_purpose::STANDARD.encode(&png));
                }
                r
            }
        },
    })
}

fn set_cover(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.files.setCover";
    s.signed(CMD)?;
    let id = file_id(CMD, p)?;
    // A file made without the server has no cover there; it gets one once it is uploaded and opened.
    if s.unified() && s.live.unified.is_draft(&id) {
        return Ok(json!({"id": id, "state": "skipped", "why": "the file isn't on the server yet"}));
    }
    let png = match p.get("png") {
        // An empty picture removes the cover.
        Some(Value::String(b64)) if b64.trim().is_empty() => Vec::new(),
        Some(Value::String(b64)) => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|e| bad(CMD, format!("`png`: {e}")))?;
            if png_size(&bytes).is_none() {
                return Err(bad(CMD, format!("`png` must be a PNG of at most {MAX_COVER_SIDE} pixels a side and {MAX_COVER_BYTES} bytes")));
            }
            bytes
        }
        None | Some(Value::Null) => {
            // The first page of the file as it is open now.
            let doc = s
                .account_session(&id)
                .and_then(|l| l.doc_uid)
                .and_then(|uid| s.docs.iter().find(|d| d.uid == uid))
                .map(|d| d.document_itself().clone());
            let Some(doc) = doc else { return Err(bad(CMD, "the file isn't open: open it first, or pass `png`")) };
            match render(&doc) {
                CoverRender::Png(png) => png,
                CoverRender::Empty => Vec::new(),
                CoverRender::Failed => return Ok(failed(&id, "the first page couldn't be drawn small enough")),
            }
        }
        Some(_) => return Err(bad(CMD, "`png` is the picture as base64 (an empty string removes the cover)")),
    };
    let bytes = png.len();
    match s.cover_ask(FilesReq::SetCover { id: id.clone(), png }) {
        Err(EngineError::Waiting) => Err(EngineError::Waiting),
        Err(e) => Ok(failed(&id, e)),
        Ok(FilesReply::CoverSet { version }) => {
            Ok(json!({"id": id, "state": if bytes == 0 { "cleared" } else { "set" }, "version": version, "bytes": bytes}))
        }
        Ok(_) => Ok(failed(&id, "the server answered something else")),
    }
}

/// The cover commands (`account.files.cover`, `account.files.setCover`).
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "account.files.cover",
            "Cover of a file in your account",
            "{id (from `account.files.list`), since? (the version of the cover you already have: the answer is `unchanged` when the server's is that one), png? (true: the picture comes with the answer)} → {id, state (ready: the server has a cover | unchanged | none: it has none | failed, with why), version?, width?, height?, bytes?, png? (base64)}: asks the server for the cover of one of your files, the picture of its first page that the home screen's cards show. It answers `failed` rather than an error, so a cover that can't be had never fails what asked for it",
            false,
            cover
        ),
        spec!(
            "account.files.setCover",
            "Set the cover of a file in your account",
            "{id (of a file of your account), png? (base64 PNG of at most 1024 pixels a side and 256 KB; an empty string removes the cover; without it the cover is drawn from the file's first page, which must be open)} → {id, state (set | cleared: the first page has nothing on it | skipped | failed, with why), version?, bytes?}: sends the cover of one of your files to the server, where only you can read it. The picture is the first page in the stored page order, as an export draws it (no canvas dot grid). It answers `failed` rather than an error when the server can't be reached",
            false,
            set_cover
        ),
    ]
}
