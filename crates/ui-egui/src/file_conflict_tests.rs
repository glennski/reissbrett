//! A file changed under its tab (RSB-118), driven headless: the banner says so, the window offers
//! reload, save anyway and save a copy, and each does what it says without losing the others.

use egui::{Event, Key, Modifiers, pos2};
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
    // The notice slides in over a quarter of a second; these tests click it at once.
    u.app.session.prefs.reduce_motion = true;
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

fn tab(u: &mut Ui) -> egui::FullOutput {
    let key = |pressed| Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    u.frame_output(vec![key(true), key(false)])
}

/// Whether the focus ring (the focus colour's 1.5 pt outline) was painted.
fn ring_painted(u: &Ui, out: &egui::FullOutput) -> bool {
    fn walk(shape: &egui::Shape, colour: egui::Color32) -> bool {
        match shape {
            egui::Shape::Vec(v) => v.iter().any(|s| walk(s, colour)),
            egui::Shape::Rect(r) => r.stroke.color == colour && r.stroke.width >= 1.5,
            _ => false,
        }
    }
    let colour = crate::theme::Tokens::get(&u.ctx).focus;
    out.shapes.iter().any(|c| walk(&c.shape, colour))
}

#[test]
fn tab_inside_the_window_moves_the_keyboard_and_shows_the_focus_ring() {
    let dir = Folder::new("ring");
    let (mut u, _) = app_with_a_changed_file(&dir);
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    u.frames(3, Vec::new);
    let first = crate::a11y::focused_name(&u.ctx);
    assert!(!u.app.ui.nav.keyboard, "opening the window by a click is not keyboard use");
    let out = tab(&mut u);
    assert_ne!(crate::a11y::focused_name(&u.ctx), first, "Tab moved the focus");
    assert!(u.app.ui.nav.keyboard, "keyboard mode is on");
    assert!(ring_painted(&u, &out), "the control with the keyboard shows a ring");
    // Shift+Tab goes back and keeps the ring.
    let key = |pressed| Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers::SHIFT };
    let out = u.frame_output(vec![key(true), key(false)]);
    assert_eq!(crate::a11y::focused_name(&u.ctx), first);
    assert!(ring_painted(&u, &out));
}

#[test]
fn a_tab_that_another_window_saved_is_taken_in_and_says_so() {
    let dir = Folder::new("autoreload");
    let path = dir.0.join("a.figcraft").to_string_lossy().into_owned();
    let mut setup = Session::new();
    setup.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap();
    setup.execute("file.save", &json!({"path": path})).unwrap();
    let mut mine = Session::new();
    mine.execute("file.open", &json!({"path": path})).unwrap();
    let mut other = Session::new();
    other.execute("file.open", &json!({"path": path})).unwrap();
    other.execute("page.rename", &json!({"name": "Theirs"})).unwrap();
    other.execute("file.save", &json!({})).unwrap();
    let mut u = Ui::new(mine);
    u.app.ui.next_refresh = 0.0;
    u.frame(vec![]);
    assert_eq!(page_name(&u.app.session), "Theirs", "no unsaved changes: the file is taken in");
    let said = u.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(said.contains("was updated from disk"), "the change is announced, not silent: {said:?}");
}

#[test]
fn save_here_again_says_the_file_was_written_to_its_old_place() {
    let dir = Folder::new("recreated");
    let (mut u, path) = app_with_a_changed_file(&dir);
    std::fs::remove_file(&path).unwrap();
    u.run("file.refresh", json!({"auto": true}));
    assert_eq!(u.app.session.ds().unwrap().disk_change(), Some(DiskChange::Missing));
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    u.frames(2, Vec::new);
    let out = u.frame_output(vec![]);
    click(&mut u, find_text(&out, "Save here again").unwrap());
    assert!(std::path::Path::new(&path).exists());
    let said = u.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(said.contains("old place") && said.contains("two files"), "{said:?}");
}

