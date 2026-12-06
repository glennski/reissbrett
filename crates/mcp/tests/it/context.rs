//! Context entries over MCP: a client finds them by document, page or layer and reads the same
//! Markdown text the app shows.

use serde_json::{Value, json};

use crate::common::Client;

fn read(c: &mut Client, uri: &str) -> Value {
    let r = c.rpc("resources/read", json!({"uri": uri}));
    assert!(r["error"].is_null(), "{uri}: {r}");
    serde_json::from_str(r["result"]["contents"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn an_agent_finds_context_by_document_page_and_layer() {
    let mut c = Client::new();
    let outer = c.create(json!({"type": "frame", "name": "Tour details", "width": 300, "height": 200}));
    let inner = c.create(json!({"type": "frame", "name": "Price", "width": 50, "height": 20, "parent": outer}));
    let md = "# Principles\n\n- **Calm** colours\n- see `tokens`";
    let doc_wide = c.run("context.add", json!({"title": "Design principles", "markdown": md}))["id"].clone();
    let on_outer = c.run("context.add", json!({"markdown": "Keep the CTA visible", "target": outer}))["id"].clone();
    let free = c.run("context.add", json!({"markdown": "Tone: friendly", "x": 900, "y": 10}))["id"].clone();

    // The list resource carries every entry with its whole text.
    let all = read(&mut c, "figcraft://context");
    assert_eq!(all["entries"].as_array().unwrap().len(), 3);
    let row = all["entries"].as_array().unwrap().iter().find(|e| e["id"] == doc_wide).unwrap();
    assert_eq!(row["markdown"], md, "the text an agent reads is the text that was stored");
    // One entry by id.
    assert_eq!(read(&mut c, &format!("figcraft://context/{}", on_outer))["target"], outer);
    // A layer: document-wide context and the note on an ancestor, not the free card.
    let for_layer = read(&mut c, &format!("figcraft://context/node/{inner}"));
    let ids: Vec<&Value> = for_layer["entries"].as_array().unwrap().iter().map(|e| &e["id"]).collect();
    assert!(ids.contains(&&doc_wide) && ids.contains(&&on_outer) && !ids.contains(&&free), "{for_layer}");
    let rel = for_layer["entries"].as_array().unwrap().iter().find(|e| e["id"] == on_outer).unwrap();
    assert_eq!(rel["relation"], "ancestor");
    // A page lists its cards through the command.
    let free_page = c.run("context.get", json!({"id": free}))["page"].clone();
    let page = c.run("context.list", json!({"page": free_page}));
    assert!(page["entries"].as_array().unwrap().iter().any(|e| e["id"] == free));
    // Unknown entries and layers are "not found" resources.
    for bad in ["figcraft://context/9999", "figcraft://context/x", "figcraft://context/node/9999", "figcraft://context/node/x"] {
        assert_eq!(c.rpc("resources/read", json!({"uri": bad}))["error"]["code"], -32002, "{bad}");
    }
}
