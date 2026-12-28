//! The Preferences window's layout (RSB-65): one size whatever the category holds, inside any
//! screen, each category scrolling on its own, the categories as a menu when the window is narrow,
//! and the keyboard on the heading of a category that was picked.

use egui::accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use egui::{Event, Key, Modifiers, Pos2, Rect, pos2, vec2};
use reissbrett_engine::Session;

use crate::dialogs::PrefsTab;
use crate::layers_drag_tests::Ui;

fn open(screen: egui::Vec2) -> Ui {
    let mut u = Ui::new(Session::new());
    u.screen = screen;
    u.ctx.enable_accesskit();
    u.app.ui.preferences = true;
    settle(&mut u);
    u
}

fn settle(u: &mut Ui) {
    for _ in 0..4 {
        u.frame(vec![]);
    }
}

fn tree(u: &mut Ui) -> (Vec<(NodeId, Node)>, NodeId) {
    let update = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
    (update.nodes, update.focus)
}

fn find(u: &mut Ui, role: Role, label: &str) -> Option<(NodeId, Node)> {
    tree(u).0.into_iter().find(|(_, n)| n.role() == role && n.label() == Some(label))
}

fn bounds(u: &mut Ui, role: Role, label: &str) -> Rect {
    let (_, node) = find(u, role, label).unwrap_or_else(|| panic!("no {role:?} named {label:?}"));
    let b = node.bounds().expect("bounds");
    Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32))
}

fn click(u: &mut Ui, role: Role, label: &str) {
    let (target, _) = find(u, role, label).unwrap_or_else(|| panic!("no {role:?} named {label:?}"));
    u.frame(vec![Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: target, data: None })]);
    settle(u);
}

/// What has the keyboard: its role and name.
fn focused(u: &mut Ui) -> (Role, String) {
    let (nodes, focus) = tree(u);
    let node = nodes.into_iter().find(|(id, _)| *id == focus).map(|(_, n)| n).expect("the focused node");
    (node.role(), node.label().unwrap_or_default().to_string())
}

fn key(u: &mut Ui, key: Key) {
    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    u.frame(vec![event(true), event(false)]);
    settle(u);
}

fn window(u: &mut Ui) -> Rect {
    bounds(u, Role::Window, "Preferences")
}

#[test]
fn the_window_keeps_its_size_and_place_whatever_the_category_holds() {
    for screen in [vec2(1440.0, 900.0), vec2(800.0, 500.0), vec2(500.0, 680.0), vec2(1920.0, 1080.0)] {
        let mut u = open(screen);
        let first = window(&mut u);
        let want = crate::dialogs::preferences_size(screen);
        assert!((first.size() - want).length() < 2.0, "{screen:?}: {first:?}, want {want:?}");
        assert!(Rect::from_min_size(Pos2::ZERO, screen).contains_rect(first), "{screen:?}: {first:?} runs off");
        for tab in PrefsTab::ALL {
            u.app.ui.preferences_tab = tab;
            settle(&mut u);
            assert_eq!(window(&mut u), first, "{screen:?}: {tab:?} moved or resized the window");
        }
        // The close button stays in the header of every category.
        assert!(first.contains_rect(bounds(&mut u, Role::Button, "Close Preferences")), "{screen:?}");
    }
}

#[test]
fn a_picked_category_gets_the_keyboard_on_its_heading() {
    let mut u = open(vec2(1440.0, 900.0));
    click(&mut u, Role::Tab, "Appearance");
    assert_eq!(focused(&mut u), (Role::Heading, "Calm, clear, your style".to_string()));
    click(&mut u, Role::Tab, "AI agents");
    assert_eq!(focused(&mut u), (Role::Heading, "AI agents at work".to_string()));
}

#[test]
fn each_category_keeps_its_own_scroll_position() {
    let mut u = open(vec2(1100.0, 520.0));
    click(&mut u, Role::Tab, "Editing");
    let row = "Keep tool selected after use";
    let top = bounds(&mut u, Role::CheckBox, row).min.y;
    let at = window(&mut u).center();
    u.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..6 {
        u.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(0.0, -60.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]);
    }
    for _ in 0..30 {
        u.frame(vec![]);
    }
    let scrolled = bounds(&mut u, Role::CheckBox, row).min.y;
    assert!(scrolled < top - 50.0, "the page scrolls under its header: {top} -> {scrolled}");
    // The header did not move with it.
    assert!(window(&mut u).contains_rect(bounds(&mut u, Role::Button, "Close Preferences")));
    u.app.ui.preferences_tab = PrefsTab::Appearance;
    settle(&mut u);
    u.app.ui.preferences_tab = PrefsTab::Editing;
    settle(&mut u);
    assert_eq!(bounds(&mut u, Role::CheckBox, row).min.y, scrolled, "back where it was left");
}

