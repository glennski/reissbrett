//! Covers of an account's files (`docs/server-accounts.md`, "Covers"): the small picture of a
//! file's first page that the home screen's cards show. The app that has the file open draws it and
//! sends it; the server only keeps it, so a browser, which has no copy of the file, shows it too.
//!
//! - `GET /api/v1/files/{id}/cover[?since=N]`: `{"version": N, "png": "<base64>"}`, or
//!   `{"version": N, "unchanged": true}` when `since` is the version kept, or `{"version": 0}` when
//!   the file has no cover.
//! - `POST /api/v1/files/{id}/cover` with `{"png": "<base64>"}`: keeps it and answers
//!   `{"version": N}`; an empty `png` removes the cover.
//!
//! Only the account that owns the file may read or set its cover (anyone else gets the same `404` as
//! for a file that doesn't exist). A cover is a PNG of at most [`MAX_COVER_BYTES`] bytes and
//! [`MAX_COVER_SIDE`] pixels a side, and is decoded before it is kept, so what is stored is a picture
//! and nothing else. The version is the time it was kept (milliseconds), so it changes with every set.
//!
//! A cover is a flat file beside the account data, `cover.<account>.<file>.png` (the store treats
//! every folder of the data directory as a file, so a folder of covers would be one too). It goes
//! when its file does, and any cover whose file is gone is swept when the account sets one.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use reissbrett_collab_net::hub::HttpResponse;
use reissbrett_engine::live::{MAX_COVER_BYTES, MAX_COVER_SIDE, cover_png_size};
use serde_json::{Value, json};

use super::api::{Asker, answer, body, fail};
use super::util::Pairs;
use super::{Ctx, Req};
use crate::disk;

/// Longest base64 text a cover can be (its bytes' four thirds, and a little room).
const MAX_BASE64: usize = MAX_COVER_BYTES / 3 * 4 + 8;

const PREFIX: &str = "cover.";
const SUFFIX: &str = ".png";

/// An id as the server makes them: nothing a path could be bent with.
fn safe(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn path_of(cx: &Ctx, account: &str, file: &str) -> Option<PathBuf> {
    (safe(account) && safe(file)).then(|| cx.accounts.dir().join(format!("{PREFIX}{account}.{file}{SUFFIX}")))
}

/// The version of the cover at `path` (when it was kept, in milliseconds), if there is one.
fn version_of(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let ms = u64::try_from(modified.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()?;
    Some(ms.max(1))
}

fn not_yours() -> HttpResponse {
    fail(404, "not_found", "There is no such file in your account.")
}

fn owns(cx: &Ctx, account: &str, file: &str) -> bool {
    cx.store.with(|s| s.account_files(account).iter().any(|f| f.id == file))
}

/// `GET /files/{id}/cover`.
pub(super) fn get(cx: &Ctx, req: &Req, who: &Asker, file: &str) -> HttpResponse {
    if !owns(cx, &who.account.id, file) {
        return not_yours();
    }
    let none = || answer(200, &json!({"version": 0}));
    let Some(path) = path_of(cx, &who.account.id, file) else { return none() };
    let Some(version) = version_of(&path) else { return none() };
    if Pairs::parse(&req.http.query).get("since").parse::<u64>().ok() == Some(version) {
        return answer(200, &json!({"version": version, "unchanged": true}));
    }
    match disk::read_capped(&path, u64::try_from(MAX_COVER_BYTES).unwrap_or(u64::MAX)) {
        Ok(bytes) if cover_png_size(&bytes).is_some() => {
            answer(200, &json!({"version": version, "png": base64::engine::general_purpose::STANDARD.encode(bytes)}))
        }
        _ => none(),
    }
}

/// `POST /files/{id}/cover`.
pub(super) fn set(cx: &Ctx, req: &Req, who: &Asker, file: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if !owns(cx, &who.account.id, file) {
        return not_yours();
    }
    let Some(path) = path_of(cx, &who.account.id, file) else { return not_yours() };
    let Some(b64) = v.get("png").and_then(Value::as_str) else {
        return fail(400, "bad_request", "Send the picture as {\"png\": \"<base64>\"} (an empty string removes the cover).");
    };
    if b64.is_empty() {
        let _ = fs::remove_file(&path);
        return answer(200, &json!({"version": 0}));
    }
    if b64.len() > MAX_BASE64 {
        return fail(413, "too_large", &format!("A cover is at most {MAX_COVER_BYTES} bytes."));
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) else {
        return fail(400, "bad_request", "The picture isn't valid base64.");
    };
    let Some((w, h)) = cover_png_size(&bytes) else {
        return fail(400, "refused", &format!("A cover is a PNG of at most {MAX_COVER_SIDE} pixels a side and {MAX_COVER_BYTES} bytes."));
    };
    // What the header says is checked against the picture itself: it must decode, to that size.
    match reissbrett_format::thumbnail::decode_thumbnail(&bytes, MAX_COVER_SIDE) {
        Some(t) if (t.width, t.height) == (w, h) => {}
        _ => return fail(400, "refused", "The picture isn't a PNG this server can read."),
    }
    if let Err(e) = disk::write_atomic(&path, &bytes) {
        log::error!("can't keep a cover: {e}");
        return fail(500, "server_error", "The server couldn't keep the cover. Its log says why.");
    }
    sweep(cx, &who.account.id);
    match version_of(&path) {
        Some(version) => answer(200, &json!({"version": version})),
        None => fail(500, "server_error", "The server couldn't keep the cover. Its log says why."),
    }
}

/// The cover of `file` goes with it.
pub(super) fn forget(cx: &Ctx, account: &str, file: &str) {
    if let Some(path) = path_of(cx, account, file) {
        let _ = fs::remove_file(path);
    }
}

/// Remove the covers of `account` whose file isn't there any more.
fn sweep(cx: &Ctx, account: &str) {
    let have: Vec<String> = cx.store.with(|s| s.account_files(account).into_iter().map(|f| f.id).collect());
    let mine = format!("{PREFIX}{account}.");
    let Ok(entries) = fs::read_dir(cx.accounts.dir()) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(file) = name.strip_prefix(&mine).and_then(|r| r.strip_suffix(SUFFIX)) else { continue };
        if !have.iter().any(|f| f == file) {
            let _ = fs::remove_file(e.path());
        }
    }
}
