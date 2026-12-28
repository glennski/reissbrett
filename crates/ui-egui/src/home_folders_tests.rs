//! The home screen's four places and its folders (RSB-57, RSB-36), and who is in a file (RSB-55),
//! drawn headless: this computer's files in the app's folders (open, up, drag and drop, the New,
//! Move and Delete dialogs, the search) and an account's, with a scripted server.

use std::sync::{Arc, Mutex};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Shape};
use reissbrett_engine::Session;
use reissbrett_engine::live::{
    AccountFile, Event as LiveEvent, FilePresence, FilesReply, FilesReq, HostOptions, LiveLink, NetReply, NetRequest, Presence, SessionInfo,
};
use reissbrett_engine::reissbrett_collab::folders::Folders;
use reissbrett_engine::reissbrett_collab::message::ClientMsg;
use serde_json::{Value, json};

use crate::home::Section;
use crate::layers_drag_tests::Ui;
use crate::live_tests::{Harness, flat, has_text, text_center, texts};

fn shapes(u: &mut Ui) -> Vec<Shape> {
    flat(&u.frame_output(vec![]).shapes)
}

/// What shows once a menu or dialog that just opened has come in.
fn later(u: &mut Ui) -> Vec<Shape> {
    for _ in 0..30 {
        u.frame(vec![]);
    }
    shapes(u)
}

