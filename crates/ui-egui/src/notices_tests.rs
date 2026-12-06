//! The tab bar's notifications (#2946), drawn headless: the bell names its unread count and opens
//! the list, a message's Copy puts its text on the clipboard (never from an injected click),
//! closing marks them read and Clear all empties the list; the control channel does the same.

use std::sync::{Arc, Mutex};

use egui::Key;
use egui::Pos2;
use egui::accesskit::{HasPopup, Live, Node, Role};
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::notices::Origin;
use crate::plugins_browse_tests::{centre, click, named};

/// Services whose system clipboard is a string.
struct Clipboard(Arc<Mutex<Option<String>>>);

impl crate::Services for Clipboard {
    fn clipboard_set_text(&mut self, s: &str) {
        *self.0.lock().unwrap() = Some(s.to_owned());
    }
}

fn at(u: &mut Ui, label: &str) -> Pos2 {
    centre(named(u, label).first().unwrap_or_else(|| panic!("{label} shows")))
}

/// Every node of the accessibility tree of the next frame.
fn nodes(u: &mut Ui) -> Vec<Node> {
    u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes.into_iter().map(|(_, n)| n).collect()
}

fn press_key(u: &mut Ui, key: Key) {
    let e = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    u.frame(vec![e(true), e(false)]);
}

#[test]
fn the_bell_lists_missed_messages_copies_one_and_clears_them() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.ctx.enable_accesskit();
    u.app.toast("First thing");
    u.app.toast("Second thing");
    u.frame(vec![]);

    let expanded = |u: &mut Ui| named(u, "Notifications, 2 unread").first().map(|n| (n.has_popup(), n.is_expanded()));
    assert_eq!(expanded(&mut u), Some((Some(HasPopup::Menu), Some(false))), "the bell opens a popup, closed for now");
    let bell = at(&mut u, "Notifications, 2 unread");
    click(&mut u, bell);
    assert!(u.app.ui.notices.is_open());
    assert_eq!(expanded(&mut u), Some((Some(HasPopup::Menu), Some(true))), "and says when its list is open");

    let clipboard = Arc::new(Mutex::new(None));
    u.app.services = Box::new(Clipboard(clipboard.clone()));
    let copy = at(&mut u, "Copy");
    u.app.control_synthetic = true;
    click(&mut u, copy);
    assert_eq!(*clipboard.lock().unwrap(), None, "an injected click leaves the system clipboard alone");
    u.app.control_synthetic = false;
    click(&mut u, copy);
    assert_eq!(clipboard.lock().unwrap().as_deref(), Some("Second thing"), "the newest message's Copy copies its text");

    // The bell again closes the list, and what it showed is read.
    click(&mut u, bell);
    assert!(!u.app.ui.notices.is_open());
    assert_eq!(u.app.ui.notices.unread(), 0);
    assert!(!named(&mut u, "Notifications").is_empty(), "with nothing unread the bell is named plainly");

    click(&mut u, bell);
    let clear = at(&mut u, "Clear all");
    click(&mut u, clear);
    assert_eq!(u.app.ui.notices.inspect()["items"], json!([]));
}

#[test]
fn the_keyboard_moves_into_the_list_and_back_to_the_bell() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.app.toast("Saved");
    u.frame(vec![]);
    u.app.ui.nav.keyboard = true;
    u.ctx.memory_mut(|m| m.request_focus(crate::notices::bell_id()));
    u.frame(vec![]);
    press_key(&mut u, Key::Enter);
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(u.app.ui.notices.is_open());
    let focused = u.ctx.memory(|m| m.focused());
    assert!(focused.is_some_and(|f| f != crate::notices::bell_id()), "opening the list moves the keyboard into it");
    press_key(&mut u, Key::Escape);
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(!u.app.ui.notices.is_open());
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(crate::notices::bell_id()), "closing it returns the keyboard to the bell");
}

#[test]
fn the_control_channel_opens_closes_and_clears_the_list() {
    let mut u = Ui::new(Session::new());
    u.app.toast("Saved");
    let ctx = u.ctx.clone();
    let set = |u: &mut Ui, v| crate::control::handle(&mut u.app, &ctx, "ui.set", &json!({"notices": v}));
    let open = set(&mut u, json!(true)).unwrap();
    assert_eq!(open["notices"]["open"], json!(true));
    assert_eq!(open["notices"]["items"][0]["text"], json!("Saved"));
    let closed = set(&mut u, json!(false)).unwrap();
    assert_eq!(closed["notices"]["unread"], json!(0), "closing marks them read");
    u.app.toast("Exported");
    assert_eq!(set(&mut u, json!(false)).unwrap()["notices"]["unread"], json!(0), "closing a closed list marks them read too");
    assert!(set(&mut u, json!(3)).is_err(), "anything else is refused");
    let cleared = set(&mut u, json!("clear")).unwrap();
    assert_eq!(cleared["notices"]["items"], json!([]));
}

