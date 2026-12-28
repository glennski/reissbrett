//! Context entries: Markdown notes in the rail, free on a page or bound to a layer.

use crate::Session;
use crate::components::tests::{ex, idv};
use reissbrett_doc::NodeId;
use serde_json::{Value, json};

fn frame(s: &mut Session, name: &str, x: f64) -> NodeId {
    idv(&ex(s, "frame.create", json!({"x": x, "y": 0, "width": 200, "height": 100, "name": name})))
}

fn get(s: &mut Session, id: u64) -> Value {
    ex(s, "context.get", json!({"id": id}))
}

fn add(s: &mut Session, p: Value) -> u64 {
    ex(s, "context.add", p)["id"].as_u64().unwrap()
}

#[test]
fn entries_of_all_three_placements_keep_their_text_and_name() {
    let mut s = Session::new();
    let f = frame(&mut s, "Tour details", 0.0);
    let rail = add(&mut s, json!({"title": "Design principles", "markdown": "# Calm\n\n- **Few** colours"}));
    let free = add(&mut s, json!({"markdown": "Tone: *friendly*", "x": 400, "y": 50}));
    let bound = add(&mut s, json!({"markdown": "Show `price` last", "target": f}));
    let (r, c, b) = (get(&mut s, rail), get(&mut s, free), get(&mut s, bound));
    assert_eq!((r["placement"].as_str(), c["placement"].as_str(), b["placement"].as_str()), (Some("rail"), Some("canvas"), Some("layer")));
    assert_eq!(r["markdown"], "# Calm\n\n- **Few** colours");
    assert_eq!(r["name"], "Design principles");
    // Without a title the entry is named by its running number among the untitled ones.
    assert_eq!(c["name"], "Context 1");
    assert!(c["title"].is_null());
    assert_eq!(b["target"], f.0);
    assert_eq!(b["targetName"], "Tour details");
    // Renaming, editing and clearing the title; the same value is no undo step.
    ex(&mut s, "context.edit", json!({"id": free, "title": "Tonality"}));
    assert_eq!(get(&mut s, free)["name"], "Tonality");
    ex(&mut s, "context.edit", json!({"id": free, "title": ""}));
    assert_eq!(get(&mut s, free)["name"], "Context 1");
    ex(&mut s, "context.edit", json!({"id": free, "markdown": "Tone: *warm*"}));
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(get(&mut s, free)["markdown"], "Tone: *friendly*", "an edit is one undo step");
    ex(&mut s, "context.remove", json!({"id": rail}));
    assert!(s.execute("context.get", &json!({"id": rail})).is_err());
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(get(&mut s, rail)["title"], "Design principles");
}