/// Frames until the recent files in view have been looked at (their reader is a thread of its own).
fn settle(u: &mut Ui) -> Vec<Shape> {
    for _ in 0..400 {
        u.frame(vec![]);
        u.frame(vec![]);
        let files = u.app.inspect()["homeRecents"]["files"].as_array().cloned().unwrap_or_default();
        if files.iter().all(|f| !f["exists"].is_null()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..20 {
        u.frame(vec![]);
    }
    shapes(u)
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn click(u: &mut Ui, p: Pos2) {
    for pressed in [true, false] {
        u.frame(vec![Event::PointerMoved(p), button(p, pressed)]);
    }
    u.frame(vec![]);
}

fn press(u: &mut Ui, key: Key) {
    for pressed in [true, false] {
        u.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
    }
    u.frame(vec![]);
}

fn drag(u: &mut Ui, from: Pos2, to: Pos2) {
    u.frame(vec![Event::PointerMoved(from)]);
    u.frame(vec![button(from, true)]);
    for step in [0.3, 0.6, 1.0] {
        u.frame(vec![Event::PointerMoved(from + (to - from) * step)]);
    }
    u.frame(vec![button(to, false)]);
    u.frame(vec![]);
}

/// The named nodes of the screen-reader tree: (role, name, centre).
fn nodes(u: &mut Ui) -> Vec<(Role, String, Pos2)> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let out = u.frame_output(vec![]);
    out.platform_output
        .accesskit_update
        .unwrap()
        .nodes
        .into_iter()
        .filter_map(|(_, n)| {
            let name = n.label().or_else(|| n.value())?.to_string();
            let b = n.bounds()?;
            Some((n.role(), name, Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)))
        })
        .collect()
}

fn named(u: &mut Ui, name: &str) -> Pos2 {
    let all = nodes(u);
    all.iter().find(|n| n.1 == name).unwrap_or_else(|| panic!("nothing named {name:?}: {all:?}")).2
}

/// The window on the home screen with these recent files (names; the files exist) in `section`.
fn home(test: &str, names: &[&str], section: Section) -> (Ui, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("reissbrett-home-folders-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<String> = names
        .iter()
        .map(|n| {
            let path = dir.join(format!("{n}.svg"));
            std::fs::write(&path, b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
            path.to_string_lossy().into_owned()
        })
        .collect();
    let mut s = Session::empty();
    s.prefs.recent_files = paths.clone();
    s.prefs.getting_started_dismissed = true;
    let mut u = Ui::new(s);
    // Tall enough that nothing this looks at is below the fold.
    u.screen = egui::vec2(1440.0, 1400.0);
    u.app.ui.home = true;
    u.app.ui.home_view.section = section;
    settle(&mut u);
    (u, paths)
}

fn folder(u: &mut Ui, name: &str, parent: Option<&str>) -> String {
    u.app.session.execute("folders.create", &json!({"name": name, "parent": parent})).unwrap()["id"].as_str().unwrap().to_string()
}

fn folder_of(u: &Ui, path: &str) -> Option<String> {
    u.app.session.prefs.local_folders.folder_of(path).map(str::to_string)
}

#[test]
fn without_an_account_the_sidebar_has_four_places_and_your_files_starts_empty() {
    let mut u = Ui::new(Session::empty());
    u.app.ui.home = true;
    let s = shapes(&mut u);
    for place in ["Your files", "Recents", "Online", "Templates"] {
        assert!(has_text(&s, place), "{place}");
    }
    assert_eq!(u.app.ui.home_view.section, Section::Recents, "it still starts on Recents");
    click(&mut u, text_center(&s, "Your files"));
    let s = shapes(&mut u);
    assert_eq!(u.app.ui.home_view.section, Section::Account, "not sent elsewhere");
    for text in ["No files yet", "New file", "Open file…", "Folders", "New folder"] {
        assert!(has_text(&s, text), "{text}: {:?}", texts(&s));
    }
}

#[test]
fn a_new_folder_is_named_in_a_dialog_and_escape_leaves_none() {
    let (mut u, _) = home("new", &["sketch"], Section::Account);
    let s = settle(&mut u);
    click(&mut u, text_center(&s, "New folder"));
    u.frame(vec![Event::Text("Apps".into())]);
    press(&mut u, Key::Escape);
    assert!(u.app.session.prefs.local_folders.folders.is_empty());
    assert_eq!(u.app.inspect()["homeFolders"]["dialog"], Value::Null);
    let s = settle(&mut u);
    click(&mut u, text_center(&s, "New folder"));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u.frame(vec![Event::Text("Apps".into())]);
    press(&mut u, Key::Enter);
    let names: Vec<&str> = u.app.session.prefs.local_folders.folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Apps"]);
}

#[test]
fn folder_dialogs_open_on_the_home_shown_for_want_of_a_file() {
    let mut u = Ui::new(Session::empty());
    u.app.ui.home = false;
    u.app.ui.home_view.section = Section::Account;
    let s = settle(&mut u);
    click(&mut u, text_center(&s, "New folder"));
    assert_eq!(u.app.inspect()["homeFolders"]["dialog"], "new");
}

#[test]
fn a_folder_holds_its_files_opens_and_leads_back_up() {
    let (mut u, paths) = home("open", &["sketch", "notes"], Section::Recents);
    let apps = folder(&mut u, "Apps", None);
    folder(&mut u, "Mobile", Some(&apps));
    u.app.session.execute("folders.assign", &json!({"path": paths[0], "folder": apps})).unwrap();
    let s = settle(&mut u);
    assert!(has_text(&s, "notes") && !has_text(&s, "sketch"), "a filed file is not at the top level: {:?}", texts(&s));
    assert!(has_text(&s, "1 file · 1 folder"), "{:?}", texts(&s));
    let card = named(&mut u, "Folder Apps, 1 file · 1 folder");
    click(&mut u, card);
    let s = settle(&mut u);
    assert_eq!(u.app.inspect()["homeFolders"]["local"], json!(apps));
    assert!(has_text(&s, "sketch") && has_text(&s, "Mobile") && !has_text(&s, "notes"), "{:?}", texts(&s));
    let up = named(&mut u, "Up one folder");
    click(&mut u, up);
    assert_eq!(u.app.inspect()["homeFolders"]["local"], Value::Null);
    // Choosing a place in the sidebar shows its top level.
    click(&mut u, card);
    let s = settle(&mut u);
    click(&mut u, text_center(&s, "Your files"));
    assert_eq!(u.app.inspect()["homeFolders"]["local"], Value::Null);
}

#[test]
fn a_file_and_a_folder_are_dragged_into_a_folder() {
    let (mut u, paths) = home("drag", &["sketch"], Section::Recents);
    let apps = folder(&mut u, "Apps", None);
    let web = folder(&mut u, "Web", None);
    settle(&mut u);
    let target = named(&mut u, "Folder Apps, 0 files");
    let file = named(&mut u, "sketch, Edited just now");
    drag(&mut u, file, target);
    assert_eq!(folder_of(&u, &paths[0]), Some(apps.clone()));
    settle(&mut u);
    let target = named(&mut u, "Folder Apps, 1 file");
    let source = named(&mut u, "Folder Web, 0 files");
    drag(&mut u, source, target);
    assert_eq!(u.app.session.prefs.local_folders.get(&web).unwrap().parent.as_deref(), Some(apps.as_str()));
    assert!(u.app.ui.home, "dragging opens nothing");
}

#[test]
fn a_file_moves_from_its_menu_and_a_folder_with_contents_is_deleted_only_after_saying_what_it_holds() {
    let (mut u, paths) = home("menu", &["sketch"], Section::Recents);
    let apps = folder(&mut u, "Apps", None);
    settle(&mut u);
    let more = named(&mut u, "Actions for sketch");
    click(&mut u, more);
    let s = later(&mut u);
    click(&mut u, text_center(&s, "Move to folder…"));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(u.app.inspect()["homeFolders"]["dialog"], "move");
    // The first destination that fits has the keyboard.
    press(&mut u, Key::Enter);
    assert_eq!(folder_of(&u, &paths[0]), Some(apps.clone()));

    settle(&mut u);
    let more = named(&mut u, "Actions for Apps");
    click(&mut u, more);
    let s = later(&mut u);
    click(&mut u, text_center(&s, "Delete…"));
    let s = later(&mut u);
    assert!(has_text(&s, "sketch") && has_text(&s, "Move contents and delete"), "{:?}", texts(&s));
    click(&mut u, text_center(&s, "Move contents and delete"));
    assert!(u.app.session.prefs.local_folders.folders.is_empty());
    assert_eq!(folder_of(&u, &paths[0]), None);
    assert!(std::path::Path::new(&paths[0]).exists(), "no file is deleted");
}

#[test]
fn the_search_finds_folders_and_filed_files() {
    let (mut u, paths) = home("search", &["sketch"], Section::Recents);
    let apps = folder(&mut u, "Sketchbook", None);
    u.app.session.execute("folders.assign", &json!({"path": paths[0], "folder": apps})).unwrap();
    u.app.ui.home_view.file_query = "sketch".into();
    let s = settle(&mut u);
    assert!(has_text(&s, "Sketchbook") && has_text(&s, "sketch"), "{:?}", texts(&s));
    let card = named(&mut u, "Folder Sketchbook, 1 file");
    click(&mut u, card);
    assert_eq!(u.app.ui.home_view.file_query, "");
    assert_eq!(u.app.inspect()["homeFolders"]["local"], json!(apps));
}

#[test]
fn on_templates_the_sidebar_field_searches_templates() {
    let mut u = Ui::new(Session::empty());
    u.app.ui.home = true;
    u.app.ui.home_view.section = Section::Templates;
    let field = nodes(&mut u).into_iter().filter(|n| n.2.x < 240.0).find(|n| n.0 == Role::TextInput).unwrap().2;
    click(&mut u, field);
    u.frame(vec![Event::Text("board".into())]);
    u.frame(vec![]);
    assert_eq!((u.app.ui.home_view.query.as_str(), u.app.ui.home_view.file_query.as_str()), ("board", ""));
}

// The account's folders and who is in its files.

const SERVER: &str = "wss://reissbrett.test/";

struct Script {
    tree: Folders,
    present: FilePresence,
    fail_presence: bool,
    asked: Vec<FilesReq>,
    answers: Vec<LiveEvent>,
}

type Shared = Arc<Mutex<Script>>;

struct Link(Shared);

fn file(id: &str, name: &str) -> AccountFile {
    AccountFile { id: id.into(), name: name.into(), bytes: 2048, updated: 1_791_800_000 }
}

impl LiveLink for Link {
    fn host(&mut self, _: u64, _: HostOptions) -> Result<SessionInfo, String> {
        Err("not in this test".into())
    }
    fn join(&mut self, _: u64, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn account_files(&mut self, req: FilesReq) -> Result<FilesReply, String> {
        let mut s = self.0.lock().unwrap();
        s.asked.push(req.clone());
        Ok(match req {
            FilesReq::List => FilesReply::Listing(vec![file("f1", "Mood board"), file("f2", "Icons")], s.tree.clone()),
            FilesReq::Presence if s.fail_presence => return Err("no answer from the server".into()),
            FilesReq::Presence => FilesReply::Presence(Some(s.present.clone())),
            FilesReq::Move { file: id, folder } => {
                match &folder {
                    Some(f) => s.tree.placed.insert(id, f.clone()),
                    None => s.tree.placed.remove(&id),
                };
                FilesReply::Done
            }
            FilesReq::Cover { .. } => FilesReply::Cover(reissbrett_engine::live::CoverAnswer::None),
            _ => return Err("not in this test".into()),
        })
    }
    fn background(&mut self, job: u64, req: NetRequest) -> bool {
        let reply: NetReply = self.request(req);
        self.0.lock().unwrap().answers.push(LiveEvent::Net { job, reply: Box::new(reply) });
        true
    }
    fn leave(&mut self, _: u64) {}
    fn presence(&mut self, _: u64, _: &Presence) {}
    fn send(&mut self, _: u64, _: ClientMsg) {}
    fn poll(&mut self) -> Vec<(u64, LiveEvent)> {
        std::mem::take(&mut self.0.lock().unwrap().answers).into_iter().map(|e| (0, e)).collect()
    }
}

/// A page signed in as Ada: two files, a folder "Apps" that holds "Icons", and two in "Mood board".
fn signed_in() -> (Harness, Shared) {
    let tree = serde_json::from_value(json!({"folders": [{"id": "apps", "name": "Apps"}], "files": {"f2": "apps"}})).unwrap();
    let present = serde_json::from_value(json!({"f1": [
        {"name": "Hana Moss", "color": "#3366FF", "editing": true},
        {"name": "Claude (for Hana Moss)", "color": "#FF8800", "agent": true},
        {"name": "Bo Li", "color": "#22AA66"},
        {"name": "Ada Lovelace", "color": "#AA33CC", "you": true},
    ]}))
    .unwrap();
    let (mut h, _) = Harness::new();
    let script = Arc::new(Mutex::new(Script { tree, present, fail_presence: false, asked: Vec::new(), answers: Vec::new() }));
    h.app.session.live.install(Box::new(Link(script.clone())));
    h.app.session.sign_in_account(SERVER, "Ada", "ada@example.com");
    h.app.ui.home = true;
    h.frames(8);
    (h, script)
}

fn presence_asked(script: &Shared) -> usize {
    script.lock().unwrap().asked.iter().filter(|r| **r == FilesReq::Presence).count()
}

#[test]
fn the_accounts_folders_show_what_is_in_them() {
    let (mut h, _) = signed_in();
    let s = h.frames(1);
    for text in ["Folders", "New folder", "Apps", "1 file", "Mood board"] {
        assert!(has_text(&s, text), "{text}: {:?}", texts(&s));
    }
    assert!(!has_text(&s, "Icons"), "it is in the folder: {:?}", texts(&s));
    h.click(text_center(&s, "Apps"));
    let s = h.frames(4);
    assert!(has_text(&s, "Icons") && !has_text(&s, "Mood board"), "{:?}", texts(&s));
    assert_eq!(h.app.inspect()["account"]["folder"], "apps");
}

#[test]
fn who_is_in_a_file_shows_with_names_is_asked_again_and_goes_when_unknown() {
    let (mut h, script) = signed_in();
    let s = h.frames(1);
    // Initials for the person, a painted glyph for the agent, and the column's heading.
    assert!(has_text(&s, "HM") && has_text(&s, "BL") && has_text(&s, "Active in file"), "{:?}", texts(&s));
    // Three faces; the fourth is counted.
    assert!(has_text(&s, "+1") && !has_text(&s, "AL"), "{:?}", texts(&s));
    let row = &h.app.inspect()["account"]["files"];
    let mood = row.as_array().unwrap().iter().find(|f| f["id"] == "f1").unwrap();
    assert_eq!(mood["present"][1]["agent"], true, "{mood}");
    assert_eq!(presence_asked(&script), 1);
    h.skip(11.0);
    h.frames(4);
    assert_eq!(presence_asked(&script), 2, "asked again after ten seconds");
    // A server that stops answering: nobody is shown, and nothing pops up about it.
    script.lock().unwrap().fail_presence = true;
    h.skip(11.0);
    let s = h.frames(4);
    assert!(!has_text(&s, "HM") && !has_text(&s, "Active in file"), "{:?}", texts(&s));
    assert!(h.app.ui.toast.is_none(), "{:?}", h.app.ui.toast);
}

#[test]
fn the_keyboard_reaches_who_is_in_a_file_and_hears_the_names() {
    let (mut h, _) = signed_in();
    let mut heard = Vec::new();
    for _ in 0..40 {
        for pressed in [true, false] {
            h.frame(vec![Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
        }
        heard.push(crate::a11y::focused_name(&h.ctx));
    }
    let want = "In this file: Hana Moss · editing, Claude (for Hana Moss) · AI agent, Bo Li, Ada Lovelace · you";
    assert!(heard.iter().any(|n| n == want), "{heard:?}");
}

#[test]
fn the_control_channel_gets_the_tree_of_the_home_screen() {
    let (mut u, _) = home("a11y-tree", &["One"], Section::Recents);
    crate::a11y::tree(&u.ctx);
    u.frame(vec![]);
    u.frame(vec![]);
    let tree = crate::a11y::tree(&u.ctx);
    assert!(tree["pending"].is_null() && !tree["nodes"].as_array().unwrap().is_empty(), "{tree}");
}