#[test]
fn a_view_only_window_has_no_list_to_open() {
    let bytes = reissbrett_engine::cmd::file::file_bytes(Session::new().ds().unwrap()).unwrap();
    let mut u = Ui::new(Session::empty());
    crate::view_only::open(&mut u.app, "Proto.figcraft", Box::pin(std::future::ready(Ok(bytes))), None);
    u.app.toast("Saved");
    let ctx = u.ctx.clone();
    let open = crate::control::handle(&mut u.app, &ctx, "ui.set", &json!({"notices": true}));
    assert!(open.is_err(), "a window without a tab bar refuses to open the list");
    assert!(!u.app.ui.notices.is_open());
    // Closing and clearing stay allowed, and the message is still kept (and shown as a toast).
    assert!(crate::control::handle(&mut u.app, &ctx, "ui.set", &json!({"notices": false})).is_ok());
    assert_eq!(u.app.ui.notices.inspect()["items"][0]["text"], json!("Saved"));
    assert!(u.app.ui.toast.is_some(), "the viewer sees the message as a toast, and only that");
}

#[test]
fn a_message_that_shows_again_is_one_row_with_a_count() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.ctx.enable_accesskit();
    for _ in 0..3 {
        u.app.toast("Saved");
    }
    u.frame(vec![]);
    let items = u.app.ui.notices.inspect()["items"].clone();
    assert_eq!(items.as_array().map(Vec::len), Some(1), "three times the same words is one entry");
    assert_eq!(items[0]["count"], json!(3));
    let bell = at(&mut u, "Notifications, 1 unread");
    click(&mut u, bell);
    assert!(nodes(&mut u).iter().any(|n| n.label().or(n.value()) == Some("×3")), "the row says how often it showed");
}

#[test]
fn each_row_says_its_origin_count_and_unread_state_and_copy_names_its_message() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.ctx.enable_accesskit();
    u.app.toast("Saved");
    u.app.toast("Saved");
    u.app.toast_from(Origin::Server, "Offline");
    u.frame(vec![]);
    let bell = at(&mut u, "Notifications, 2 unread");
    click(&mut u, bell);
    let all = nodes(&mut u);
    let rows: Vec<&str> = all.iter().filter(|n| n.role() == Role::ListItem).filter_map(|n| n.label()).collect();
    let row = |what: &str| rows.iter().find(|r| r.contains(what)).unwrap_or_else(|| panic!("a row for {what} in {rows:?}"));
    assert!(row("Offline").contains("Server") && row("Offline").contains("unread"), "origin and state: {rows:?}");
    assert!(row("Saved").contains("2 times"), "how often: {rows:?}");
    assert!(!row("Saved").contains("Server"), "the app's own messages carry no origin");
    let copies: Vec<&str> = all.iter().filter(|n| n.label() == Some("Copy")).filter_map(|n| n.description()).collect();
    assert!(copies.contains(&"Saved") && copies.contains(&"Offline"), "each Copy says which message it copies: {copies:?}");
    // Read, the rows no longer say unread.
    click(&mut u, bell);
    click(&mut u, bell);
    let all = nodes(&mut u);
    assert!(all.iter().filter(|n| n.role() == Role::ListItem).filter_map(|n| n.label()).all(|l| !l.contains("unread")));
}

#[test]
fn the_toast_is_read_out_with_its_origin_when_it_is_not_the_apps_own() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.ctx.enable_accesskit();
    u.app.toast_from(Origin::Server, "Offline");
    u.frame(vec![]);
    let said = named(&mut u, "Server: Offline");
    assert_eq!(said.first().map(Node::live), Some(Some(Live::Polite)), "a server message is announced, naming the server");
    u.app.toast("Saved");
    u.frame(vec![]);
    assert_eq!(named(&mut u, "Saved").first().map(Node::live), Some(Some(Live::Polite)), "the app's own are announced as they are");
}