#[test]
fn a_bound_card_follows_its_layer_and_binding_changes_keep_the_entry() {
    let mut s = Session::new();
    let f = frame(&mut s, "Hero", 0.0);
    let id = add(&mut s, json!({"title": "Note", "markdown": "keep me", "target": f, "x": 250, "y": 10}));
    let before = get(&mut s, id);
    ex(&mut s, "node.set", json!({"id": f, "props": {"x": 300}}));
    let after = get(&mut s, id);
    let dx = after["x"].as_f64().unwrap() - before["x"].as_f64().unwrap();
    assert!((dx - 300.0).abs() < 1e-6, "the card moved with its layer: {dx}");
    assert_eq!(after["y"], before["y"]);
    // Releasing keeps the card where it is, free on the page.
    ex(&mut s, "context.unbind", json!({"id": id}));
    let free = get(&mut s, id);
    assert_eq!(free["placement"], "canvas");
    assert_eq!((free["x"].clone(), free["y"].clone()), (after["x"].clone(), after["y"].clone()));
    ex(&mut s, "node.set", json!({"id": f, "props": {"x": 0}}));
    assert_eq!(get(&mut s, id)["x"], free["x"], "a free card does not follow");
    // Linking again, back to the rail and onto the canvas never touch id, title or text.
    ex(&mut s, "context.bind", json!({"id": id, "target": f}));
    assert_eq!(get(&mut s, id)["placement"], "layer");
    ex(&mut s, "context.toRail", json!({"id": id}));
    let rail = get(&mut s, id);
    assert_eq!(rail["placement"], "rail");
    assert!(rail.get("x").is_none());
    ex(&mut s, "context.place", json!({"id": id, "x": 5, "y": 6}));
    let placed = get(&mut s, id);
    assert_eq!((placed["placement"].as_str(), placed["x"].as_f64(), placed["y"].as_f64()), (Some("canvas"), Some(5.0), Some(6.0)));
    for v in [&before, &after, &free, &rail, &placed] {
        assert_eq!((&v["id"], &v["title"], &v["markdown"]), (&json!(id), &json!("Note"), &json!("keep me")));
    }
    // Binding a free card keeps it where it is drawn.
    ex(&mut s, "context.bind", json!({"id": id, "target": f}));
    let rebound = get(&mut s, id);
    assert_eq!((rebound["x"].as_f64(), rebound["y"].as_f64()), (Some(5.0), Some(6.0)));
    // Moving a bound card is in page coordinates too.
    ex(&mut s, "context.move", json!({"id": id, "x": 40, "y": 41}));
    assert_eq!(get(&mut s, id)["x"], 40.0);
    let plain = add(&mut s, json!({}));
    assert!(s.execute("context.unbind", &json!({"id": plain})).is_err(), "a rail entry has nothing to unlink");
    assert!(s.execute("context.bind", &json!({"id": id, "target": s.page().unwrap()})).is_err(), "a page is no layer");
}

#[test]
fn deleting_the_target_leaves_the_entry_in_the_rail_and_undo_binds_it_again() {
    let mut s = Session::new();
    let f = frame(&mut s, "Gone soon", 0.0);
    let id = add(&mut s, json!({"title": "Hint", "markdown": "text", "target": f}));
    ex(&mut s, "edit.delete", json!({"ids": [f]}));
    let e = get(&mut s, id);
    assert_eq!((e["placement"].as_str(), e["detached"].as_bool()), (Some("rail"), Some(true)));
    assert_eq!((&e["title"], &e["markdown"]), (&json!("Hint"), &json!("text")));
    let listed = ex(&mut s, "context.list", json!({"placement": "rail"}));
    assert!(listed["entries"].as_array().unwrap().iter().any(|v| v["id"] == id), "still listed in the rail");
    assert!(s.execute("context.show", &json!({"id": id})).is_err(), "no card to show");
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(get(&mut s, id)["placement"], "layer");
}

#[test]
fn a_layer_query_finds_document_wide_context_and_notes_on_its_ancestors() {
    let mut s = Session::new();
    let outer = frame(&mut s, "Outer", 0.0);
    let inner =
        idv(&ex(&mut s, "node.create", json!({"type": "frame", "parent": outer, "x": 10, "y": 10, "width": 50, "height": 50, "name": "Inner"})));
    let other = frame(&mut s, "Other", 500.0);
    let doc_wide = add(&mut s, json!({"title": "Principles"}));
    let on_inner = add(&mut s, json!({"target": inner}));
    let on_outer = add(&mut s, json!({"target": outer}));
    let on_other = add(&mut s, json!({"target": other}));
    let free = add(&mut s, json!({"x": 1, "y": 2}));
    let list = ex(&mut s, "context.list", json!({"node": inner}));
    let rel = |id: u64| list["entries"].as_array().unwrap().iter().find(|v| v["id"] == id).map(|v| v["relation"].clone());
    assert_eq!(rel(doc_wide), Some(json!("document")));
    assert_eq!(rel(on_inner), Some(json!("target")));
    assert_eq!(rel(on_outer), Some(json!("ancestor")));
    assert_eq!(rel(on_other), None, "another frame's note is not context for this layer");
    assert_eq!(rel(free), None, "a free card is found through its page");
    let page = s.page().unwrap();
    let on_page = ex(&mut s, "context.list", json!({"page": page}));
    let ids: Vec<u64> = on_page["entries"].as_array().unwrap().iter().map(|v| v["id"].as_u64().unwrap()).collect();
    assert!(ids.contains(&free) && ids.contains(&on_other) && !ids.contains(&doc_wide));
    // A list carries a preview; `full` and `context.get` carry the whole text.
    let long = "word ".repeat(200);
    let big = add(&mut s, json!({"markdown": long}));
    let preview = ex(&mut s, "context.list", json!({"query": "word"}));
    let row = &preview["entries"][0];
    assert_eq!(row["id"], big);
    assert!(row.get("markdown").is_none() && row["preview"].as_str().unwrap().len() < long.len());
    assert_eq!(ex(&mut s, "context.list", json!({"query": "word", "full": true}))["entries"][0]["markdown"], long.as_str());
}

