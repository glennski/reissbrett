//! A file changed under its tab (RSB-118), driven headless: the banner says so, the window offers
//! reload, save anyway and save a copy, and each does what it says without losing the others.

use egui::pos2;
use reissbrett_engine::{DiskChange, Session};
use serde_json::json;

use crate::present_tests::Ui;

/// A folder for the files of one test, removed when it ends.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reissbrett-ui-conflict-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn page_name(s: &Session) -> String {
    let ds = s.ds().unwrap();
    ds.doc.node(ds.page).unwrap().name.clone()
}

fn find_text(out: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
            egui::Shape::Text(t) if t.galley.text().contains(needle) => Some(t.pos + t.galley.size() / 2.0),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|c| walk(&c.shape, needle))
}

fn click(u: &mut Ui, p: egui::Pos2) -> egui::FullOutput {
    u.button(p, true);
    u.button(p, false);
    u.frame_output(vec![])
}

/// The app has `path` open with a changed page name, after another window saved a new one: the tab
/// has noticed (`file.refresh`, as the app's polling does).
fn app_with_a_changed_file(dir: &Folder) -> (Ui, String) {
    let path = dir.0.join("a.figcraft").to_string_lossy().into_owned();
    let mut setup = Session::new();
    setup.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap();
    setup.execute("file.save", &json!({"path": path})).unwrap();
    let mut mine = Session::new();
    mine.execute("file.open", &json!({"path": path})).unwrap();
    mine.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    let mut other = Session::new();
    other.execute("file.open", &json!({"path": path})).unwrap();
    other.execute("page.rename", &json!({"name": "Theirs"})).unwrap();
    other.execute("file.save", &json!({})).unwrap();
    let mut u = Ui::new(mine);
    u.run("file.refresh", json!({"auto": true}));
    assert_eq!(u.app.session.ds().unwrap().disk_change(), Some(DiskChange::Changed));
    (u, path)
}

#[test]
fn a_changed_file_shows_a_banner_whose_window_offers_three_ways_out() {
    let dir = Folder::new("offers");
    let (mut u, _) = app_with_a_changed_file(&dir);
    let out = u.frame_output(vec![]);
    assert!(find_text(&out, "was changed by another window or app").is_some(), "the banner says what happened");
    let resolve = find_text(&out, "Resolve…").expect("a Resolve button");
    let out = click(&mut u, resolve);
    assert!(u.app.ui.file_conflict.is_some());
    for label in ["Reload (discard my changes)", "Save anyway (overwrite)", "Save as copy…"] {
        assert!(find_text(&out, label).is_some(), "{label}");
    }
    // Nothing happened to the tab or the file by looking.
    assert_eq!(page_name(&u.app.session), "Mine");
    assert!(u.app.session.ds().unwrap().is_dirty());
    // The keyboard is in the window, on the choice that changes nothing.
    u.frames(2, Vec::new);
    assert_eq!(crate::a11y::focused_name(&u.ctx), "Save as copy…");
}

#[test]
fn save_anyway_replaces_the_file_and_settles_the_tab() {
    let dir = Folder::new("overwrite");
    let (mut u, path) = app_with_a_changed_file(&dir);
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    // A window is drawn from its second frame on: the first one only measures it.
    u.frames(2, Vec::new);
    let out = u.frame_output(vec![]);
    click(&mut u, find_text(&out, "Save anyway (overwrite)").unwrap());
    assert!(u.app.ui.file_conflict.is_none());
    let ds = u.app.session.ds().unwrap();
    assert!(!ds.is_dirty() && ds.disk_change().is_none());
    let mut check = Session::new();
    check.execute("file.open", &json!({"path": path})).unwrap();
    assert_eq!(page_name(&check), "Mine");
}

#[test]
fn reload_takes_the_files_version_and_drops_the_local_changes() {
    let dir = Folder::new("reload");
    let (mut u, _) = app_with_a_changed_file(&dir);
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    // A window is drawn from its second frame on: the first one only measures it.
    u.frames(2, Vec::new);
    let out = u.frame_output(vec![]);
    click(&mut u, find_text(&out, "Reload (discard my changes)").unwrap());
    assert!(u.app.ui.file_conflict.is_none());
    assert_eq!(page_name(&u.app.session), "Theirs");
    let ds = u.app.session.ds().unwrap();
    assert!(!ds.is_dirty() && ds.disk_change().is_none());
}

#[test]
fn a_refused_save_opens_the_window_and_leaves_everything_as_it_was() {
    let dir = Folder::new("refused");
    let (mut u, path) = app_with_a_changed_file(&dir);
    u.app.save();
    assert!(u.app.ui.file_conflict.is_some(), "the refused save leads to the choices");
    assert_eq!(page_name(&u.app.session), "Mine");
    assert!(u.app.session.ds().unwrap().is_dirty());
    let mut check = Session::new();
    check.execute("file.open", &json!({"path": path})).unwrap();
    assert_eq!(page_name(&check), "Theirs", "the other window's file is untouched");
    // Cancelling keeps the banner, and Escape closes the window the same way.
    u.key(pos2(700.0, 450.0), egui::Key::Escape);
    u.frame(vec![]);
    assert!(u.app.ui.file_conflict.is_none());
    assert_eq!(u.app.session.ds().unwrap().disk_change(), Some(DiskChange::Changed));
}
