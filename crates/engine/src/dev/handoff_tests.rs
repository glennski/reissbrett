//! The Dev Mode handoff: reads name their layers, tokens come with their alias chain and the value
//! in every mode, a preview leaves the document alone, and changes say what a master or a variable
//! moved. The read-only list holds only commands that read.

use serde_json::{Value, json};

use super::*;
use crate::components::tests::{copy_of, ex, idv};

fn rect(s: &mut Session, name: &str, fill: &str) -> NodeId {
    idv(&ex(s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 40, "height": 20, "props": {"name": name, "fill": fill}})))
}

/// A card component with one "Bg" rectangle and two instances of it; the first instance's "Bg" has
/// its own fill.
struct Kit {
    bg: NodeId,
    bg_own: NodeId,
    bg_plain: NodeId,
}

fn kit(s: &mut Session) -> Kit {
    let f = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 100, "height": 50, "name": "Card"})));
    let bg =
        idv(&ex(s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 100, "height": 50, "parent": f, "props": {"name": "Bg", "fill": "#eeeeee"}})));
    let card = idv(&ex(s, "component.create", json!({"ids": [f]})));
    let one = idv(&ex(s, "instance.create", json!({"component": card, "x": 300, "y": 0})));
    let two = idv(&ex(s, "instance.create", json!({"component": card, "x": 500, "y": 0})));
    let bg_own = copy_of(s, one, bg);
    let bg_plain = copy_of(s, two, bg);
    ex(s, "node.set", json!({"id": bg_own, "props": {"fill": "#00ff00"}}));
    Kit { bg, bg_own, bg_plain }
}

fn ids_of(list: &Value, path: &[&str]) -> Vec<u64> {
    list.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let mut cur = e;
                    for k in path {
                        cur = &cur[*k];
                    }
                    cur.as_u64()
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_read_only_list_holds_only_commands_that_read() {
    for id in READ_COMMANDS {
        let spec = crate::cmd::find_command(id).unwrap_or_else(|| panic!("`{id}` is on the read-only list but is no command"));
        assert!(!spec.history, "`{id}` edits the document, so it may not be on the read-only list");
    }
    assert!(read_only_refusal("node.get", &json!({})).is_none());
    for editing in ["node.set", "variable.set", "file.saveVersion", "edit.delete"] {
        assert!(read_only_refusal(editing, &json!({})).is_some(), "`{editing}` must be refused");
    }
    assert!(read_only_refusal("dev.compare", &json!({"show": true})).is_some(), "a view in the app is not a read");
    assert!(read_only_refusal("codeConnect.list", &json!({"root": "/etc"})).is_some(), "no files of the server");
}

#[test]
fn a_read_names_its_layers_and_reports_the_ones_that_are_gone() {
    let mut s = Session::new();
    let a = rect(&mut s, "A", "#ff0000");
    assert!(s.execute("dev.spec", &json!({})).is_err(), "no target: the selection is never read");
    let out = ex(&mut s, "dev.spec", json!({"ids": [a, 987_654]}));
    assert_eq!(ids_of(&out["nodes"], &["id"]), vec![a.0]);
    let gone: Vec<u64> = ids_of(&out["missing"], &["id"]);
    assert_eq!(gone, vec![987_654]);
    let target = ex(&mut s, "dev.target", json!({"ids": [a, 987_654]}));
    assert_eq!(target["status"], "missing");
}

#[test]
fn every_block_says_what_the_file_knows_about_it() {
    let mut s = Session::new();
    let a = rect(&mut s, "A", "#ff0000");
    let out = ex(&mut s, "dev.spec", json!({"ids": [a]}));
    let node = &out["nodes"][0];
    assert_eq!(node["typography"]["status"], NOT_APPLICABLE, "a rectangle has no text");
    assert_eq!(node["tokens"]["status"], MISSING, "nothing is bound: the values are literal");
    assert_eq!(node["motion"]["status"], MISSING, "no clip animates it: nothing is made up");
    assert_eq!(out["responsive"]["explicit"], false);
    assert!(out["missing"].as_array().is_some_and(|m| m.iter().any(|e| e["what"] == "responsive behaviour")));
}

#[test]
fn a_token_shows_its_alias_chain_and_its_value_in_every_mode() {
    let mut s = Session::new();
    let a = rect(&mut s, "A", "#ff0000");
    ex(&mut s, "variable.createCollection", json!({"name": "T"}));
    ex(&mut s, "variable.addMode", json!({"collection": "T", "name": "Dark"}));
    let base = ex(&mut s, "variable.create", json!({"collection": "T", "name": "base", "type": "color", "value": "#ff0000"}));
    let base = base["id"].as_str().unwrap_or_default().to_string();
    ex(&mut s, "variable.set", json!({"variable": base, "mode": "Dark", "value": "#0000ff"}));
    let brand = ex(&mut s, "variable.create", json!({"collection": "T", "name": "brand", "type": "color", "value": {"alias": base}}));
    let brand = brand["id"].as_str().unwrap_or_default().to_string();
    ex(&mut s, "variable.bind", json!({"ids": [a], "field": "fill", "variable": brand}));
    let out = ex(&mut s, "dev.spec", json!({"ids": [a]}));
    let token = &out["tokens"][&brand];
    assert_eq!(token["status"], PRESENT);
    let modes = token["modes"].as_array().cloned().unwrap_or_default();
    assert_eq!(modes.len(), 2, "one entry per mode of the collection");
    for m in &modes {
        let names: Vec<&str> = m["chain"].as_array().map(|c| c.iter().filter_map(|e| e["name"].as_str()).collect()).unwrap_or_default();
        assert_eq!(names, vec!["brand", "base"], "the chain runs from the bound variable to what it stores");
    }
    assert_ne!(modes[0]["effective"], modes[1]["effective"], "the value differs between the modes");
    assert!(out["tokens"].get(&base).is_some(), "the variable the alias leads to is listed too");
}

#[test]
fn a_preview_changes_nothing_in_the_document() {
    let mut s = Session::new();
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 100, "name": "Page"})));
    let _inner = idv(&ex(&mut s, "shape.rectangle", json!({"x": 10, "y": 10, "width": 50, "height": 20, "parent": f})));
    let undo = s.ds().unwrap().history.undo.len();
    let out = ex(&mut s, "dev.preview", json!({"id": f, "width": 120}));
    let layers = out["observed"]["layers"].as_array().cloned().unwrap_or_default();
    let frame = layers.iter().find(|l| l["id"].as_u64() == Some(f.0)).cloned().unwrap_or(Value::Null);
    assert_eq!(frame["atWidth"]["width"], 120.0);
    assert_eq!(frame["designed"]["width"], 200.0);
    assert_eq!(s.doc().unwrap().node(f).unwrap().width, 200.0, "the file keeps the designed width");
    assert_eq!(s.ds().unwrap().history.undo.len(), undo, "no history step");
    assert!(out["observed"]["kind"] == "observed", "observed behaviour is labelled as such, not as intent");
}

