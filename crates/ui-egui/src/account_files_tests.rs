//! Home ▸ Your files in the window, for a page signed in to an account: the home screen starts on
//! the files the server lists, a row opens its file as a session of the account, New file makes
//! one on the server, the row menu deletes (after asking), and a server that can't be reached says
//! so; a page that isn't signed in starts on Recents.

use std::sync::{Arc, Mutex};

use egui::{Shape, pos2};
use reissbrett_engine::live::{
    AccountFile, CoverAnswer, Event as LiveEvent, FilesReply, FilesReq, HostOptions, LiveLink, NetReply, NetRequest, Presence, SessionInfo,
};
use reissbrett_engine::reissbrett_collab::message::ClientMsg;
use serde_json::json;

use crate::live_tests::{Harness, has_text, text_center, texts};

const SERVER: &str = "wss://reissbrett.test/";

/// What the scripted server keeps and was asked, and the answers the link hands out next.
#[derive(Default)]
struct Script {
    files: Vec<AccountFile>,
    asked: Vec<FilesReq>,
    joined: Vec<String>,
    answers: Vec<LiveEvent>,
    offline: bool,
    session: u64,
    /// The covers the server keeps: file id to (version, PNG).
    covers: std::collections::HashMap<String, (u64, Vec<u8>)>,
    /// Asking for or sending a cover fails.
    cover_fails: bool,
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
    fn join(&mut self, session: u64, link: &str, _: &str) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.session = session;
        s.joined.push(link.to_string());
        Ok(())
    }
    fn account_files(&mut self, req: FilesReq) -> Result<FilesReply, String> {
        let mut s = self.0.lock().unwrap();
        s.asked.push(req.clone());
        if s.offline {
            return Err("no answer from the server".into());
        }
        Ok(match req {
            FilesReq::List => FilesReply::Files(s.files.clone()),
            FilesReq::Create { name } => {
                let made = file(&format!("n{}", s.files.len() + 1), &name);
                s.files.insert(0, made.clone());
                FilesReply::File(made)
            }
            FilesReq::Rename { id, name } => {
                let f = s.files.iter_mut().find(|f| f.id == id).ok_or("no such file")?;
                f.name = name;
                FilesReply::File(f.clone())
            }
            FilesReq::Remove { id } => {
                s.files.retain(|f| f.id != id);
                FilesReply::Done
            }
            FilesReq::Cover { .. } | FilesReq::SetCover { .. } if s.cover_fails => return Err("the cover store is down".into()),
            FilesReq::Cover { id, since } => FilesReply::Cover(match s.covers.get(&id) {
                Some((version, _)) if since == Some(*version) => CoverAnswer::Unchanged { version: *version },
                Some((version, png)) => CoverAnswer::Picture { version: *version, png: png.clone() },
                None => CoverAnswer::None,
            }),
            FilesReq::SetCover { id, png } => {
                let version = s.covers.get(&id).map_or(1, |c| c.0 + 1);
                if png.is_empty() {
                    s.covers.remove(&id);
                } else {
                    s.covers.insert(id, (version, png));
                }
                FilesReply::CoverSet { version }
            }
            FilesReq::Import { .. }
            | FilesReq::Access(_)
            | FilesReq::Folders
            | FilesReq::Presence
            | FilesReq::FolderCreate { .. }
            | FilesReq::FolderUpdate { .. }
            | FilesReq::FolderRemove { .. }
            | FilesReq::Move { .. } => return Err("not in this test".into()),
        })
    }
    fn background(&mut self, job: u64, req: NetRequest) -> bool {
        // Answered at the next poll, as the network would.
        let reply: NetReply = self.request(req);
        self.0.lock().unwrap().answers.push(LiveEvent::Net { job, reply: Box::new(reply) });
        true
    }
    fn leave(&mut self, _: u64) {}
    fn presence(&mut self, _: u64, _: &Presence) {}
    fn send(&mut self, _: u64, _: ClientMsg) {}
    fn poll(&mut self) -> Vec<(u64, LiveEvent)> {
        let mut s = self.0.lock().unwrap();
        let session = s.session;
        std::mem::take(&mut s.answers).into_iter().map(|e| (if matches!(e, LiveEvent::Net { .. }) { 0 } else { session }, e)).collect()
    }
}