#[test]
fn showing_a_card_switches_to_its_page_and_centres_it() {
    let mut s = Session::new();
    let first = s.page().unwrap();
    let id = add(&mut s, json!({"markdown": "far away", "x": 4000, "y": 3000}));
    ex(&mut s, "page.add", json!({"name": "Second"}));
    assert_ne!(s.page().unwrap(), first);
    let shown = ex(&mut s, "context.show", json!({"id": id}));
    assert_eq!(s.page().unwrap(), first);
    assert_eq!(shown["placement"], "canvas");
    let v = &s.ds().unwrap().view;
    assert_eq!((v.cx, v.cy), (4000.0, 3000.0));
    let rail = add(&mut s, json!({"markdown": "x"}));
    assert!(s.execute("context.show", &json!({"id": rail})).is_err(), "a rail entry has no card to jump to");
}

#[test]
fn bad_input_is_refused_and_leaves_the_document_alone() {
    let mut s = Session::new();
    let f = frame(&mut s, "F", 0.0);
    let before = s.doc().unwrap().clone();
    for (cmd, p) in [
        ("context.add", json!({"markdown": 5})),
        ("context.add", json!({"title": "t".repeat(500)})),
        ("context.add", json!({"target": f, "page": s.page().unwrap()})),
        ("context.add", json!({"target": 999_999})),
        ("context.add", json!({"page": f})),
        ("context.edit", json!({"id": 1, "markdown": "x"})),
        ("context.remove", json!({"id": 1})),
        ("context.list", json!({"placement": "sideways"})),
    ] {
        assert!(s.execute(cmd, &p).is_err(), "{cmd} {p} refused");
    }
    assert_eq!(*s.doc().unwrap(), before);
    let id = add(&mut s, json!({}));
    assert!(s.execute("context.edit", &json!({"id": id})).is_err(), "nothing to change");
}

