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

#[test]
fn an_agent_reads_the_guidelines_of_the_files_libraries() {
    let dir = std::env::temp_dir().join(format!("reissbrett-mcp-guidelines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Rules.figcraft").to_string_lossy().into_owned();
    let mut lib = Client::new();
    lib.run("context.add", json!({"title": "Voice", "markdown": "Be brief."}));
    let published = lib.run("library.publish", json!({"context": ["Voice"]}));
    lib.run("file.saveAs", json!({"path": path}));

    let mut c = Client::new();
    c.run("library.add", json!({"path": path}));
    let all = read(&mut c, "figcraft://context");
    let entry = &all["libraryEntries"][0];
    assert_eq!((entry["markdown"].as_str(), entry["library"]["id"].clone()), (Some("Be brief."), published["id"].clone()), "{all}");
    assert_eq!(all["entries"], json!([]), "nothing was copied into this file");
    let id = entry["id"].as_str().unwrap();
    assert_eq!(read(&mut c, &format!("figcraft://context/{id}"))["name"], "Voice");
    assert_eq!(c.rpc("resources/read", json!({"uri": format!("figcraft://context/{id}9")}))["error"]["code"], -32002);
    std::fs::remove_dir_all(&dir).ok();
}
