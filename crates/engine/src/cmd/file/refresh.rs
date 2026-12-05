//! `file.refresh`: read open files again that another window or app saved since this tab read or
//! wrote them, without losing what the tab holds that the file doesn't.

use super::load::{file_stem, load_path};
use serde_json::{Value, json};

use crate::params::{boolean, string};
use crate::{DiskChange, DocState, EngineError, Result, Session, bad};

/// How often a file is read before `file.refresh` and `file.revert` give up on it: a file being
/// written by another app, a share that hiccups or a read that races a rename succeeds on a
/// later try.
const READ_ATTEMPTS: u32 = 3;

/// The wait before the second read, and twice that before the third.
#[cfg(not(target_arch = "wasm32"))]
const READ_BACKOFF: std::time::Duration = std::time::Duration::from_millis(40);

/// The file at `path` read for a tab, with the stamp of what was read. A read that fails or that
/// another app's write changes underneath is tried again [`READ_ATTEMPTS`] times in all; the last
/// error is returned, so a caller can say the file is tried again later.
pub(super) fn load_stable(path: &str) -> Result<(reissbrett_format::Loaded, Option<crate::library::Stamp>)> {
    let mut last = None;
    for attempt in 0..READ_ATTEMPTS {
        #[cfg(not(target_arch = "wasm32"))]
        if attempt > 0 {
            std::thread::sleep(READ_BACKOFF * attempt);
        }
        // Stamped before reading: a change made during the read is found by the next refresh.
        let before = crate::library::stat(path).ok();
        match load_path(path, None) {
            Ok((loaded, _)) if before == crate::library::stat(path).ok() || attempt + 1 == READ_ATTEMPTS => return Ok((loaded, before)),
            Ok(_) => {}
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| EngineError::Other(format!("{path} keeps changing while it is read"))))
}

/// Which tabs `file.refresh` looks at: every open file, the one named by `path`, or the active one.
fn targets_of(s: &Session, p: &Value) -> Result<Vec<usize>> {
    if boolean(p, "all").unwrap_or(false) {
        return Ok((0..s.docs.len()).collect());
    }
    if let Some(path) = string(p, "path") {
        let tab = s.docs.iter().position(|d| d.branch_of.is_none() && d.path.as_deref().is_some_and(|own| crate::file_access::same_file(own, &path)));
        return tab.map(|i| vec![i]).ok_or_else(|| bad("file.refresh", format!("{path} isn't open")));
    }
    s.docs.get(crate::branches::file_tab(s)).ok_or(EngineError::NoDocument)?;
    Ok(vec![crate::branches::file_tab(s)])
}

/// Why the tab keeps what it has instead of reading its file again, if it does.
fn keeps_local_work(s: &Session, i: usize) -> Option<&'static str> {
    let ds = &s.docs[i];
    if ds.is_dirty() {
        return Some("it has unsaved changes");
    }
    if ds.preview.is_some() {
        return Some("a version is shown");
    }
    if s.live().doc_uid == Some(ds.uid) {
        return Some("it is in a live session");
    }
    if s.docs.iter().any(|d| d.branch_of.as_ref().is_some_and(|(main, _)| *main == ds.uid)) {
        return Some("a branch of it is open");
    }
    None
}

/// Whether the tab is in the middle of an edit: it is looked at again on the next call.
fn is_busy(ds: &DocState) -> bool {
    ds.interaction.is_some() || ds.text_edit.is_some() || ds.text_preview.is_some()
}

