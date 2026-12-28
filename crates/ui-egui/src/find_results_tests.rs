//! The Find and replace window's results list, driven through egui headless: stepping selects each
//! match on its page, Replace changes only the picked results in one undo step, and the window
//! works by keyboard.

use egui::{Event, Key, Modifiers};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::a11y::focused_name;
use crate::dialogs::{FindUi, replace_picked, search, step_to};
use crate::layers_drag_tests::Ui;

fn press(u: &mut Ui, key: Key, modifiers: Modifiers) {
    u.frame(vec![
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers },
        Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers },
    ]);
}

/// Tab until the control named `name` has the keyboard.
fn tab_to(u: &mut Ui, name: &str) {
    let mut seen = Vec::new();
    for _ in 0..200 {
        if focused_name(&u.ctx) == name {
            return;
        }
        press(u, Key::Tab, Modifiers::NONE);
        seen.push(focused_name(&u.ctx));
    }
    panic!("Tab never reaches {name}: {seen:?}");
}

fn ex(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"))
}

fn text(s: &mut Session, t: &str, y: i32) -> NodeId {
    NodeId(ex(s, "text.create", json!({"text": t, "x": 0, "y": y}))["id"].as_u64().unwrap())
}

fn open(s: Session, f: FindUi) -> Ui {
    let mut u = Ui::new(s);
    u.app.ui.find = Some(f);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u
}

/// Text layers reading "cat 0" to "cat {n}", the window open with their results listed.
fn cats(n: i32) -> (Ui, Vec<NodeId>) {
    let mut s = Session::new();
    let ids = (0..n).map(|k| text(&mut s, &format!("cat {k}"), k * 40)).collect();
    let mut u = open(s, FindUi::default());
    let mut f = FindUi { find: "cat".into(), ..Default::default() };
    search(&mut u.app, &mut f, false);
    u.app.ui.find = Some(f);
    u.frame(vec![]);
    (u, ids)
}

fn chars(u: &Ui, i: NodeId) -> String {
    u.app.session.doc().unwrap().node(i).unwrap().kind.text().unwrap().characters.clone()
}

fn selection(u: &Ui) -> Vec<NodeId> {
    u.app.session.ds().unwrap().selection.clone()
}

fn found(u: &Ui) -> &FindUi {
    u.app.ui.find.as_ref().unwrap()
}

