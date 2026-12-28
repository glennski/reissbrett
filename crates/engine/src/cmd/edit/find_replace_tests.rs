//! `edit.findReplace` as the Find and replace window runs it: a results list, replacing only picked
//! results, every page, a layer type, and layers that changed since the search.

use reissbrett_doc::NodeId;
use serde_json::{Value, json};

use crate::Session;
use crate::params::id_of;

fn ex(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"))
}

fn text(s: &mut Session, t: &str, y: f64) -> NodeId {
    id_of(&ex(s, "text.create", json!({"text": t, "x": 0, "y": y}))["id"]).unwrap()
}

fn chars(s: &Session, i: NodeId) -> String {
    s.doc().unwrap().node(i).unwrap().kind.text().unwrap().characters.clone()
}

#[test]
fn results_list_each_match_and_only_picked_ones_are_replaced_in_one_undo_step() {
    let mut s = Session::new();
    let ids: Vec<NodeId> = (0..3).map(|k| text(&mut s, &format!("cat {k}"), f64::from(k) * 40.0)).collect();
    let r = ex(&mut s, "edit.findReplace", json!({"find": "cat", "select": false}));
    let results = r["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|e| e["field"] == "text" && e["text"].as_str().unwrap().contains("cat") && e["pageName"].is_string()));
    ex(&mut s, "edit.findReplace", json!({"find": "cat", "replace": "dog", "picked": [ids[1]]}));
    assert_eq!(ids.iter().map(|i| chars(&s, *i)).collect::<Vec<_>>(), ["cat 0", "dog 1", "cat 2"]);
    assert_eq!(s.ds().unwrap().selection, [ids[1]], "the replaced result is selected");
    s.undo().unwrap();
    assert!(ids.iter().all(|i| chars(&s, *i).starts_with("cat")));
}

#[test]
fn a_search_alone_is_no_undo_step() {
    let mut s = Session::new();
    let t = text(&mut s, "cat", 0.0);
    ex(&mut s, "edit.findReplace", json!({"find": "cat", "layerNames": true}));
    s.undo().unwrap();
    assert!(s.doc().unwrap().node(t).is_none(), "undo takes back the new layer, not the search");
}

/// A layer deleted or rewritten between search and replace is no longer a result: nothing changes,
/// and no other layer is taken in its place, even one with the same name.
#[test]
fn picked_layers_that_are_no_longer_results_refuse_the_replace() {
    let mut s = Session::new();
    let (a, b, c) = (text(&mut s, "cat", 0.0), text(&mut s, "cat", 40.0), text(&mut s, "cat", 80.0));
    ex(&mut s, "edit.findReplace", json!({"find": "cat"}));
    ex(&mut s, "edit.delete", json!({"ids": [b]}));
    ex(&mut s, "text.set", json!({"id": c, "characters": "dog"}));
    for picked in [json!([a, b]), json!([a, c]), json!([999_999]), json!("x")] {
        assert!(s.execute("edit.findReplace", &json!({"find": "cat", "replace": "cow", "picked": picked})).is_err(), "{picked}");
        assert_eq!((chars(&s, a), chars(&s, c)), ("cat".into(), "dog".into()), "{picked} changes nothing");
    }
}

#[test]
fn every_page_is_searched_and_replaced_in_one_undo_step() {
    let mut s = Session::new();
    let a = text(&mut s, "cat", 0.0);
    ex(&mut s, "page.add", json!({"name": "Two"}));
    let b = text(&mut s, "a cat", 0.0);
    ex(&mut s, "edit.findReplace", json!({"find": "cat", "replace": "dog"}));
    assert_eq!((chars(&s, a), chars(&s, b)), ("cat".into(), "a dog".into()), "the current page only by default");
    s.undo().unwrap();
    let r = ex(&mut s, "edit.findReplace", json!({"find": "cat", "replace": "dog", "scope": "all"}));
    assert_eq!(r["matches"], json!([a, b]));
    assert_eq!(r["results"][1]["pageName"], "Two");
    assert_eq!((chars(&s, a), chars(&s, b)), ("dog".into(), "a dog".into()));
    assert_eq!(s.ds().unwrap().selection, [b], "only the shown page's matches are selected");
    s.undo().unwrap();
    assert_eq!((chars(&s, a), chars(&s, b)), ("cat".into(), "a cat".into()));
}

#[test]
fn the_layer_type_limits_matches_and_a_bad_filter_is_refused() {
    let mut s = Session::new();
    let t = text(&mut s, "Card", 0.0);
    let f = id_of(&ex(&mut s, "frame.create", json!({"x": 0, "y": 80, "width": 50, "height": 50, "name": "Card"}))["id"]).unwrap();
    for (kind, want) in [("", vec![t, f]), ("all", vec![t, f]), ("frame", vec![f]), ("text", vec![t]), ("instance", vec![])] {
        let r = ex(&mut s, "edit.findReplace", json!({"find": "card", "layerNames": true, "type": kind}));
        assert_eq!(r["matches"], json!(want), "{kind:?}");
    }
    for (key, bad) in [("type", json!("bogus")), ("type", json!(["frame"])), ("scope", json!("bogus")), ("scope", json!(["all"]))] {
        let mut p = json!({"find": "card", "replace": "x", "layerNames": true});
        p[key] = bad.clone();
        assert!(s.execute("edit.findReplace", &p).is_err(), "{key} {bad}");
        assert_eq!(chars(&s, t), "Card", "{key} {bad} changes nothing");
    }
}

#[test]
fn an_excerpt_of_long_unicode_text_keeps_the_match_at_its_char_index() {
    let mut s = Session::new();
    let long = format!("{}Käfer İ\n{}", "öäü ".repeat(30), "🙂 ".repeat(30));
    text(&mut s, &long, 0.0);
    let r = ex(&mut s, "edit.findReplace", json!({"find": "käfer"}));
    let hit = &r["results"][0];
    let shown: Vec<char> = hit["text"].as_str().unwrap().chars().collect();
    assert!(shown.len() < long.chars().count() && !shown.contains(&'\n'), "one short line: {shown:?}");
    let at = hit["at"].as_u64().unwrap() as usize;
    assert_eq!(shown[at..at + 5].iter().collect::<String>(), "Käfer");
}
