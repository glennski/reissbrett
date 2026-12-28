//! Preferences ▸ Privacy (RSB-131): that the section lists every place the app can reach out to with
//! its hosts and its state, that font permissions are listed and can be revoked (and no command can
//! give one), and what a screen reader gets.

use std::sync::{Mutex, MutexGuard, PoisonError};

use egui::accesskit::{Node, Role};
use reissbrett_engine::Session;
use reissbrett_engine::fonts;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::privacy_prefs::{Kind, host_of};

/// The font store's setting is the process's: the tests that read or change it take turns.
static FONT_STORE: Mutex<()> = Mutex::new(());

/// Holds the font store for one test, in a folder of the tests' own where downloading is off, and
/// leaves it off when the test ends.
pub(crate) struct FontStore(Option<MutexGuard<'static, ()>>);

impl Drop for FontStore {
    fn drop(&mut self) {
        // Off again before the next test takes its turn.
        let _ = fonts::disallow_downloads();
        self.0.take();
    }
}

/// Take turns with the other tests that depend on the font store's setting.
pub(crate) fn font_store() -> FontStore {
    let guard = FONT_STORE.lock().unwrap_or_else(PoisonError::into_inner);
    fonts::download::use_store_dir(std::env::temp_dir().join(format!("reissbrett-ui-font-store-{}", std::process::id())));
    let _ = fonts::disallow_downloads();
    FontStore(Some(guard))
}

fn preferences() -> Ui {
    let mut u = Ui::new(Session::new());
    u.app.ui.preferences = true;
    u.app.ui.preferences_tab = crate::dialogs::PrefsTab::Privacy;
    u.frame(vec![]);
    u
}

/// Everything the window shows, as one text: what is painted and what a screen reader is given
/// (the window scrolls, and the tree holds what is scrolled out of view as well).
fn shown(u: &mut Ui) -> String {
    let painted = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    let named: Vec<String> = nodes(u).iter().flat_map(|n| [n.label(), n.value()]).flatten().map(str::to_string).collect();
    painted.into_iter().chain(named).collect::<Vec<_>>().join("\n")
}

/// Click the control of that role and name the way a screen reader does (the action reaches it
/// even where the window's scroll area has it out of view): a name can belong to a label as well as
/// to its control.
fn click(u: &mut Ui, role: Role, label: &str) {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let update = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
    let (target, _) =
        update.nodes.iter().find(|(_, n)| n.role() == role && n.label() == Some(label)).unwrap_or_else(|| panic!("no {label:?} control"));
    u.frame(vec![egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Click,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: *target,
        data: None,
    })]);
    u.frame(vec![]);
}

fn nodes(u: &mut Ui) -> Vec<Node> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect()
}

#[test]
fn a_url_is_reduced_to_the_host_the_app_would_contact() {
    assert_eq!(host_of("wss://collab.example.com/"), "collab.example.com");
    assert_eq!(host_of("https://user:secret@nas.local:47900/path?x=1"), "nas.local:47900");
    assert_eq!(host_of("collab.example.com"), "collab.example.com");
    assert_eq!(host_of("  "), "");
}

#[test]
fn the_section_names_every_place_the_app_can_reach_with_where_and_what_state() {
    let _store = font_store();
    let mut u = preferences();
    let text = shown(&mut u);
    assert!(text.contains("Privacy"), "the section has its name: {text}");
    for kind in Kind::all() {
        assert!(text.contains(kind.title()), "{} is listed", kind.title());
    }
    assert!(text.contains("cdn.jsdelivr.net") && text.contains("raw.githubusercontent.com"), "the font hosts are named");
    if !cfg!(target_arch = "wasm32") {
        assert!(text.contains("registry.npmjs.org"), "the icon host is named");
    }
    let server = reissbrett_engine::live::DEFAULT_SERVER;
    assert!(text.contains(&host_of(server)), "the online sharing server is named: {text}");
}

#[test]
fn emptying_the_server_address_reads_as_online_sharing_off() {
    let _store = font_store();
    let mut u = preferences();
    assert!(shown(&mut u).contains("On, once you share"), "the default server is on");
    u.app.session.prefs.publish_server = String::new();
    u.frame(vec![]);
    let text = shown(&mut u);
    assert!(text.contains("Off: the server address is empty"), "{text}");
    assert!(!text.contains("On, once you share"));
}

#[test]
fn the_details_say_when_each_is_contacted_and_what_is_sent_only_once_opened() {
    let _store = font_store();
    let mut u = preferences();
    assert!(!shown(&mut u).contains("When: "), "folded away until asked for");
    click(&mut u, Role::Button, "When it is contacted and what is sent");
    let text = shown(&mut u);
    for kind in Kind::all() {
        assert!(text.contains(kind.title()), "{} is in the details", kind.title());
    }
    assert!(text.matches("When: ").count() >= Kind::all().len(), "each says when: {text}");
    assert!(text.matches("Sent: ").count() >= Kind::all().len(), "each says what it sends: {text}");
}

#[test]
fn the_font_permissions_are_listed_and_revoked_one_by_one() {
    let _store = font_store();
    let mut u = preferences();
    assert!(!fonts::downloads_allowed(), "off until the user allows it");
    assert!(shown(&mut u).contains("Off: nothing is downloaded from"));
    assert!(!shown(&mut u).contains("Manage permissions"), "nothing to manage yet");

    // What the question before a download does on Load.
    u.app.session.grant_font_consent("google/fonts").unwrap();
    u.frame(vec![]);
    assert!(shown(&mut u).contains("On for the files you allowed: 1"));
    click(&mut u, Role::Button, "Manage permissions");
    click(&mut u, Role::Button, "Revoke: Untitled · Google Fonts");
    assert_eq!(u.app.session.font_consents().count(), 0, "the click took it back");
    assert!(!fonts::downloads_allowed(), "the last one turns the store's switch off");
    assert!(shown(&mut u).contains("Off: nothing is downloaded from"));
}

#[test]
fn no_command_can_turn_font_downloading_on() {
    let _store = font_store();
    let mut u = preferences();
    let refused = u.app.session.execute("font.download", &json!({"family": "Lato"}));
    assert!(refused.is_err(), "a command is refused while downloading is off");
    assert!(!fonts::downloads_allowed(), "and it did not turn it on");
    assert!(
        !reissbrett_engine::all_commands().iter().any(|c| c.id.to_lowercase().contains("allowdownload")),
        "there is no command that allows downloads"
    );
}

#[test]
fn the_switches_and_state_lines_are_named_for_a_screen_reader() {
    let _store = font_store();
    let mut u = preferences();
    let nodes = nodes(&mut u);
    let named = |role: Role, label: &str| nodes.iter().find(|n| n.role() == role && n.label() == Some(label));
    if !cfg!(target_arch = "wasm32") {
        let icons = named(Role::CheckBox, "Allow icon library downloads").expect("the icon switch is a checkbox with its label");
        assert_eq!(icons.toggled(), Some(egui::accesskit::Toggled::False), "its state is off");
    }
    let fold = named(Role::Button, "When it is contacted and what is sent").expect("the fold is a button");
    assert_eq!(fold.is_expanded(), Some(false));
    let states = nodes.iter().filter(|n| n.role() == Role::Status && n.label().is_some_and(|l| l.starts_with("Off") || l.starts_with("On"))).count();
    assert!(states >= 3, "state lines are live regions: {states}");
}