#[test]
fn entries_sync_in_a_live_session_and_undo_there() {
    use crate::live::Event;
    use crate::live_tests::{push, relay, serve, session};
    use reissbrett_collab::{Client, ClientMsg, Outgoing, ServerMsg};
    let (mut s, script) = session();
    s.execute("collab.host", &json!({})).unwrap();
    let (mut server, me, welcome) = serve(s.doc().unwrap());
    push(&script, vec![welcome]);
    s.live_poll();
    assert!(s.live().syncing());
    let f = frame(&mut s, "Shared frame", 0.0);
    let id = add(&mut s, json!({"title": "Tone", "markdown": "warm", "target": f}));
    let g = frame(&mut s, "Second frame", 400.0);
    ex(&mut s, "context.bind", json!({"id": id, "target": g, "add": true}));
    s.live_sync();
    push(&script, relay(&script, &mut server, me));
    s.live_poll();
    let remote = server.document().context_entry(id).expect("the server has the entry").clone();
    assert_eq!((remote.title.as_deref(), remote.markdown.as_str()), (Some("Tone"), "warm"));
    assert_eq!(remote.placement.kind(), "layer");
    assert_eq!(remote.links, [g], "further links travel too");
    assert_eq!(id >> 32, u64::from(me), "a new entry takes its id in this client's space");
    // An edit and a placement change travel as well, and undo reverses them for everyone.
    ex(&mut s, "context.edit", json!({"id": id, "markdown": "warm, brief"}));
    ex(&mut s, "context.toRail", json!({"id": id}));
    s.live_sync();
    push(&script, relay(&script, &mut server, me));
    s.live_poll();
    let remote = server.document().context_entry(id).unwrap();
    assert_eq!((remote.markdown.as_str(), remote.placement.kind()), ("warm, brief", "rail"));
    ex(&mut s, "edit.undo", json!({}));
    s.live_sync();
    push(&script, relay(&script, &mut server, me));
    s.live_poll();
    assert_eq!(server.document().context_entry(id).unwrap().placement.kind(), "layer", "undo of the placement reached the session");
    // Someone else renames it: applied here, and not part of this client's undo history.
    let ClientMsg::Hello(h) = Client::hello("f", "", "Ada", "") else { panic!("no hello") };
    let (ada, outs) = server.join(h).unwrap();
    let Some(Outgoing::To(_, w)) = outs.into_iter().find(|o| matches!(o, Outgoing::To(_, ServerMsg::Welcome { .. }))) else { panic!("no welcome") };
    let mut other = Client::join(w).unwrap();
    let mut doc = other.document().clone();
    doc.context_entry_mut(id).unwrap().title = Some("Voice".into());
    let batch = other.edit(&doc).unwrap().unwrap();
    let undo_before = s.ds().unwrap().history.undo.len();
    let events: Vec<Event> =
        server.receive(ada, batch).into_iter().filter_map(|o| if let Outgoing::All(m) = o { Some(Event::Sync(m)) } else { None }).collect();
    push(&script, events);
    assert!(s.live_poll());
    assert_eq!(get(&mut s, id)["name"], "Voice");
    assert_eq!(s.ds().unwrap().history.undo.len(), undo_before);
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reissbrett-context-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn copies_without_context_name_what_they_drop_and_markdown_export_keeps_the_texts() {
    let mut s = Session::new();
    let f = frame(&mut s, "Tour details", 0.0);
    let rail = add(&mut s, json!({"title": "Design principles", "markdown": "# Calm\n\n- **few** colours"}));
    let bound = add(&mut s, json!({"title": "Design principles", "markdown": "same name, other text", "target": f}));
    let free = add(&mut s, json!({"markdown": "Tone: *warm*", "x": 5, "y": 6}));
    // The list a copy would drop is the same everywhere it is reported.
    let loss = ex(&mut s, "context.loss", json!({}));
    assert_eq!(loss["count"], 3);
    let fig = ex(&mut s, "file.export", json!({"format": "fig"}));
    assert_eq!(fig["contextLoss"], loss["entries"]);
    assert!(fig["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("context")), "{fig}");
    let penpot = ex(&mut s, "file.export", json!({"format": "penpot"}));
    assert_eq!(penpot["contextLoss"], loss["entries"]);
    // A document without entries reports nothing.
    let mut empty = Session::new();
    assert_eq!(ex(&mut empty, "file.export", json!({"format": "fig"}))["contextLoss"], json!([]));
    // The compatibility copy has none of them; the native copy has all of them.
    let dir = temp_dir("copy");
    let (compat, native) = (dir.join("compat.figcraft"), dir.join("native.figcraft"));
    let r = ex(&mut s, "file.saveCopy", json!({"path": compat.to_string_lossy(), "compat": true}));
    assert_eq!(r["contextLoss"], loss["entries"]);
    ex(&mut s, "file.saveCopy", json!({"path": native.to_string_lossy()}));
    let (back, _) = reissbrett_format::load_file(&compat).unwrap();
    assert!(back.context.is_empty(), "the compatibility copy carries no context");
    assert_eq!(back.node_count(), s.doc().unwrap().node_count(), "the design itself is complete");
    let (back, _) = reissbrett_format::load_file(&native).unwrap();
    assert_eq!(back.context, s.doc().unwrap().context);
    assert_eq!(s.doc().unwrap().context.len(), 3, "the open file keeps its entries");
    // Every text as its own `.md` file, as stored; two entries of one name don't overwrite each other.
    let out = dir.join("md");
    let r = ex(&mut s, "context.export", json!({"dir": out.to_string_lossy()}));
    let files = r["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    let names: std::collections::BTreeSet<&str> = files.iter().map(|f| f["file"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    for (id, text) in [(rail, "# Calm\n\n- **few** colours"), (bound, "same name, other text"), (free, "Tone: *warm*")] {
        let file = files.iter().find(|f| f["id"] == id).unwrap()["path"].as_str().unwrap().to_string();
        assert_eq!(std::fs::read_to_string(file).unwrap(), text);
    }
    let one = ex(&mut s, "context.export", json!({"ids": [free]}));
    assert_eq!(one["files"][0]["markdown"], "Tone: *warm*");
    assert!(s.execute("context.export", &json!({"ids": [9_999_999]})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn untitled_entries_are_numbered_in_order_whatever_sits_between_them() {
    let mut s = Session::new();
    let a = add(&mut s, json!({"markdown": "a"}));
    add(&mut s, json!({"title": "Named", "markdown": "n"}));
    let b = add(&mut s, json!({"markdown": "b"}));
    let c = add(&mut s, json!({"markdown": "c"}));
    let names: Vec<_> = [a, b, c].iter().map(|id| get(&mut s, *id)["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Context 1", "Context 2", "Context 3"]);
    // Deleting the first moves the others up: the number is a count, not an id.
    ex(&mut s, "context.remove", json!({"id": a}));
    assert_eq!(get(&mut s, b)["name"], "Context 1");
}

#[test]
fn a_null_title_clears_it_alone_or_with_text() {
    let mut s = Session::new();
    let id = add(&mut s, json!({"title": "Tonality", "markdown": "warm"}));
    ex(&mut s, "context.edit", json!({"id": id, "title": null}));
    let e = get(&mut s, id);
    assert!(e["title"].is_null());
    assert_eq!(e["name"], "Context 1");
    assert_eq!(e["markdown"], "warm");
    ex(&mut s, "context.edit", json!({"id": id, "title": "Back"}));
    ex(&mut s, "context.edit", json!({"id": id, "title": null, "markdown": "cool"}));
    let e = get(&mut s, id);
    assert!(e["title"].is_null());
    assert_eq!(e["markdown"], "cool");
}

#[test]
fn a_card_is_resized_in_one_undo_step_and_keeps_its_size_wherever_it_goes() {
    let mut s = Session::new();
    let f = frame(&mut s, "Hero", 0.0);
    let id = add(&mut s, json!({"markdown": "text", "x": 10, "y": 20}));
    let size = |s: &mut Session| {
        let v = get(s, id);
        (v["width"].as_f64(), v["height"].as_f64())
    };
    assert_eq!(size(&mut s), (Some(440.0), Some(198.0)), "the default");
    ex(&mut s, "context.resize", json!({"id": id, "width": 600, "height": 340}));
    assert_eq!(size(&mut s), (Some(600.0), Some(340.0)));
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(size(&mut s), (Some(440.0), Some(198.0)), "one undo step");
    ex(&mut s, "edit.redo", json!({}));
    ex(&mut s, "context.resize", json!({"id": id, "width": 1}));
    assert_eq!(size(&mut s), (Some(240.0), Some(340.0)), "kept within bounds, the height untouched");
    for (cmd, p) in [("context.bind", json!({"id": id, "target": f})), ("context.toRail", json!({"id": id})), ("context.place", json!({"id": id}))] {
        ex(&mut s, cmd, p);
    }
    assert_eq!(size(&mut s), (Some(240.0), Some(340.0)), "linking, the rail and placing keep it");
    assert_eq!(s.doc().unwrap().context.len(), 1, "no second copy");
    assert!(s.execute("context.resize", &json!({"id": id})).is_err());
    ex(&mut s, "context.toRail", json!({"id": id}));
    assert!(s.execute("context.resize", &json!({"id": id, "width": 300})).is_err(), "no card to resize");
}

/// The linked layers of entry `id`, as `context.get` reports them.
fn links(s: &mut Session, id: u64) -> Vec<NodeId> {
    get(s, id)["links"].as_array().map(|l| l.iter().map(|v| idv(&json!({"id": v["target"]}))).collect()).unwrap_or_default()
}

fn position(s: &mut Session, id: u64) -> (Option<f64>, Option<f64>) {
    let v = get(s, id);
    (v["x"].as_f64(), v["y"].as_f64())
}

#[test]
fn an_entry_links_to_several_layers_and_each_link_can_be_moved_or_removed() {
    let mut s = Session::new();
    let (a, b, c) = (frame(&mut s, "A", 0.0), frame(&mut s, "B", 400.0), frame(&mut s, "C", 800.0));
    let id = add(&mut s, json!({"title": "Rule", "x": 100, "y": 300}));
    ex(&mut s, "context.bind", json!({"id": id, "target": a, "add": true}));
    assert_eq!(position(&mut s, id), (Some(100.0), Some(300.0)), "linking does not move the card");
    ex(&mut s, "context.bind", json!({"id": id, "target": b, "add": true}));
    assert_eq!(links(&mut s, id), [a, b]);
    let undo = s.ds().unwrap().history.undo.len();
    ex(&mut s, "context.bind", json!({"id": id, "target": b, "add": true}));
    assert_eq!(s.ds().unwrap().history.undo.len(), undo, "linking the same layer again is no edit");
    // Each linked layer finds the entry once.
    for layer in [a, b] {
        let listed = ex(&mut s, "context.list", json!({"node": layer}));
        assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
        assert_eq!(listed["entries"][0]["relation"], "target");
    }
    // Moving a link's end onto another layer, and taking one link away.
    ex(&mut s, "context.bind", json!({"id": id, "target": c, "replace": b}));
    assert_eq!(links(&mut s, id), [a, c]);
    ex(&mut s, "context.unbind", json!({"id": id, "target": a}));
    assert_eq!(links(&mut s, id), [c]);
    assert_eq!(position(&mut s, id), (Some(100.0), Some(300.0)), "the card stays where it is");
    ex(&mut s, "context.unbind", json!({"id": id, "target": c}));
    assert_eq!((get(&mut s, id)["placement"].as_str(), links(&mut s, id)), (Some("canvas"), Vec::new()));
    // Wrong targets link nothing.
    let page = s.page().unwrap();
    for p in [json!({"id": id, "target": page}), json!({"id": id, "target": 987654}), json!({"id": id, "target": a, "replace": b})] {
        assert!(s.execute("context.bind", &p).is_err(), "{p}");
    }
    assert!(s.execute("context.unbind", &json!({"id": id, "target": a})).is_err());
    assert_eq!(get(&mut s, id)["placement"], "canvas");
    // Without `add`, binding replaces every link, as it did before there were several.
    ex(&mut s, "context.bind", json!({"id": id, "target": a, "add": true}));
    ex(&mut s, "context.bind", json!({"id": id, "target": b, "add": true}));
    ex(&mut s, "context.bind", json!({"id": id, "target": c}));
    assert_eq!(links(&mut s, id), [c]);
    // Taken off the canvas, it keeps its text and no link.
    ex(&mut s, "context.bind", json!({"id": id, "target": a, "add": true}));
    ex(&mut s, "context.toRail", json!({"id": id}));
    assert!(s.doc().unwrap().context_entry(id).unwrap().links.is_empty());
}

#[test]
fn deleting_the_followed_layer_hands_the_card_to_the_next_link_and_undo_restores_it() {
    let mut s = Session::new();
    let (a, b) = (frame(&mut s, "A", 0.0), frame(&mut s, "B", 400.0));
    let id = add(&mut s, json!({"markdown": "text", "target": a}));
    ex(&mut s, "context.bind", json!({"id": id, "target": b, "add": true}));
    let before = position(&mut s, id);
    ex(&mut s, "edit.delete", json!({"ids": [a]}));
    let e = get(&mut s, id);
    assert_eq!((e["placement"].as_str(), e["target"].clone(), e["missing"].clone()), (Some("layer"), json!(b), json!([a])));
    assert_eq!(position(&mut s, id), (before.0.map(|x| x + 400.0), before.1), "the same offset beside the next layer");
    // Moving the card while the first layer is gone keeps that link for the undo.
    ex(&mut s, "context.move", json!({"id": id, "x": 50, "y": 60}));
    assert_eq!(position(&mut s, id), (Some(50.0), Some(60.0)));
    ex(&mut s, "edit.undo", json!({}));
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(links(&mut s, id), [a, b]);
    assert_eq!(position(&mut s, id), before);
    // With every linked layer gone the entry reads as unlinked, and undo brings the links back.
    ex(&mut s, "edit.delete", json!({"ids": [a, b]}));
    let e = get(&mut s, id);
    assert_eq!((e["placement"].as_str(), e["detached"].as_bool(), e["links"].clone()), (Some("rail"), Some(true), json!([])));
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(links(&mut s, id), [a, b]);
}

#[test]
fn a_duplicate_of_a_linked_layer_is_not_linked_and_moving_the_layer_keeps_the_link() {
    let mut s = Session::new();
    let a = frame(&mut s, "A", 0.0);
    let id = add(&mut s, json!({"markdown": "text", "target": a}));
    ex(&mut s, "edit.duplicate", json!({"ids": [a]}));
    assert_eq!(links(&mut s, id), [a]);
    let copy = s.selection()[0];
    assert_ne!(copy, a);
    let on_copy = ex(&mut s, "context.list", json!({"node": copy}));
    assert!(on_copy["entries"].as_array().unwrap().is_empty(), "{on_copy}");
    let before = position(&mut s, id);
    ex(&mut s, "node.set", json!({"ids": [a], "props": {"x": 100}}));
    assert_eq!(position(&mut s, id), (before.0.map(|x| x + 100.0), before.1));
}

#[test]
fn a_new_card_takes_a_size_and_context_on_canvas_is_a_view_preference() {
    let mut s = Session::new();
    let id = add(&mut s, json!({"x": 0, "y": 0, "width": 560, "height": 320}));
    let e = get(&mut s, id);
    assert_eq!((e["width"].as_f64(), e["height"].as_f64()), (Some(560.0), Some(320.0)));
    let before = s.doc().unwrap().clone();
    let undo = s.ds().unwrap().history.undo.len();
    assert_eq!(ex(&mut s, "view.contextOnCanvas", json!({}))["on"], false);
    assert!(!s.ds().unwrap().view.context_cards);
    assert_eq!((s.doc().unwrap(), s.ds().unwrap().history.undo.len()), (&before, undo), "no edit of the file");
    assert_eq!(s.prefs.view.get("view.contextOnCanvas"), Some(&false), "kept between runs");
    // The entries are still there for the list, a script and an agent.
    assert_eq!(ex(&mut s, "context.list", json!({}))["entries"].as_array().unwrap().len(), 1);
    ex(&mut s, "file.new", json!({}));
    assert!(!s.ds().unwrap().view.context_cards, "files opened later start with it");
}

#[test]
fn a_design_export_holds_no_context() {
    let mut s = Session::new();
    let a = frame(&mut s, "A", 0.0);
    let svg = |s: &mut Session| ex(s, "file.export", json!({"ids": [a], "format": "svg"}));
    let before = svg(&mut s);
    let id = add(&mut s, json!({"title": "Secretive title", "markdown": "private remark", "target": a}));
    add(&mut s, json!({"markdown": "free remark", "x": 20, "y": 20}));
    ex(&mut s, "context.bind", json!({"id": id, "target": a, "add": true}));
    assert_eq!(svg(&mut s), before, "no card, connector or text in the export");
}