#[test]
fn a_narrow_window_offers_the_categories_in_a_menu() {
    let mut u = open(vec2(500.0, 680.0));
    assert!(find(&mut u, Role::Tab, "Appearance").is_none(), "no column of categories");
    let menu = bounds(&mut u, Role::ComboBox, "Category");
    assert!(window(&mut u).contains_rect(menu), "{menu:?}");
    click(&mut u, Role::ComboBox, "Category");
    for tab in PrefsTab::ALL {
        assert!(find(&mut u, Role::MenuItemCheckBox, tab.label()).is_some(), "{} is in the menu", tab.label());
    }
    click(&mut u, Role::MenuItemCheckBox, "Appearance");
    assert_eq!(u.app.ui.preferences_tab, PrefsTab::Appearance);
    assert_eq!(focused(&mut u), (Role::Heading, "Calm, clear, your style".to_string()));
    // Escape closes the window.
    key(&mut u, Key::Escape);
    assert!(!u.app.ui.preferences);
}

#[test]
fn a_setting_row_is_one_check_box_for_pointer_and_keyboard() {
    let mut u = open(vec2(1440.0, 900.0));
    u.app.ui.preferences_tab = PrefsTab::Editing;
    settle(&mut u);
    let label = "Keep tool selected after use";
    let (_, row) = find(&mut u, Role::CheckBox, label).expect("the row is a check box");
    assert!(row.description().is_some_and(|d| d.contains("same tool")), "and says what it does");
    assert!(!u.app.session.prefs.keep_tool);
    // The label's end of the row toggles it, not only the box at the other end.
    let r = bounds(&mut u, Role::CheckBox, label);
    let at = pos2(r.min.x + 20.0, r.center().y);
    for pressed in [true, false] {
        u.frame(vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]);
    }
    settle(&mut u);
    assert!(u.app.session.prefs.keep_tool);
    let (target, _) = find(&mut u, Role::CheckBox, label).expect("the row");
    u.frame(vec![Event::AccessKitActionRequest(ActionRequest { action: Action::Focus, target_tree: TreeId::ROOT, target_node: target, data: None })]);
    settle(&mut u);
    key(&mut u, Key::Space);
    assert!(!u.app.session.prefs.keep_tool);
}

#[test]
fn a_click_in_the_window_does_not_reach_the_canvas_behind_it() {
    let mut s = Session::new();
    s.execute("file.new", &serde_json::json!({})).expect("a file");
    let id = s.execute("node.create", &serde_json::json!({"type": "rectangle", "x": 0, "y": 0, "width": 100, "height": 100})).expect("a layer");
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.app.run("select.set", serde_json::json!({"ids": [id["id"]]}));
    u.app.ui.preferences = true;
    settle(&mut u);
    let selected = u.app.session.selection();
    assert!(!selected.is_empty());
    let w = window(&mut u);
    // An empty corner of the page.
    let at = pos2(w.max.x - 40.0, w.max.y - 8.0);
    for pressed in [true, false] {
        u.frame(vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]);
    }
    settle(&mut u);
    assert_eq!(u.app.session.selection(), selected, "the canvas under the window was not clicked");
    assert!(u.app.ui.preferences);
}

#[test]
fn nothing_in_a_category_runs_past_the_smallest_window() {
    let mut u = open(vec2(420.0, 600.0));
    for tab in PrefsTab::ALL {
        u.app.ui.preferences_tab = tab;
        settle(&mut u);
        let inside = window(&mut u);
        let (nodes, _) = tree(&mut u);
        let mut next: Vec<NodeId> = nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Window && n.label() == Some("Preferences"))
            .flat_map(|(_, n)| n.children().to_vec())
            .collect();
        assert!(!next.is_empty(), "{tab:?}: the window's controls");
        // The editor's own buttons for the side panels are not on top of it.
        assert!(!nodes.iter().any(|(_, n)| n.role() == Role::Button && n.label() == Some("Layers")), "{tab:?}");
        while let Some(id) = next.pop() {
            let Some((_, node)) = nodes.iter().find(|(other, _)| *other == id) else { continue };
            next.extend_from_slice(node.children());
            if let Some(b) = node.bounds() {
                assert!(b.x0 as f32 >= inside.min.x - 0.5 && b.x1 as f32 <= inside.max.x + 0.5, "{tab:?}: {node:?} runs past {inside:?}");
            }
        }
    }
}

#[test]
fn categories_do_not_share_check_box_ids() {
    let mut u = open(vec2(1440.0, 900.0));
    let mut seen: Vec<NodeId> = Vec::new();
    for tab in PrefsTab::ALL {
        u.app.ui.preferences_tab = tab;
        settle(&mut u);
        let here: Vec<NodeId> = tree(&mut u).0.into_iter().filter(|(_, n)| n.role() == Role::CheckBox).map(|(id, _)| id).collect();
        assert!(here.iter().all(|id| !seen.contains(id)), "{tab:?} reuses an id");
        seen.extend(here);
    }
}