#[test]
fn the_banner_and_the_window_are_in_the_inspected_state_with_their_role_and_names() {
    let dir = Folder::new("inspect");
    let (mut u, _) = app_with_a_changed_file(&dir);
    u.frame(vec![]);
    let state = u.app.inspect()["fileConflict"].clone();
    assert_eq!(state["banner"]["role"], "status");
    assert!(state["banner"]["name"].as_str().unwrap().contains("was changed by another window or app"));
    assert!(state["dialog"].is_null());
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    u.frames(2, Vec::new);
    let state = u.app.inspect()["fileConflict"].clone();
    assert!(state["banner"].is_null(), "the window replaces the banner");
    let buttons: Vec<_> = state["dialog"]["buttons"].as_array().unwrap().iter().filter_map(|b| b.as_str()).collect();
    assert_eq!(buttons, ["Reload (discard my changes)", "Save anyway (overwrite)", "Save as copy…", "Cancel"]);
    assert_eq!(state["dialog"]["keyboardInside"], true);
    // Settled: nothing to report.
    u.run("file.save", json!({"overwrite": true}));
    u.frame(vec![]);
    assert!(u.app.inspect()["fileConflict"].is_null());
}

#[test]
fn the_window_opened_by_the_banners_button_takes_the_keyboard_too() {
    let dir = Folder::new("clickfocus");
    let (mut u, _) = app_with_a_changed_file(&dir);
    let out = u.frame_output(vec![]);
    let resolve = find_text(&out, "Resolve…").expect("a Resolve button");
    click(&mut u, resolve);
    assert!(u.app.ui.file_conflict.is_some());
    u.frames(3, Vec::new);
    assert_eq!(crate::a11y::focused_name(&u.ctx), "Save as copy…", "the mouse opened the window, the keyboard is in it");
    // Tab goes on to a control of the window, not to the main window behind it.
    tab(&mut u);
    let now = crate::a11y::focused_name(&u.ctx);
    assert!(["Cancel", "Reload (discard my changes)", "Save anyway (overwrite)"].contains(&now.as_str()), "{now:?}");
}

#[test]
fn the_banner_the_window_and_the_refresh_report_call_the_tab_by_its_file_name() {
    let dir = Folder::new("names");
    let (mut u, _) = app_with_a_changed_file(&dir);
    // The document has a name of its own, which is what the tab shows.
    u.run("file.rename", json!({"name": "Own name"}));
    let out = u.frame_output(vec![]);
    assert!(find_text(&out, "a was changed by another window or app").is_some(), "the banner names the file");
    assert!(find_text(&out, "Own name was changed").is_none());
    let state = u.app.inspect()["fileConflict"].clone();
    assert_eq!(state["banner"]["tab"], "a");
    let said = u.run("file.refresh", json!({}))["tabs"][0]["error"].as_str().unwrap_or_default().to_string();
    assert!(said.starts_with("a changed on disk") || said.starts_with("a "), "{said:?}");
    assert!(!said.contains("Own name"), "{said:?}");
}

#[test]
fn the_window_for_a_file_that_is_gone_says_so_in_its_title() {
    let dir = Folder::new("missing-title");
    let (mut u, path) = app_with_a_changed_file(&dir);
    let uid = u.app.session.ds().unwrap().uid;
    crate::file_conflict::open(&mut u.app, uid);
    u.frames(2, Vec::new);
    assert_eq!(u.app.inspect()["fileConflict"]["dialog"]["title"], "File changed on disk");
    std::fs::remove_file(&path).unwrap();
    u.run("file.refresh", json!({"auto": true}));
    u.frames(2, Vec::new);
    let state = u.app.inspect()["fileConflict"].clone();
    assert_eq!(state["dialog"]["change"], "missing");
    assert_ne!(state["dialog"]["title"], "File changed on disk", "the title does not claim the file changed");
}