#[test]
fn stepping_selects_each_match_and_replace_changes_only_the_picked_ones() {
    let (mut u, ids) = cats(3);
    let mut f = found(&u).clone();
    assert_eq!(f.results.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
    for (k, i) in ids.iter().enumerate() {
        step_to(&mut u.app, &mut f, k);
        assert_eq!(selection(&u), [*i], "step {k} selects its match alone");
    }
    f.picked = vec![ids[0], ids[2]];
    f.replace = "dog".into();
    replace_picked(&mut u.app, &mut f);
    assert_eq!(ids.iter().map(|i| chars(&u, *i)).collect::<Vec<_>>(), ["dog 0", "cat 1", "dog 2"]);
    u.app.session.undo().unwrap();
    assert!(ids.iter().all(|i| chars(&u, *i).starts_with("cat")), "one undo step restores both");
}

#[test]
fn a_result_leads_to_its_page() {
    let mut s = Session::new();
    let a = text(&mut s, "cat", 0);
    let first = s.page().unwrap();
    ex(&mut s, "page.add", json!({"name": "Two"}));
    let b = text(&mut s, "cat", 0);
    let second = s.page().unwrap();
    let mut u = open(s, FindUi::default());
    let mut f = FindUi { find: "cat".into(), all_pages: true, ..Default::default() };
    search(&mut u.app, &mut f, false);
    for (k, page, id) in [(0, first, a), (1, second, b)] {
        step_to(&mut u.app, &mut f, k);
        assert_eq!(u.app.session.page().unwrap(), page, "result {k}");
        assert_eq!(selection(&u), [id], "result {k}");
        assert_eq!(f.results.len(), 2, "a search of every page keeps its results on another page");
    }
}

#[test]
fn layers_deleted_or_rewritten_since_the_search_are_left_alone() {
    let (mut u, ids) = cats(3);
    let mut f = found(&u).clone();
    f.picked = ids.clone();
    f.replace = "dog".into();
    ex(&mut u.app.session, "edit.delete", json!({"ids": [ids[0]]}));
    ex(&mut u.app.session, "text.set", json!({"id": ids[1], "characters": "owl"}));
    replace_picked(&mut u.app, &mut f);
    assert_eq!((chars(&u, ids[1]), chars(&u, ids[2])), ("owl".into(), "dog 2".into()));
    // A row whose layer is gone refreshes the list and selects nothing else.
    f.find = "dog".into();
    search(&mut u.app, &mut f, false);
    ex(&mut u.app.session, "edit.delete", json!({"ids": [ids[2]]}));
    ex(&mut u.app.session, "select.none", json!({}));
    step_to(&mut u.app, &mut f, 0);
    assert!(selection(&u).is_empty() && f.results.is_empty(), "{:?}", f.results);
}

#[test]
fn the_window_works_by_keyboard() {
    let (mut u, ids) = cats(3);
    let row = found(&u).results[2].describe();
    tab_to(&mut u, &row);
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    assert_eq!(selection(&u), [ids[2]], "Enter steps to the result");
    assert_eq!(found(&u).current, Some(2));
    press(&mut u, Key::Tab, Modifiers::SHIFT);
    press(&mut u, Key::Space, Modifiers::NONE);
    u.frame(vec![]);
    assert_eq!(found(&u).picked, [ids[2]], "Space on the row's box picks it");
    tab_to(&mut u, "Replace");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(chars(&u, ids[2]).starts_with(" 2"), "the empty Replace field removes the match");
    assert_eq!(focused_name(&u.ctx), "Find", "Replace goes grey, so the keyboard moves to Find");
    // Next wraps from the last match to the first, Previous goes back.
    u.app.session.undo().unwrap();
    tab_to(&mut u, "Find");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    u.frame(vec![]);
    tab_to(&mut u, "Next match");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    assert_eq!(selection(&u), [ids[0]]);
    press(&mut u, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focused_name(&u.ctx), "Previous match");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    assert_eq!(selection(&u), [ids[2]]);
}

#[test]
fn enter_in_find_searches_and_the_layer_type_is_picked_by_keyboard() {
    let mut s = Session::new();
    let t = text(&mut s, "Card", 0);
    ex(&mut s, "frame.create", json!({"x": 0, "y": 80, "width": 50, "height": 50, "name": "Card"}));
    let mut u = Ui::new(s);
    crate::menus::invoke(&mut u.app, "edit.findReplace");
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(focused_name(&u.ctx), "Find", "opening the window puts the keyboard in Find");
    u.frame(vec![Event::Text("card".into())]);
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    u.frame(vec![]);
    assert_eq!(found(&u).results.len(), 2);
    assert_eq!(focused_name(&u.ctx), "Find", "the keyboard stays in the field");
    tab_to(&mut u, "Layer type");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    tab_to(&mut u, "Text");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    u.frame(vec![]);
    assert_eq!(found(&u).kind, "text");
    assert!(found(&u).scope.is_none(), "another layer type is another search");
    tab_to(&mut u, "Find");
    press(&mut u, Key::Enter, Modifiers::NONE);
    u.frame(vec![]);
    assert_eq!(found(&u).results.iter().map(|r| r.id).collect::<Vec<_>>(), [t]);
}

#[test]
fn a_search_without_matches_is_kept_and_editing_the_query_or_switching_tabs_drops_results() {
    let (mut u, ids) = cats(2);
    let f = u.app.ui.find.as_mut().unwrap();
    f.find = "nothing".into();
    let mut f = f.clone();
    search(&mut u.app, &mut f, false);
    u.app.ui.find = Some(f);
    u.frame(vec![]);
    assert!(found(&u).results.is_empty() && found(&u).scope.is_some(), "a search with no match says so");

    // "ca" still matches every layer: Replace must not act on picks made for "cat".
    let (mut u2, ids2) = cats(2);
    let mut stale = found(&u2).clone();
    stale.picked = ids2.clone();
    stale.replace = "dog".into();
    stale.find = "ca".into();
    replace_picked(&mut u2.app, &mut stale);
    assert!(ids2.iter().all(|i| chars(&u2, *i).starts_with("cat")) && stale.results.is_empty());

    // Another file uses the same layer ids.
    let (mut u3, _) = cats(2);
    let mut f = found(&u3).clone();
    f.picked = ids.clone();
    f.replace = "dog".into();
    ex(&mut u3.app.session, "file.new", json!({}));
    let other = text(&mut u3.app.session, "cat", 0);
    replace_picked(&mut u3.app, &mut f);
    step_to(&mut u3.app, &mut f, 0);
    assert_eq!(chars(&u3, other), "cat");
    u3.frame(vec![]);
    assert!(found(&u3).results.is_empty(), "the window drops them too");
}
