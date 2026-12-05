//! `.xd` files through MCP's `open_file`: the loss report comes back as `warnings`, and a corrupt or
//! oversized archive is a tool error, not a crash.

use std::error::Error;

use reissbrett_format::xd::fixtures;
use reissbrett_mcp::Server;
use serde_json::{Value, json};

fn call(s: &mut Server, tool: &str, args: Value) -> Result<Value, Box<dyn Error>> {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}).to_string();
    let reply = s.handle_line(&line).ok_or("no reply")?;
    let v: Value = serde_json::from_str(&reply)?;
    Ok(v["result"].clone())
}

fn xd_file(name: &str, bytes: &[u8]) -> Result<String, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("reissbrett-mcp-xd-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path.to_string_lossy().into_owned())
}

#[test]
fn open_file_returns_the_loss_report_of_an_xd_file() -> Result<(), Box<dyn Error>> {
    let layers = json!([{"type": "widget"}, {"type": "widget"}]);
    let path = xd_file("report.xd", &fixtures::one_board(0.0, 0.0, layers, json!({})))?;
    let mut s = Server::headless();
    let r = call(&mut s, "open_file", json!({"path": path}))?;
    assert_eq!(r["isError"], false, "{r}");
    let text = r["content"][0]["text"].as_str().unwrap_or_default();
    let out: Value = serde_json::from_str(text)?;
    let warnings = out["opened"]["warnings"].to_string();
    assert!(warnings.contains("widget"), "{warnings}");
    Ok(())
}

#[test]
fn open_file_refuses_corrupt_and_bomb_archives() -> Result<(), Box<dyn Error>> {
    for (name, bytes) in [("cut.xd", fixtures::truncated()), ("bomb.xd", fixtures::bomb(24)), ("deep.xd", fixtures::deeply_nested(1000))] {
        let path = xd_file(name, &bytes)?;
        let mut s = Server::headless();
        let r = call(&mut s, "open_file", json!({"path": path}))?;
        assert_eq!(r["isError"], true, "{name}: {r}");
    }
    Ok(())
}
