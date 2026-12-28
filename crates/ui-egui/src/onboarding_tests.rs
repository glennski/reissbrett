//! The first start's server and sign-in question (RSB-31 to 33): the address, then email and
//! password, waiting, a refused login, a server that can't be reached, going on without signing in
//! from every step, keyboard only, and what a screen reader gets. The server is a scripted link.

use std::sync::{Arc, Mutex};

use egui::accesskit::{Node, Role};
use egui::{Event, Key, Pos2, Shape};
use reissbrett_engine::Session;
use reissbrett_engine::account::{AccountInfo, AccountReq};
use reissbrett_engine::live::{Event as LiveEvent, HostOptions, LiveLink, NetReply, NetRequest, Presence, SessionInfo};
use reissbrett_engine::reissbrett_collab::message::ClientMsg;

use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, has_text, text_center, texts};

const URL: &str = "reissbrett.example.com";
const PASSWORD: &str = "not-a-real-password";

#[derive(Default)]
struct Wire {
    out: Vec<(u64, NetRequest)>,
    answers: Vec<LiveEvent>,
    waited: Vec<String>,
}

struct Link(Arc<Mutex<Wire>>);

impl LiveLink for Link {
    fn host(&mut self, _: u64, _: HostOptions) -> Result<SessionInfo, String> {
        Err("no".into())
    }
    fn join(&mut self, _: u64, _: &str, _: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn leave(&mut self, _: u64) {}
    fn presence(&mut self, _: u64, _: &Presence) {}
    fn send(&mut self, _: u64, _: ClientMsg) {}
    fn poll(&mut self) -> Vec<(u64, LiveEvent)> {
        std::mem::take(&mut self.0.lock().unwrap().answers).into_iter().map(|e| (0, e)).collect()
    }
    fn server_address(&self, typed: &str) -> Result<String, String> {
        if typed.contains(' ') {
            return Err("not a server address".into());
        }
        Ok(if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") })
    }
    fn account(&mut self, req: AccountReq) -> Result<Option<AccountInfo>, String> {
        self.0.lock().unwrap().waited.push(format!("{req:?}"));
        Ok(None)
    }
    fn background(&mut self, job: u64, req: NetRequest) -> bool {
        self.0.lock().unwrap().out.push((job, req));
        true
    }
}

fn ada() -> AccountInfo {
    let server = "https://reissbrett.example.com".into();
    AccountInfo { server, id: "acct-ada".into(), name: "Ada".into(), email: "ada@example.com".into(), files: Some(0), plain_http: false }
}

/// A first start: the question is open, nobody is signed in.
fn first_start() -> (Ui, Arc<Mutex<Wire>>) {
    let wire = Arc::new(Mutex::new(Wire::default()));
    let mut s = Session::new();
    s.live.install(Box::new(Link(wire.clone())));
    s.prefs.server_setup_pending = true;
    (home(s), wire)
}

/// The window on its home screen (a new session holds a document).
fn home(s: Session) -> Ui {
    let mut u = Ui::new(s);
    u.app.ui.home = true;
    u.frame(vec![]);
    u
}

fn shapes(u: &mut Ui) -> Vec<Shape> {
    u.frame(vec![]);
    u.frame(vec![]);
    flat(&u.frame_output(vec![]).shapes)
}

fn key(u: &mut Ui, key: Key) {
    for pressed in [true, false] {
        u.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
    }
    u.frame(vec![]);
}

fn type_text(u: &mut Ui, text: &str) {
    u.frame(vec![Event::Text(text.into())]);
    u.frame(vec![]);
}

fn click(u: &mut Ui, at: Pos2) {
    for pressed in [true, false] {
        let button = Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        u.frame(vec![Event::PointerMoved(at), button]);
    }
    u.frame(vec![]);
}

fn click_text(u: &mut Ui, label: &str) {
    let s = shapes(u);
    click(u, text_center(&s, label));
}

/// Answer the background request out, as the link would.
fn answer(u: &mut Ui, wire: &Arc<Mutex<Wire>>, reply: Result<Option<AccountInfo>, String>) -> NetRequest {
    let (job, req) = wire.lock().unwrap().out.remove(0);
    wire.lock().unwrap().answers.push(LiveEvent::Net { job, reply: Box::new(NetReply::Account(reply)) });
    for _ in 0..3 {
        u.frame(vec![]);
    }
    req
}

/// From the first step to a sign-in sent, with the keyboard only.
fn sign_in(u: &mut Ui) {
    type_text(u, URL);
    key(u, Key::Enter);
    type_text(u, "ada@example.com");
    key(u, Key::Enter);
    type_text(u, PASSWORD);
    key(u, Key::Enter);
}

fn shown(u: &mut Ui, wanted: &[&str]) {
    let s = shapes(u);
    for w in wanted {
        assert!(has_text(&s, w), "{w:?} is missing: {:?}", texts(&s).iter().map(|t| &t.0).collect::<Vec<_>>());
    }
}

#[test]
fn a_first_start_asks_for_the_server_and_offers_to_go_on_without() {
    let (mut u, wire) = first_start();
    shown(&mut u, &["Connect to Reißbrett", "Server URL", "Next", "Continue without signing in", "You can sign in later in Preferences."]);
    assert!(!has_text(&shapes(&mut u), "New design file"), "the home screen comes after the answer");
    // Nothing typed, then something that is no address: said at the field, nothing is asked of anyone.
    click_text(&mut u, "Next");
    shown(&mut u, &["Enter the address of your server."]);
    type_text(&mut u, "not an address");
    key(&mut u, Key::Enter);
    shown(&mut u, &["That isn't a server address. Enter something like reissbrett.example.com.", "Connect to Reißbrett"]);
    assert!(wire.lock().unwrap().out.is_empty() && wire.lock().unwrap().waited.is_empty());
}

#[test]
fn the_whole_sign_in_works_with_the_keyboard_and_opens_the_home_screen() {
    let (mut u, wire) = first_start();
    type_text(&mut u, URL);
    key(&mut u, Key::Enter);
    shown(&mut u, &["Sign in to your server", URL, "Email", "Password", "Sign in", "Change server URL", "Continue without signing in"]);
    type_text(&mut u, "ada@example.com");
    key(&mut u, Key::Enter);
    type_text(&mut u, PASSWORD);
    assert!(!has_text(&shapes(&mut u), PASSWORD), "the password is never painted");
    key(&mut u, Key::Enter);
    shown(&mut u, &["Signing in…", "Signing you in to reissbrett.example.com.", "Continue without signing in"]);
    let req = answer(&mut u, &wire, Ok(Some(ada())));
    let NetRequest::Account(AccountReq::Password { server, email, password }) = req else { panic!("not a password sign-in") };
    assert_eq!((server.as_str(), email.as_str(), password.expose()), (URL, "ada@example.com", PASSWORD));
    assert!(!u.app.session.prefs.server_setup_pending, "answered: the next start doesn't ask");
    assert!(u.app.ui.account.password.is_empty());
    assert!(!format!("{:?}", u.app.session.journal).contains(PASSWORD));
    assert!(u.app.inspect()["setup"].is_null());
    assert!(!has_text(&shapes(&mut u), "Connect to Reißbrett"));
}

#[test]
fn a_refused_login_says_so_and_keeps_the_address_and_email() {
    let (mut u, wire) = first_start();
    sign_in(&mut u);
    answer(&mut u, &wire, Err("Wrong email or password (check the email and password)".into()));
    shown(&mut u, &["The email or password is wrong. Check both and try again.", "Sign in to your server"]);
    assert_eq!((u.app.ui.account.url.as_str(), u.app.ui.account.email.as_str()), (URL, "ada@example.com"));
    assert!(u.app.ui.account.password.is_empty());
    assert!(u.app.session.prefs.server_setup_pending);
    // The keyboard is in the password field again: type it and press Enter.
    type_text(&mut u, PASSWORD);
    key(&mut u, Key::Enter);
    assert_eq!(wire.lock().unwrap().out.len(), 1);
}

#[test]
fn a_server_that_cannot_be_reached_offers_to_try_again_or_change_the_address() {
    let (mut u, wire) = first_start();
    sign_in(&mut u);
    answer(&mut u, &wire, Err("couldn't reach reissbrett.example.com: connection refused".into()));
    shown(
        &mut u,
        &[
            "Connection failed",
            "The server couldn't be reached. Check the address or your connection.",
            "Try again",
            "Change server URL",
            "Continue without signing in",
        ],
    );
    assert_eq!(u.app.inspect()["setup"]["step"], "failed");
    click_text(&mut u, "Try again");
    let req = answer(&mut u, &wire, Err("the server answered 500".into()));
    let NetRequest::Account(AccountReq::Password { password, .. }) = req else { panic!("not a password sign-in") };
    assert_eq!(password.expose(), PASSWORD, "trying again sends the same login");
    shown(&mut u, &["Connection failed", "the server answered 500"]);
    click_text(&mut u, "Change server URL");
    shown(&mut u, &["Connect to Reißbrett"]);
    assert_eq!((u.app.ui.account.url.as_str(), u.app.ui.account.email.as_str()), (URL, "ada@example.com"));
    assert!(u.app.ui.account.password.is_empty(), "the password doesn't stay around");
}

#[test]
fn going_on_without_signing_in_is_kept_and_reaches_the_home_screen() {
    let (mut u, wire) = first_start();
    click_text(&mut u, "Continue without signing in");
    assert!(!u.app.session.prefs.server_setup_pending);
    shown(&mut u, &["New design file"]);
    assert!(!has_text(&shapes(&mut u), "Connect to Reißbrett"));
    assert!(wire.lock().unwrap().out.is_empty(), "no server was asked anything");
}

#[test]
fn going_on_while_signing_in_gives_the_sign_in_up() {
    let (mut u, wire) = first_start();
    sign_in(&mut u);
    let (job, _) = wire.lock().unwrap().out.remove(0);
    click_text(&mut u, "Continue without signing in");
    assert!(!u.app.session.waiting_for("account.connect"));
    let asked: Vec<String> = wire.lock().unwrap().out.iter().map(|(_, r)| format!("{r:?}")).collect();
    assert!(asked.iter().any(|r| r.contains("Disconnect")), "{asked:?}");
    // The answer that comes late connects nobody.
    wire.lock().unwrap().answers.push(LiveEvent::Net { job, reply: Box::new(NetReply::Account(Ok(Some(ada())))) });
    u.frame(vec![]);
    u.frame(vec![]);
    assert_eq!(u.app.session.live.server_account.info, None);
    assert!(u.app.ui.account.password.is_empty());
    shown(&mut u, &["New design file"]);
}

#[test]
fn a_profile_that_was_never_asked_starts_on_the_home_screen() {
    let mut s = Session::new();
    s.live.install(Box::new(Link(Arc::default())));
    let mut u = home(s);
    shown(&mut u, &["New design file"]);
    assert!(!has_text(&shapes(&mut u), "Connect to Reißbrett"));
    assert!(u.app.inspect()["setup"].is_null());
}

#[test]
fn a_small_window_scrolls_to_the_way_past_the_question() {
    let (mut u, _) = first_start();
    u.screen = egui::vec2(800.0, 420.0);
    type_text(&mut u, URL);
    key(&mut u, Key::Enter);
    let s = shapes(&mut u);
    assert!(has_text(&s, "Sign in to your server"));
    let at = Pos2::new(400.0, 200.0);
    for _ in 0..30 {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: egui::vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        };
        u.frame(vec![Event::PointerMoved(at), wheel]);
    }
    let s = shapes(&mut u);
    let skip = text_center(&s, "Continue without signing in");
    assert!(skip.y < 420.0, "{skip:?}");
    click(&mut u, skip);
    assert!(!u.app.session.prefs.server_setup_pending);
}

fn tree(u: &mut Ui) -> Vec<Node> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let out = u.frame_output(vec![]);
    out.platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect()
}

fn find<'a>(nodes: &'a [Node], role: Role, label: &str) -> &'a Node {
    nodes.iter().find(|n| n.role() == role && n.label() == Some(label)).unwrap_or_else(|| panic!("no {role:?} named {label:?}"))
}

#[test]
fn fields_buttons_and_errors_are_named_for_screen_readers() {
    let (mut u, _) = first_start();
    let nodes = tree(&mut u);
    find(&nodes, Role::TextInput, "Server URL");
    find(&nodes, Role::Button, "Next");
    find(&nodes, Role::Button, "Continue without signing in");
    type_text(&mut u, URL);
    key(&mut u, Key::Enter);
    u.app.ui.account.password = "secret7".into();
    let nodes = tree(&mut u);
    find(&nodes, Role::TextInput, "Email");
    assert_eq!(find(&nodes, Role::TextInput, "Password").value(), Some("•••••••"));
    find(&nodes, Role::Button, "Show password");
    find(&nodes, Role::Button, "Sign in");
    find(&nodes, Role::Button, "Change server URL");
    u.app.ui.account.password.clear();
    click_text(&mut u, "Sign in");
    let nodes = tree(&mut u);
    find(&nodes, Role::Status, "Enter your email and password.");
}