/// A window on the home screen of a page signed in as Ada, with these files in her account.
fn harness(files: Vec<AccountFile>) -> (Harness, Shared) {
    let (mut h, _) = Harness::new();
    let script = Shared::default();
    script.lock().unwrap().files = files;
    h.app.session.live.install(Box::new(Link(script.clone())));
    h.app.session.sign_in_account(SERVER, "Ada", "ada@example.com");
    h.app.ui.home = true;
    h.frames(5);
    (h, script)
}

fn names(shapes: &[Shape]) -> Vec<String> {
    texts(shapes).iter().map(|t| t.0.clone()).collect()
}

/// Open the menu of the row of the file called `name`.
fn menu(h: &mut Harness, name: &str) -> Vec<Shape> {
    let shapes = h.frames(1);
    // The button at the row's end (the list is 1000 wide from x = 280; the button is 24 wide, 8 from the edge).
    h.click(pos2(280.0 + 1000.0 - 20.0, text_center(&shapes, name).y));
    h.frames(3)
}

fn click(h: &mut Harness, shapes: &[Shape], text: &str) -> Vec<Shape> {
    h.click(text_center(shapes, text));
    h.frames(4)
}

#[test]
fn a_signed_in_page_starts_on_its_files_and_asks_the_server_once() {
    let (mut h, script) = harness(vec![file("f1", "Mood board"), file("f2", "Icons")]);
    let shapes = h.frames(1);
    for t in ["Your files", "Mood board", "Icons", "Name", "Last modified", "2 KB", "2026-10-12"] {
        assert!(has_text(&shapes, t), "the home screen shows {t:?}: {:?}", names(&shapes));
    }
    assert_eq!(script.lock().unwrap().asked, [FilesReq::List]);
    let a = &h.app.inspect()["account"];
    assert_eq!((&a["signedIn"], &a["open"], &a["files"][1]["name"]), (&json!(true), &json!(true), &json!("Icons")));
    // Staying asks nothing more.
    h.frames(10);
    assert_eq!(script.lock().unwrap().asked.len(), 1);
}

#[test]
fn a_page_that_is_not_signed_in_starts_on_recents_and_lists_no_account_files() {
    let (mut h, _) = Harness::new();
    h.app.ui.home = true;
    let shapes = h.frames(3);
    assert!(has_text(&shapes, "Recents") && has_text(&shapes, "Online") && has_text(&shapes, "Your files"), "{:?}", names(&shapes));
    assert_eq!(h.app.ui.home_view.section, crate::home::Section::Recents);
    assert_eq!(h.app.inspect()["account"]["signedIn"], false);
}

#[test]
fn a_row_opens_its_file_as_a_session_of_the_account() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    let shapes = h.frames(1);
    let shapes = click(&mut h, &shapes, "Mood board");
    assert_eq!(script.lock().unwrap().joined, ["figcraft://join?server=wss://reissbrett.test/&file=f1&account=1"]);
    assert!(has_text(&shapes, "Loading file …") && h.app.ui.home, "still on the home screen while it joins, with the loading card");
    assert_eq!(h.app.session.live.iter().filter(|l| l.account.as_deref() == Some("f1")).count(), 1);
}

#[test]
fn a_file_that_failed_to_open_can_be_tried_again_from_the_loading_card() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    let shapes = h.frames(1);
    click(&mut h, &shapes, "Mood board");
    script.lock().unwrap().answers.push(LiveEvent::Status(reissbrett_engine::live::Status::Failed { reason: "Couldn't reach the server".into() }));
    let shapes = h.frames(2);
    assert!(has_text(&shapes, "We are stuck for the moment.") && has_text(&shapes, "Try again"), "{:?}", names(&shapes));
    let shapes = click(&mut h, &shapes, "Try again");
    assert_eq!(script.lock().unwrap().joined.len(), 2, "the same file is asked for again");
    assert!(has_text(&shapes, "Loading file …"), "{:?}", names(&shapes));
}