#[test]
fn a_changed_main_reaches_the_instances_that_follow_it_and_spares_the_ones_that_override() {
    let mut s = Session::new();
    let k = kit(&mut s);
    let base = ex(&mut s, "file.saveVersion", json!({"name": "base"}));
    let base = base["id"].as_str().unwrap_or_default().to_string();
    ex(&mut s, "node.set", json!({"id": k.bg, "props": {"fill": "#ff00ff"}}));
    let out = ex(&mut s, "dev.changes", json!({"base": base}));
    let items = out["items"].as_array().cloned().unwrap_or_default();
    let master = items
        .iter()
        .find(|i| i["kind"] == "master" && i["cause"]["layer"]["id"].as_u64() == Some(k.bg.0))
        .unwrap_or_else(|| panic!("a master item for the changed layer: {out}"));
    assert_eq!(ids_of(&master["affected"], &["layer", "id"]), vec![k.bg_plain.0], "the copy that follows the main");
    assert_eq!(ids_of(&master["keepOwnValue"], &["layer", "id"]), vec![k.bg_own.0], "the copy with its own fill keeps it");
    assert!(items.iter().any(|i| i["kind"] == "direct" && i["layer"]["id"].as_u64() == Some(k.bg.0)));
}

#[test]
fn a_changed_variable_reaches_the_layers_bound_to_it_through_an_alias() {
    let mut s = Session::new();
    let a = rect(&mut s, "A", "#ff0000");
    ex(&mut s, "variable.createCollection", json!({"name": "T"}));
    let base = ex(&mut s, "variable.create", json!({"collection": "T", "name": "base", "type": "color", "value": "#ff0000"}));
    let base = base["id"].as_str().unwrap_or_default().to_string();
    let brand = ex(&mut s, "variable.create", json!({"collection": "T", "name": "brand", "type": "color", "value": {"alias": base}}));
    let brand = brand["id"].as_str().unwrap_or_default().to_string();
    ex(&mut s, "variable.bind", json!({"ids": [a], "field": "fill", "variable": brand}));
    let saved = ex(&mut s, "file.saveVersion", json!({"name": "base"}));
    let saved = saved["id"].as_str().unwrap_or_default().to_string();
    ex(&mut s, "variable.set", json!({"variable": base, "value": "#0000ff"}));
    let out = ex(&mut s, "dev.changes", json!({"base": saved}));
    let items = out["items"].as_array().cloned().unwrap_or_default();
    let through_alias = items
        .iter()
        .find(|i| i["kind"] == "token" && i["cause"]["variable"]["id"] == brand.as_str())
        .unwrap_or_else(|| panic!("a token item for the alias: {out}"));
    assert_eq!(through_alias["cause"]["via"], "an alias it follows");
    assert_eq!(ids_of(&through_alias["affected"], &["layer", "id"]), vec![a.0]);
    let own = items.iter().find(|i| i["kind"] == "token" && i["cause"]["variable"]["id"] == base.as_str());
    assert!(own.is_some_and(|i| i["cause"]["via"] == "its own value"));
}

#[test]
fn a_version_that_does_not_exist_is_refused_not_replaced() {
    let mut s = Session::new();
    rect(&mut s, "A", "#ff0000");
    assert!(s.execute("dev.changes", &json!({"base": "no-such-version"})).is_err());
    assert!(s.execute("dev.changes", &json!({})).is_err(), "a baseline is always named");
}
