//! The Preferences window's categories as tabs in its title bar (RSB-135, RSB-133): each tab shows
//! only its own settings, the window keeps its name though no title is drawn, the arrow keys step
//! through the tabs, and the Privacy section is one click from the top.

use egui::accesskit::{Action, ActionRequest, Node, Role, TreeId};
use egui::{Event, Key, Modifiers};
use reissbrett_engine::Session;

use crate::dialogs::PrefsTab;
use crate::layers_drag_tests::Ui;

fn tree(u: &mut Ui) -> Vec<(egui::accesskit::NodeId, Node)> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes
}

fn nodes(u: &mut Ui) -> Vec<Node> {
    tree(u).into_iter().map(|(_, n)| n).collect()
}

/// Everything the window names or paints, as one text.
fn shown(u: &mut Ui) -> String {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let out = u.frame_output(vec![]);
    let painted = crate::import_report_tests::shown_texts(out.shapes);
    let named: Vec<String> = out
        .platform_output
        .accesskit_update
        .expect("an AccessKit update")
        .nodes
        .iter()
        .flat_map(|(_, n)| [n.label(), n.value()])
        .flatten()
        .map(str::to_string)
        .collect();
    painted.into_iter().chain(named).collect::<Vec<_>>().join("\n")
}

/// Ask for `action` on the control of that role and name, the way a screen reader does.
fn act(u: &mut Ui, role: Role, label: &str, action: Action) {
    let target = tree(u)
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(label))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("no {label:?} control"));
    u.frame(vec![Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node: target, data: None })]);
    u.frame(vec![]);
}

fn key(u: &mut Ui, key: Key) {
    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    u.frame(vec![event(true), event(false)]);
    u.frame(vec![]);
}

fn open() -> Ui {
    let mut u = Ui::new(Session::new());
    u.app.ui.preferences = true;
    u.frame(vec![]);
    u
}

/// The selected tabs of the Preferences window (the file tabs and the panel tabs behind it have their own).
fn selected(nodes: &[Node]) -> Vec<String> {
    let ours: Vec<&str> = PrefsTab::ALL.iter().map(|t| t.label()).collect();
    nodes
        .iter()
        .filter(|n| n.role() == Role::Tab && n.is_selected() == Some(true))
        .filter_map(|n| n.label().filter(|l| ours.contains(l)).map(str::to_string))
        .collect()
}

#[test]
fn each_category_is_a_tab_that_shows_only_its_own_settings() {
    let mut u = open();
    let all = nodes(&mut u);
    for tab in PrefsTab::ALL {
        assert!(all.iter().any(|n| n.role() == Role::Tab && n.label() == Some(tab.label())), "a tab named {}", tab.label());
    }
    assert_eq!(selected(&all), vec!["General".to_string()], "the first category is in front");
    let text = shown(&mut u);
    assert!(text.contains("Language") && !text.contains("Highlight layers on hover"), "General has its own settings only");

    act(&mut u, Role::Tab, "Editing", Action::Click);
    assert_eq!(selected(&nodes(&mut u)), vec!["Editing".to_string()]);
    let text = shown(&mut u);
    assert!(text.contains("Highlight layers on hover") && !text.contains("Language"), "Editing has its own");

    // The Privacy section no longer waits below a screenful of other settings.
    act(&mut u, Role::Tab, "Privacy", Action::Click);
    assert!(shown(&mut u).contains("cdn.jsdelivr.net"), "its list of hosts shows at once");
}

#[test]
fn the_tabs_take_the_place_of_a_title_and_the_window_keeps_its_name() {
    let mut u = open();
    let all = nodes(&mut u);
    assert!(all.iter().any(|n| n.role() == Role::Window && n.label() == Some("Preferences")), "the window is named for assistive technology");
    assert!(all.iter().any(|n| n.role() == Role::Tab), "and the tabs sit in its title bar");
    // The close button says which window it closes, and closes it.
    act(&mut u, Role::Button, "Close Preferences", Action::Click);
    assert!(!u.app.ui.preferences);
}

#[test]
fn the_arrow_keys_step_from_tab_to_tab_and_select_it() {
    let mut u = open();
    act(&mut u, Role::Tab, "General", Action::Focus);
    key(&mut u, Key::ArrowRight);
    assert_eq!(selected(&nodes(&mut u)), vec!["Editing".to_string()]);
    assert_eq!(u.app.ui.preferences_tab, PrefsTab::Editing);
    key(&mut u, Key::ArrowLeft);
    assert_eq!(u.app.ui.preferences_tab, PrefsTab::General);
    key(&mut u, Key::ArrowLeft);
    assert_eq!(u.app.ui.preferences_tab, PrefsTab::General, "the first tab is the end of the row");
}
