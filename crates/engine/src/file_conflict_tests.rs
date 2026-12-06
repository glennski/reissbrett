//! Windows and apps saving one file at the same time, and a file that is gone or can't be written
//! (RSB-118): a stale save never wins, a failed one loses nothing and can be tried again, and the
//! tab says what it has to settle.

use std::path::PathBuf;
use std::sync::{Arc, Barrier};

use serde_json::{Value, json};

use crate::{DiskChange, Session};

/// A fresh folder for a test's files, removed when the test ends, a failing one too.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reissbrett-conflict-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_file(path: &str) {
    let mut s = Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap();
    s.execute("file.save", &json!({"path": path})).unwrap();
}

fn open(path: &str) -> Session {
    let mut s = Session::new();
    s.execute("file.open", &json!({"path": path})).unwrap();
    s
}

fn page_name(s: &Session) -> String {
    let ds = s.ds().unwrap();
    ds.doc.node(ds.page).unwrap().name.clone()
}

fn rename_page_and_save(s: &mut Session, name: &str) -> Result<Value, String> {
    s.execute("page.rename", &json!({"name": name})).unwrap();
    s.execute("file.save", &json!({})).map_err(|e| e.to_string())
}

#[test]
fn windows_saving_at_the_same_moment_leave_one_whole_file_and_refuse_the_rest() {
    const WINDOWS: usize = 6;
    let dir = Folder::new("threads");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let barrier = Arc::new(Barrier::new(WINDOWS));
    let threads: Vec<_> = (0..WINDOWS)
        .map(|n| {
            let (path, barrier) = (path.clone(), barrier.clone());
            // Saving renders a thumbnail: the stack of a render thread.
            std::thread::Builder::new()
                .stack_size(8 << 20)
                .spawn(move || {
                    let mut window = open(&path);
                    window.execute("page.rename", &json!({"name": format!("Window {n}")})).unwrap();
                    barrier.wait();
                    let saved = window.execute("file.save", &json!({}));
                    (n, saved.map_err(|e| e.to_string()), window.ds().unwrap().is_dirty())
                })
                .unwrap()
        })
        .collect();
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let winners: Vec<usize> = results.iter().filter(|(_, saved, _)| saved.is_ok()).map(|(n, ..)| *n).collect();
    // Whatever the file system does with locks, the file is whole and one window's.
    let on_disk = page_name(&open(&path));
    assert!(winners.iter().any(|n| on_disk == format!("Window {n}")), "{on_disk} was written by {winners:?}");
    // With the lock, one window wins and every other is told, with its changes kept.
    #[cfg(unix)]
    {
        assert_eq!(winners.len(), 1, "{results:?}");
        for (n, saved, dirty) in &results {
            if !winners.contains(n) {
                assert!(saved.as_ref().unwrap_err().contains("changed on disk"), "{saved:?}");
                assert!(dirty, "a refused save keeps the window's changes unsaved");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_save_holds_a_lock_that_other_handles_of_the_file_cannot_take() {
    let dir = Folder::new("lock");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let lock = crate::file_access::lock_for_save(&path).unwrap();
    assert!(lock.held());
    let other = std::fs::File::open(&path).unwrap();
    assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
    drop(lock);
    assert!(other.try_lock().is_ok(), "released when the save is done");
    // A file that isn't there has nothing to protect.
    assert!(!crate::file_access::lock_for_save(dir.file("none.figcraft")).unwrap().held());
}

#[test]
fn a_refused_stale_save_keeps_the_changes_and_the_tab_says_why_until_it_is_settled() {
    let dir = Folder::new("stale");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let mut mine = open(&path);
    let mut other = open(&path);
    rename_page_and_save(&mut other, "Theirs").unwrap();
    let e = rename_page_and_save(&mut mine, "Mine").unwrap_err();
    assert!(e.contains("changed on disk") && e.contains("Nothing was lost"), "{e}");
    // The way out names the window's own buttons and the commands behind them, and those exist.
    for command in ["file.revert", "file.save", "file.saveCopy"] {
        assert!(e.contains(command) && crate::cmd::find_command(command).is_some(), "{command}: {e}");
    }
    assert_eq!(mine.ds().unwrap().disk_change(), Some(DiskChange::Changed));
    assert!(mine.ds().unwrap().is_dirty());
    assert_eq!(page_name(&open(&path)), "Theirs");
    // Tried again, it is refused again; the explicit choice settles it.
    assert!(mine.execute("file.save", &json!({})).is_err());
    mine.execute("file.save", &json!({"overwrite": true})).unwrap();
    assert_eq!(mine.ds().unwrap().disk_change(), None);
    assert_eq!(page_name(&open(&path)), "Mine");
}

#[test]
fn a_save_that_cannot_write_loses_nothing_and_works_when_tried_again() {
    let dir = Folder::new("unwritable");
    let sub = dir.file("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let path = format!("{sub}/a.figcraft");
    make_file(&path);
    let mut app = open(&path);
    app.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    let revision = app.ds().unwrap().revision;
    // The whole folder is gone (an unplugged drive, a sync tool): nothing can be written.
    std::fs::remove_dir_all(&sub).unwrap();
    assert!(app.execute("file.save", &json!({})).is_err());
    assert!(app.ds().unwrap().is_dirty(), "the changes are still unsaved");
    assert_eq!(app.ds().unwrap().revision, revision);
    // The folder comes back without the file: that is a file gone, so the save asks first; then it
    // goes through, and no staging file is left behind.
    std::fs::create_dir_all(&sub).unwrap();
    assert!(app.execute("file.save", &json!({})).is_err());
    app.execute("file.save", &json!({"overwrite": true})).unwrap();
    assert_eq!(page_name(&open(&path)), "Mine");
    let left: Vec<_> = std::fs::read_dir(&sub).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[test]
fn reverting_takes_the_files_version_and_clears_the_conflict() {
    let dir = Folder::new("revert");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let mut mine = open(&path);
    let mut other = open(&path);
    rename_page_and_save(&mut other, "Theirs").unwrap();
    mine.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    let r = mine.execute("file.refresh", &json!({})).unwrap();
    assert_eq!(r["tabs"][0]["status"], json!("conflict"));
    assert_eq!(mine.ds().unwrap().disk_change(), Some(DiskChange::Changed));
    mine.execute("file.revert", &json!({})).unwrap();
    assert_eq!(page_name(&mine), "Theirs");
    assert_eq!(mine.ds().unwrap().disk_change(), None);
    assert!(!mine.ds().unwrap().is_dirty());
}

#[test]
fn a_file_removed_from_its_path_is_marked_missing_and_a_save_is_refused_until_asked() {
    let dir = Folder::new("missing");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let mut app = open(&path);
    std::fs::remove_file(&path).unwrap();
    app.execute("file.refresh", &json!({})).unwrap();
    assert_eq!(app.ds().unwrap().disk_change(), Some(DiskChange::Missing));
    app.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    let err = app.execute("file.save", &json!({})).unwrap_err().to_string();
    assert!(err.contains("gone from"), "{err}");
    assert!(!std::path::Path::new(&path).exists(), "a refused save writes nothing");
    assert_eq!(app.ds().unwrap().disk_change(), Some(DiskChange::Missing));
    assert!(app.ds().unwrap().is_dirty());
    // "Save here again" asks for it: the file is written, said so, and the tab has nothing to settle.
    let saved = app.execute("file.save", &json!({"overwrite": true})).unwrap();
    assert_eq!(saved["recreated"], json!(true));
    assert!(saved["warnings"][0].as_str().unwrap().contains("written there again"));
    assert_eq!(app.ds().unwrap().disk_change(), None);
    assert_eq!(page_name(&open(&path)), "Mine");
    // A save of a file that is there says nothing of the kind.
    app.execute("page.rename", &json!({"name": "Mine again"})).unwrap();
    assert!(app.execute("file.save", &json!({})).unwrap().get("recreated").is_none());
}

#[test]
fn a_save_the_window_did_not_see_the_file_go_for_is_refused_too_auto_save_included() {
    let dir = Folder::new("missing-unseen");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let mut app = open(&path);
    app.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    // No `file.refresh` ran: the save itself finds the file gone.
    let snapshot = crate::cmd::file::FileSnapshot::of(app.ds().unwrap());
    let bytes = snapshot.encode().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(snapshot.save(&mut app, &bytes).is_err());
    assert!(!std::path::Path::new(&path).exists(), "auto-save does not recreate a file that was moved away");
    assert_eq!(app.ds().unwrap().disk_change(), Some(DiskChange::Missing));
    assert!(app.ds().unwrap().is_dirty());
}

#[test]
fn a_file_that_cannot_be_read_when_reverting_leaves_the_tab_as_it_is() {
    let dir = Folder::new("revert-broken");
    let path = dir.file("a.figcraft");
    make_file(&path);
    let mut app = open(&path);
    app.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    std::fs::write(&path, b"not a design file").unwrap();
    assert!(app.execute("file.revert", &json!({})).is_err());
    assert_eq!(page_name(&app), "Mine");
    assert!(app.ds().unwrap().is_dirty());
}

#[test]
fn files_the_server_keeps_or_that_have_no_file_yet_are_reported_as_not_compared() {
    let mut app = Session::new();
    let r = app.execute("file.refresh", &json!({"all": true})).unwrap();
    let tab = &r["tabs"][0];
    assert_eq!(tab["status"], json!("unsaved"));
    assert!(tab["note"].as_str().unwrap().contains("no file to compare"));
    // The app's own polling stays quiet about them.
    assert!(app.execute("file.refresh", &json!({"all": true, "auto": true})).unwrap()["tabs"].as_array().unwrap().is_empty());
}