pub(super) fn refresh(s: &mut Session, p: &Value) -> Result<Value> {
    // `auto`: the app's own polling. It skips what it already reported for the file's present state
    // (a failed read, a conflict) until the file changes again; an explicit call tries again.
    let auto = boolean(p, "auto").unwrap_or(false);
    let mut tabs = Vec::new();
    let mut refreshed = 0;
    for i in targets_of(s, p)? {
        let ds = &s.docs[i];
        if ds.branch_of.is_some() {
            continue;
        }
        let uid = ds.uid;
        let Some((path, was)) = ds.path.clone().zip(ds.on_disk.clone()) else {
            // Said only when asked: a file that has no file on this computer has nothing to compare.
            if !auto {
                tabs.push(unwatched(s, i, uid));
            }
            continue;
        };
        let entry = |status: &str, new: bool| json!({"index": i, "path": path, "status": status, "new": new});
        let now = match crate::library::stat(&path) {
            Ok(now) => now,
            Err(_) => {
                let new = s.docs[i].refresh_noted != Some(None);
                s.docs[i].refresh_noted = Some(None);
                s.docs[i].disk_change = Some(DiskChange::Missing);
                if !auto || new {
                    let mut e = entry("missing", new);
                    e["error"] = json!(format!(
                        "{} is gone from {path}: it was moved, renamed or deleted. Saving is refused until it is asked to write it there again (`overwrite`).",
                        file_stem(&path)
                    ));
                    tabs.push(e);
                }
                continue;
            }
        };
        if now == was {
            s.docs[i].refresh_noted = None;
            s.docs[i].disk_change = None;
            if !auto {
                tabs.push(entry("unchanged", false));
            }
            continue;
        }
        if is_busy(&s.docs[i]) {
            tabs.push(entry("busy", false));
            continue;
        }
        let noted = s.docs[i].refresh_noted == Some(Some(now.clone()));
        if auto && noted {
            continue;
        }
        if let Some(why) = keeps_local_work(s, i) {
            s.docs[i].refresh_noted = Some(Some(now));
            s.docs[i].disk_change = Some(DiskChange::Changed);
            let mut e = entry("conflict", !noted);
            e["error"] = json!(format!(
                "{} changed on disk, but it stays as it is here because {why}. Nothing was lost. Reload (`file.revert`) takes the file's version and drops what is open here, Save anyway (`file.save` with `overwrite`) replaces the file, Save as copy (`file.saveCopy`) keeps both.",
                file_stem(&path)
            ));
            tabs.push(e);
            continue;
        }
        match load_stable(&path) {
            Ok((loaded, read)) => {
                let old = &s.docs[i];
                let mut fresh = DocState::new(loaded.doc, Some(path.clone()))
                    .with_versions(loaded.versions)
                    .with_branches(loaded.branches)
                    .with_images_left_in_file(&path, loaded.images_past_budget);
                fresh.on_disk = read.or(Some(now));
                fresh.adopt_view_of(old);
                s.docs[i] = fresh;
                refreshed += 1;
                tabs.push(entry("refreshed", true));
            }
            Err(e) => {
                s.docs[i].refresh_noted = Some(Some(now));
                s.docs[i].disk_change = Some(DiskChange::Changed);
                let mut t = entry("failed", !noted);
                t["error"] = json!(format!("{} changed on disk but couldn't be read again: {e}. It is tried again.", file_stem(&path)));
                tabs.push(t);
            }
        }
    }
    Ok(json!({"refreshed": refreshed, "tabs": tabs}))
}

/// What `file.refresh` says about a tab it can't compare with a file: a file of an account or a
/// draft waiting for one (the server merges every window's edits, so no window replaces another's,
/// and no stamp or revision of a server file is compared here), or one with no file yet.
fn unwatched(s: &Session, i: usize, uid: u64) -> Value {
    let (status, why) = if s.account_doc(uid) || s.draft_doc(uid) {
        (
            "server",
            "This file is kept on the server, which merges every window's edits as they are made, so a stale save can't happen. It is not compared with a file on this computer: there is no revision check for server files.",
        )
    } else if s.docs[i].path.is_none() {
        ("unsaved", "This file has not been saved yet, so there is no file to compare it with.")
    } else {
        ("untracked", "This file was not read from or saved to a file here by this session (an import, say), so it is not compared with one.")
    };
    json!({"index": i, "path": s.docs[i].path, "status": status, "new": false, "note": why})
}
