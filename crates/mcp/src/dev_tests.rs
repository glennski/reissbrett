//! The read-only development profile offers no tool that changes a design, and its backend refuses
//! what is not a read whichever tool asks; every read names its file.

use serde_json::{Value, json};

use super::*;
use crate::{Profile, Server, TOOL_NAMES};

fn dev_server() -> Server {
    Server::headless().with_profile(Profile::DevRead)
}

fn rpc(s: &mut Server, method: &str, params: Value) -> Value {
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let reply = s.handle_line(&msg.to_string()).unwrap_or_default();
    serde_json::from_str(&reply).unwrap_or(Value::Null)
}

fn tool(s: &mut Server, name: &str, args: Value) -> Value {
    rpc(s, "tools/call", json!({"name": name, "arguments": args}))
}

fn text(reply: &Value) -> Value {
    let t = reply["result"]["content"][0]["text"].as_str().unwrap_or("null");
    serde_json::from_str(t).unwrap_or(Value::Null)
}

fn rectangles(s: &mut Server) -> usize {
    let doc = s.backend().call("document.inspect", json!({"depth": 3})).unwrap();
    doc.to_string().matches("\"type\":\"rectangle\"").count()
}

#[test]
fn the_dev_profile_offers_only_tools_that_read() {
    let mut s = dev_server();
    let listed = rpc(&mut s, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().cloned().unwrap_or_default();
    assert!(!tools.is_empty());
    for t in &tools {
        let name = t["name"].as_str().unwrap_or_default();
        assert!(DEV_TOOLS.contains(&name), "`{name}` isn't a tool of the profile");
        assert!(HANDOVER_TOOLS.contains(&name) || !TOOL_NAMES.contains(&name), "`{name}` is a tool of the full profile");
        assert_eq!(t["annotations"]["readOnlyHint"], true, "`{name}` isn't marked read-only");
    }
    // Every tool of the full profile is out of reach, however it is asked for.
    for name in TOOL_NAMES.iter().filter(|n| !HANDOVER_TOOLS.contains(n)) {
        let reply = tool(&mut s, name, json!({}));
        assert!(reply.get("error").is_some(), "`{name}` is callable in the development profile: {reply}");
    }
    let capabilities = rpc(&mut s, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert!(capabilities["result"]["capabilities"].get("resources").is_none());
    assert!(rpc(&mut s, "resources/list", json!({}))["result"]["resources"].as_array().is_some_and(Vec::is_empty));
}

#[test]
fn the_backend_refuses_what_is_not_a_read() {
    let mut s = dev_server();
    let before = rectangles(&mut s);
    let mut ro = ReadOnly::new(s.backend(), None);
    let make = json!({"command": "shape.rectangle", "params": {"x": 0, "y": 0, "width": 10, "height": 10}});
    assert!(ro.call("engine.execute", make).is_err(), "an editing command is refused");
    assert!(ro.call("engine.execute", json!({"command": "batch", "params": {"commands": []}})).is_err());
    assert!(ro.call("ui.pointer", json!({"x": 1, "y": 1})).is_err(), "a window is not driven");
    assert!(ro.screenshot_png().is_err());
    assert!(ro.call("engine.execute", json!({"command": "doc.list", "params": {}})).is_ok(), "a read passes");
    assert_eq!(rectangles(&mut s), before, "nothing was made");
}

#[test]
fn a_read_names_its_file_and_a_command_that_edits_is_refused() {
    let mut s = dev_server();
    let rect =
        s.backend().call("engine.execute", json!({"command": "shape.rectangle", "params": {"x": 0, "y": 0, "width": 40, "height": 20}})).unwrap();
    let id = rect["id"].as_u64().unwrap();
    let docs = text(&tool(&mut s, "dev_read", json!({"command": "doc.list"})));
    let document = docs[0]["id"].clone();
    assert!(document.is_u64(), "doc.list names the open files: {docs}");

    let unnamed = tool(&mut s, "dev_spec", json!({"ids": [id]}));
    assert_eq!(unnamed["result"]["isError"], true, "a read without a file is refused, it doesn't follow the front tab");
    assert!(unnamed["result"]["content"][0]["text"].as_str().unwrap_or_default().contains("name the file"));

    let spec = text(&tool(&mut s, "dev_spec", json!({"document": document, "ids": [id]})));
    assert_eq!(spec["nodes"][0]["layout"]["status"], "present");
    assert_eq!(spec["nodes"][0]["id"].as_u64(), Some(id));

    let edit = tool(&mut s, "dev_read", json!({"document": document, "command": "node.set", "params": {"id": id, "props": {"name": "Hacked"}}}));
    assert!(edit["error"].is_object() || edit["result"]["isError"] == true, "dev_read doesn't edit: {edit}");
    let name = s.backend().call("node.get", json!({"id": id, "depth": 0})).unwrap();
    assert_ne!(name["name"], "Hacked");

    let misspelt = tool(&mut s, "dev_spec", json!({"document": document, "ids": [id], "idz": [1]}));
    assert_eq!(misspelt["result"]["isError"], true, "an argument the tool doesn't have isn't ignored");
}

#[test]
fn a_branch_that_is_not_there_is_not_replaced_by_the_main_file() {
    let mut s = dev_server();
    let docs = text(&tool(&mut s, "dev_read", json!({"command": "doc.list"})));
    let document = docs[0]["id"].clone();
    let r = tool(&mut s, "dev_target", json!({"document": document, "ids": [1], "branch": "no-such-branch"}));
    assert_eq!(r["result"]["isError"], true);
    assert!(r["result"]["content"][0]["text"].as_str().unwrap_or_default().contains("branch"));
}

/// A screen with a text in it, made through the backend.
fn screen_in(s: &mut Server) -> u64 {
    let f = s
        .backend()
        .call("engine.execute", json!({"command": "frame.create", "params": {"x": 0, "y": 0, "width": 300, "height": 200, "name": "Home"}}))
        .unwrap();
    let id = f["id"].as_u64().unwrap();
    s.backend().call("engine.execute", json!({"command": "text.create", "params": {"text": "Hello", "x": 0, "y": 0, "parent": id}})).unwrap();
    id
}

#[test]
fn the_handover_tools_give_code_and_a_picture_in_the_dev_profile() {
    let mut s = dev_server();
    let id = screen_in(&mut s);
    let docs = text(&tool(&mut s, "dev_read", json!({"command": "doc.list"})));
    let document = docs[0]["id"].clone();
    let overview = text(&tool(&mut s, "dev_overview", json!({"document": document})));
    assert!(overview.to_string().contains("Home"), "{overview}");
    let shot = tool(&mut s, "dev_screen", json!({"document": document, "id": id, "framework": "html"}));
    let blocks = shot["result"]["content"].as_array().cloned().unwrap_or_default();
    assert!(blocks.iter().any(|b| b["type"] == "image"), "a picture comes with the code: {shot}");
    assert!(blocks.iter().any(|b| b["text"].as_str().is_some_and(|t| t.contains("\"files\""))), "{shot}");
    let by_link = tool(&mut s, "dev_screen", json!({"document": document, "id": format!("figcraft://node/{id}"), "image": false}));
    assert!(by_link["result"]["isError"] != true, "a layer link works as an id: {by_link}");
    assert!(by_link["result"]["content"].as_array().is_some_and(|c| c.iter().all(|b| b["type"] != "image")), "{by_link}");
    let unnamed = tool(&mut s, "dev_screen", json!({"id": id}));
    assert_eq!(unnamed["result"]["isError"], true, "the profile names its file in every call");
}

#[test]
fn the_full_profile_has_the_same_handover_tools() {
    let mut s = Server::headless();
    let id = screen_in(&mut s);
    let listed = rpc(&mut s, "tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
    for want in HANDOVER_TOOLS {
        assert!(names.contains(want), "{want} is offered: {names:?}");
    }
    let tokens = text(&tool(&mut s, "dev_tokens", json!({"format": "scss"})));
    assert_eq!(tokens["format"], "scss", "{tokens}");
    let out = tool(&mut s, "dev_screen", json!({"id": id, "framework": "react", "styling": "tailwind"}));
    assert!(out["result"]["isError"] != true, "{out}");
    assert!(out["result"]["content"].to_string().contains("export"), "{out}");
}

#[test]
fn dev_commands_takes_a_file_context_and_ignores_it() {
    let mut s = dev_server();
    let plain = text(&tool(&mut s, "dev_commands", json!({"filter": "dev"})));
    assert!(plain["commands"].as_array().is_some_and(|c| !c.is_empty()));
    for context in [json!({"file": "no-such-file", "filter": "dev"}), json!({"document": 999999, "filter": "dev"})] {
        assert_eq!(text(&tool(&mut s, "dev_commands", context)), plain);
    }
    assert_eq!(tool(&mut s, "dev_commands", json!({"file": 1}))["result"]["isError"], true);
    assert_eq!(tool(&mut s, "dev_commands", json!({"file": "a", "document": 1}))["result"]["isError"], true);
}

#[test]
fn a_picture_is_all_the_read_only_profile_may_render() {
    let mut s = dev_server();
    let id = screen_in(&mut s);
    let mut ro = ReadOnly::new(s.backend(), None);
    assert!(ro.render_png(&[id], 1.0).is_ok(), "a picture comes back as data");
    assert!(ro.call("ui.render", json!({"ids": [id], "path": "x.png"})).is_err(), "a file is not written");
    assert!(ro.screenshot_png().is_err(), "a window is not captured");
}