#[test]
fn a_message_raised_during_a_control_call_is_automations_and_a_returned_error_stays_the_callers() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    let ctx = u.ctx.clone();
    // A call that fails answers with its error; the list does not take it over.
    let failed = crate::control::handle(&mut u.app, &ctx, "engine.execute", &json!({"command": "no.such.command"}));
    assert!(failed.is_err(), "the caller still gets the error");
    assert_eq!(u.app.ui.notices.inspect()["items"], json!([]), "and the list has nothing the caller already has");
    // A message a control call raises is kept as automation's, apart from the same words from the app.
    u.app.control_synthetic = true;
    u.app.toast("Export finished");
    u.app.control_synthetic = false;
    u.app.toast("Export finished");
    let items = u.app.ui.notices.inspect()["items"].clone();
    assert_eq!(items.as_array().map(Vec::len), Some(2), "the same words from two origins are two entries");
    assert_eq!((items[0]["origin"].clone(), items[1]["origin"].clone()), (json!("app"), json!("automation")));
    // A command the person ran that fails still shows its error as before, and the list keeps it.
    assert!(u.app.run("no.such.command", json!({})).is_none());
    assert!(u.app.ui.last_error.is_some() && u.app.ui.toast.is_some());
    assert_eq!(u.app.ui.notices.inspect()["items"].as_array().map(Vec::len), Some(3));
}

#[test]
fn a_background_command_that_fails_is_listed_as_the_servers_even_during_a_control_call() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    let ctx = u.ctx.clone();
    u.app.run_background(&ctx, "no.such.command", json!({}), Box::new(|_, _, _| {}));
    u.app.control_synthetic = true;
    u.app.run_background(&ctx, "no.such.command", json!({}), Box::new(|_, _, _| {}));
    u.app.control_synthetic = false;
    let items = u.app.ui.notices.inspect()["items"].clone();
    assert!(items.as_array().is_some_and(|l| !l.is_empty()), "the failure is kept");
    assert!(items.as_array().unwrap().iter().all(|i| i["origin"] == json!("server")), "every failure says it came from the server: {items}");
    assert!(u.app.ui.last_error.is_some(), "and it stays the last error");
}

#[test]
fn the_toast_shows_the_origin_that_its_accessible_name_starts_with() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.ctx.enable_accesskit();
    u.app.toast_from(Origin::Server, "Offline");
    u.frame(vec![]);
    let out = u.frame_output(vec![]);
    let drawn: Vec<String> =
        out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None }).collect();
    assert!(drawn.iter().any(|t| t == "Server: Offline"), "the visible toast carries the origin too: {drawn:?}");
}

#[test]
fn tab_walks_from_the_toolbar_through_the_bell_and_on_and_shift_tab_walks_back() {
    let mut u = Ui::new(Session::new());
    u.app.run("file.new", json!({}));
    u.app.toast("Saved");
    u.frame(vec![]);
    u.frame(vec![]);
    // F6 from the canvas: the properties, then the toolbar.
    press_key(&mut u, Key::F6);
    press_key(&mut u, Key::F6);
    let bell = crate::notices::bell_id();
    let tab = |u: &mut Ui, shift: bool| {
        let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        let e = |pressed| egui::Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers };
        u.frame(vec![e(true), e(false)]);
    };
    // The tab bar has no F6 region of its own: its controls (the bell among them) are Tab stops.
    let mut stops = 0;
    while u.ctx.memory(|m| m.focused()) != Some(bell) {
        assert!(stops < 80, "Tab never reached the bell");
        tab(&mut u, false);
        stops += 1;
    }
    tab(&mut u, false);
    assert!(u.ctx.memory(|m| m.focused()).is_some_and(|f| f != bell), "Tab goes on past the bell: it is no trap");
    tab(&mut u, true);
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(bell), "and Shift+Tab comes back to it");
}

#[test]
fn a_command_that_is_not_available_reads_as_a_sentence_without_its_id() {
    let mut u = Ui::new(Session::new());
    let error = reissbrett_engine::EngineError::Disabled("edit.paste".into(), "the clipboard is empty".into());
    u.app.failed_from(Origin::Automation, "edit.paste", &error);
    let items = u.app.ui.notices.inspect()["items"].clone();
    let text = items[0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("clipboard is empty") && !text.contains("edit.paste"), "{text}");
    assert!(u.app.ui.last_error.as_deref().is_some_and(|e| e.contains("edit.paste")), "the control call keeps the id in its error");
}