#[test]
fn new_file_makes_one_on_the_server_and_opens_it() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    let shapes = h.frames(1);
    let shapes = click(&mut h, &shapes, "New file");
    assert_eq!(script.lock().unwrap().asked.last(), Some(&FilesReq::Create { name: "Untitled".into() }));
    assert_eq!(script.lock().unwrap().joined, ["figcraft://join?server=wss://reissbrett.test/&file=n2&account=1"]);
    assert!(has_text(&shapes, "Loading file …"), "{:?}", names(&shapes));
}

#[test]
fn the_row_menu_deletes_after_asking() {
    let (mut h, script) = harness(vec![file("f1", "Mood board"), file("f2", "Icons")]);
    let shapes = menu(&mut h, "Mood board");
    for t in ["Open", "Rename…", "Delete…"] {
        assert!(has_text(&shapes, t), "the menu has {t:?}");
    }
    let shapes = click(&mut h, &shapes, "Delete…");
    assert!(has_text(&shapes, "Delete Mood board from your account?"), "{:?}", names(&shapes));
    assert!(script.lock().unwrap().files.len() == 2, "nothing is deleted before it is confirmed");
    // Cancel keeps it.
    let shapes = click(&mut h, &shapes, "Cancel");
    assert!(!has_text(&shapes, "Delete Mood board from your account?") && script.lock().unwrap().files.len() == 2);
    let shapes = menu(&mut h, "Mood board");
    let shapes = click(&mut h, &shapes, "Delete…");
    let shapes = click(&mut h, &shapes, "Delete");
    assert_eq!(script.lock().unwrap().asked.last(), Some(&FilesReq::Remove { id: "f1".into() }));
    assert!(!has_text(&shapes, "Mood board") && has_text(&shapes, "Icons"), "{:?}", names(&shapes));
    assert_eq!(h.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default(), "Mood board was deleted");
}

#[test]
fn a_server_that_cant_be_reached_says_so_and_try_again_asks_again() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    // The first list worked before the server went away; going to Recents and back asks again.
    script.lock().unwrap().offline = true;
    let shapes = h.frames(1);
    let shapes = click(&mut h, &shapes, "Recents");
    let shapes = click(&mut h, &shapes, "Your files");
    assert!(has_text(&shapes, "Couldn't reach your account's files: no answer from the server"), "{:?}", names(&shapes));
    assert!(has_text(&shapes, "Mood board"), "what was listed stays");
    script.lock().unwrap().offline = false;
    let shapes = click(&mut h, &shapes, "Try again");
    assert!(!has_text(&shapes, "Try again"), "{:?}", names(&shapes));
}

/// Where the texts `s` start across (their x), top to bottom.
fn xs(shapes: &[Shape], s: &str) -> Vec<f32> {
    texts(shapes).iter().filter(|t| t.0 == s).map(|t| t.1.x).collect()
}

#[test]
fn the_list_has_columns_that_stand_at_the_same_place_whatever_the_names_say() {
    let long =
        "A file with a name that goes on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on";
    let (mut h, _) = harness(vec![file("f1", "Icons"), file("f2", long)]);
    let shapes = h.frames(1);
    for column in ["2026-10-12", "2 KB"] {
        let at = xs(&shapes, column);
        assert!(at.len() == 2 && (at[0] - at[1]).abs() < 0.5, "{column} stands at the same x in every row: {at:?}");
    }
    // The header over the names starts where the names do; the one over the dates where the dates do.
    let (head, name) = (xs(&shapes, "Name"), xs(&shapes, "Icons"));
    assert!(!head.is_empty() && !name.is_empty() && (head[0] - name[0]).abs() < 0.5, "{head:?} {name:?}");
    // The sort button above the list reads the same as the header: the header is the lower one.
    let head = texts(&shapes).into_iter().filter(|t| t.0 == "Last modified").max_by(|a, b| a.1.y.total_cmp(&b.1.y)).map(|t| t.1.x);
    let date = xs(&shapes, "2026-10-12");
    assert!(head.is_some_and(|x| (x - date[0]).abs() < 0.5), "{head:?} {date:?}");
    // The long name is cut with an ellipsis, and the dates stayed where they were.
    assert!(!has_text(&shapes, long));
    assert!(texts(&shapes).iter().any(|t| t.0.starts_with("A file with a name") && t.0.ends_with('…')), "{:?}", names(&shapes));
}

/// Where the text `s` is on screen (its middle).
fn at(shapes: &[Shape], s: &str) -> egui::Pos2 {
    text_center(shapes, s)
}

fn ui_set(h: &mut Harness, p: serde_json::Value) {
    let ctx = h.ctx.clone();
    crate::control::handle(&mut h.app, &ctx, "ui.set", &p).unwrap();
}

#[test]
fn the_view_switch_shows_the_same_files_in_the_same_order_and_keeps_the_choice() {
    let (mut h, _) = harness(vec![file("f1", "Zebra"), file("f2", "Apple"), file("f3", "Mango")]);
    assert_eq!(h.app.inspect()["account"]["view"], "list", "the list it always was");
    ui_set(&mut h, json!({"homeAccountSort": "name", "homeAccountOrder": "asc"}));
    let shapes = h.frames(2);
    // In the list the files go down, by name.
    let (a, m, z) = (at(&shapes, "Apple"), at(&shapes, "Mango"), at(&shapes, "Zebra"));
    assert!(a.y < m.y && m.y < z.y, "{a:?} {m:?} {z:?}");
    // As cards the same files, in the same order, go across.
    ui_set(&mut h, json!({"homeAccountView": "grid"}));
    let shapes = h.frames(2);
    assert_eq!(h.app.inspect()["account"]["view"], "grid");
    for name in ["Apple", "Mango", "Zebra"] {
        assert!(has_text(&shapes, name), "{name} is on a card: {:?}", names(&shapes));
    }
    let (a, m, z) = (at(&shapes, "Apple"), at(&shapes, "Mango"), at(&shapes, "Zebra"));
    assert!(a.x < m.x && m.x < z.x, "{a:?} {m:?} {z:?}");
    assert!(!has_text(&shapes, "Last modified"), "a card has no column headers");
    assert_eq!(h.app.session.prefs.home_views.get("account").map(String::as_str), Some("grid"), "kept in the preferences");
    // And back: the order was kept through both.
    ui_set(&mut h, json!({"homeAccountView": "list"}));
    let shapes = h.frames(2);
    assert!(at(&shapes, "Apple").y < at(&shapes, "Zebra").y);
    let a = &h.app.inspect()["account"];
    assert_eq!((&a["sort"], &a["order"]), (&json!("name"), &json!("asc")));
}

#[test]
fn the_chosen_file_stays_chosen_through_a_change_of_view() {
    let (mut h, _) = harness(vec![file("f1", "Zebra"), file("f2", "Apple")]);
    h.app.ui.home_view.account.selected = Some("f2".into());
    for view in ["grid", "list"] {
        ui_set(&mut h, json!({"homeAccountView": view}));
        h.frames(2);
        assert_eq!(h.app.inspect()["account"]["selected"], "f2", "{view}");
    }
}

#[test]
fn a_card_opens_its_file_like_a_row() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    ui_set(&mut h, json!({"homeAccountView": "grid"}));
    let shapes = h.frames(2);
    h.click(at(&shapes, "Mood board"));
    h.frames(3);
    assert_eq!(script.lock().unwrap().joined, ["figcraft://join?server=wss://reissbrett.test/&file=f1&account=1"]);
}

/// A real cover, as the engine draws it: the first page of a file with a shape on it.
fn a_cover() -> Vec<u8> {
    let mut s = reissbrett_engine::Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 160, "height": 100})).unwrap();
    match reissbrett_engine::live::render_cover(s.doc().unwrap()) {
        reissbrett_engine::live::CoverRender::Png(p) => p,
        other => panic!("no cover: {other:?}"),
    }
}

fn cover_states(h: &Harness) -> Vec<(String, String)> {
    let a = h.app.inspect()["account"].clone();
    a["files"].as_array().unwrap().iter().map(|f| (f["id"].as_str().unwrap().to_string(), f["cover"].as_str().unwrap().to_string())).collect()
}

fn state_of(h: &Harness, id: &str) -> String {
    cover_states(h).into_iter().find(|(i, _)| i == id).map(|(_, s)| s).unwrap()
}

#[test]
fn a_card_shows_the_picture_the_server_has_and_a_placeholder_for_a_file_without_one() {
    let (mut h, script) = harness(vec![file("f1", "Mood board"), file("f2", "Icons")]);
    script.lock().unwrap().covers.insert("f1".into(), (3, a_cover()));
    // In the list nothing is asked: it has no pictures.
    h.frames(6);
    assert!(!script.lock().unwrap().asked.iter().any(|r| matches!(r, FilesReq::Cover { .. })), "the list asks for no covers");
    ui_set(&mut h, json!({"homeAccountView": "grid"}));
    let shapes = h.frames(12);
    assert_eq!((state_of(&h, "f1").as_str(), state_of(&h, "f2").as_str()), ("picture", "none"));
    assert!(has_text(&shapes, "Icons") && has_text(&shapes, "Mood board"), "both cards are there: {:?}", names(&shapes));
}

#[test]
fn a_cover_that_cannot_be_had_leaves_the_list_and_its_actions_as_they_are() {
    let (mut h, script) = harness(vec![file("f1", "Mood board"), file("f2", "Icons")]);
    script.lock().unwrap().cover_fails = true;
    ui_set(&mut h, json!({"homeAccountView": "grid"}));
    let shapes = h.frames(12);
    assert_eq!(state_of(&h, "f1"), "failed");
    let a = &h.app.inspect()["account"];
    assert!(a["problem"].is_null() && a["offline"] == false, "the list says nothing of it: {a}");
    assert!(has_text(&shapes, "Mood board") && has_text(&shapes, "Icons"));
    // The card still opens its file.
    h.click(text_center(&shapes, "Mood board"));
    h.frames(3);
    assert_eq!(script.lock().unwrap().joined.len(), 1);
    // Back from the loading card to the list (the join is called off).
    h.app.ui.live.home_join = None;
    // The server is back: asked for again with the list.
    {
        let mut s = script.lock().unwrap();
        s.cover_fails = false;
        s.covers.insert("f1".into(), (1, a_cover()));
        // The file changed meanwhile, which is what asks for its cover again.
        s.files[0].updated += 60;
    }
    h.app.run("account.files.list", json!({}));
    h.frames(12);
    assert_eq!(state_of(&h, "f1"), "picture");
}

#[test]
fn a_file_that_changed_gets_its_cover_asked_for_again_and_one_that_did_not_keeps_it() {
    let (mut h, script) = harness(vec![file("f1", "Mood board")]);
    script.lock().unwrap().covers.insert("f1".into(), (3, a_cover()));
    ui_set(&mut h, json!({"homeAccountView": "grid"}));
    h.frames(12);
    assert_eq!(state_of(&h, "f1"), "picture");
    let asks = |script: &Shared| script.lock().unwrap().asked.iter().filter(|r| matches!(r, FilesReq::Cover { .. })).count();
    let first = asks(&script);
    h.frames(8);
    assert_eq!(asks(&script), first, "a file as it was is not asked about again");
    // It changed on the server, and its cover with it.
    {
        let mut s = script.lock().unwrap();
        s.files[0].updated += 60;
        s.covers.insert("f1".into(), (4, a_cover()));
    }
    h.app.run("account.files.list", json!({}));
    h.frames(12);
    let s = script.lock().unwrap();
    let last = s.asked.iter().rev().find_map(|r| if let FilesReq::Cover { since, .. } = r { Some(*since) } else { None });
    assert_eq!(last, Some(Some(3)), "asked with the version it has");
}
