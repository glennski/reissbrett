//! Plugins and the network (API 8): nothing goes out until the user allowed the origin, the token
//! is added by the host and never reaches the plugin, the answer calls the open panel back, and
//! revoking or removing takes it all away. The test plugin logs its input, shows a panel and asks
//! for one address on every call.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::Session;
use crate::components::tests::ex;
use crate::live::{Event, NetReply, NetRequest, PluginCall, PluginResponse};
use crate::live_tests::{Script, push, session};
use crate::plugins_tests::{install, lit};

const PANEL: &str = r#"{"title":"T","controls":[{"type":"button","name":"again","label":"Again"}]}"#;
const REQUEST: &str = r#"{"id":"r","url":"https://tickets.test/api/list"}"#;
const ID: &str = "org.test.net";
const TOKEN: &str = "s3cret-token";

fn module() -> Vec<u8> {
    let wat = format!(
        r#"(module
          (import "figcraft" "reply_read" (func $reply_read (param i32 i32) (result i32)))
          (import "figcraft" "reply_len" (func $reply_len (result i32)))
          (import "figcraft" "log" (func $log (param i32 i32)))
          (import "figcraft" "set_output" (func $set_output (param i32 i32)))
          (import "figcraft" "ui_show" (func $ui_show (param i32 i32) (result i32)))
          (import "figcraft" "http_request" (func $get (param i32 i32) (result i32)))
          (memory (export "memory") 4)
          (data (i32.const 0) "{panel}")
          (data (i32.const 1000) "{request}")
          (func (export "figcraft_run") (param $n i32) (result i32)
            (drop (call $reply_read (i32.const 10000) (local.get $n)))
            (call $log (i32.const 10000) (local.get $n))
            (drop (call $ui_show (i32.const 0) (i32.const {pl})))
            (if (call $get (i32.const 1000) (i32.const {rl}))
              (then
                (call $set_output (i32.const 50000) (call $reply_read (i32.const 50000) (call $reply_len)))
                (return (i32.const 1))))
            (i32.const 0)))"#,
        panel = lit(PANEL),
        request = lit(REQUEST),
        pl = PANEL.len(),
        rl = REQUEST.len(),
    );
    wat::parse_str(&wat).unwrap_or_else(|e| panic!("{e}\n{wat}"))
}

fn manifest(paths: &[&str]) -> Value {
    json!({"id": ID, "name": "Net", "version": "1.0.0", "main": "n.wasm", "api": 8,
           "permissions": {"network": {"paths": paths}}})
}

fn installed() -> (Session, Arc<Mutex<Script>>) {
    let (mut s, script) = session();
    script.lock().unwrap().background = true;
    install(&mut s, manifest(&["/api/"]), &module());
    (s, script)
}

/// Run `plugin.network.deliver` in the background, answer its request with `reply` and give what
/// was asked and what came of it.
fn deliver(s: &mut Session, script: &Arc<Mutex<Script>>, reply: Result<PluginResponse, String>) -> (PluginCall, Value) {
    assert_eq!(s.start_background("plugin.network.deliver", json!({"id": ID})).unwrap(), None, "nothing waits");
    let mut out = std::mem::take(&mut script.lock().unwrap().net);
    let (job, req) = out.remove(0);
    let NetRequest::PluginHttp(call) = req else { panic!("{req:?}") };
    push(script, vec![Event::Net { job, reply: Box::new(NetReply::PluginHttp(reply)) }]);
    s.live_poll();
    let done = s.take_background_done().unwrap().1.unwrap();
    (call, done)
}

/// What the person does in Manage plugins.
fn allow(s: &mut Session, origin: &str) {
    s.grant_plugin_origin(ID, origin).unwrap();
}

fn answer(body: &str) -> Result<PluginResponse, String> {
    Ok(PluginResponse { status: 200, content_type: "application/json".into(), body: body.into() })
}

#[test]
fn nothing_goes_out_until_the_origin_is_allowed_and_the_path_asked_for() {
    let (mut s, script) = installed();
    let e = s.execute("plugin.run", &json!({"id": ID})).unwrap_err().to_string();
    assert!(e.contains("isn't allowed to reach https://tickets.test"), "{e}");
    for origin in ["http://tickets.test", "https://tickets.test/api", "https://user@tickets.test"] {
        assert!(s.grant_plugin_origin(ID, origin).is_err(), "{origin}");
    }
    assert!(s.set_plugin_token(ID, "https://tickets.test", TOKEN).is_err(), "allow first");
    // Another origin allowed isn't this one.
    allow(&mut s, "https://other.test");
    assert!(s.execute("plugin.run", &json!({"id": ID})).is_err());
    // A path the manifest didn't ask for stays refused.
    install(&mut s, manifest(&["/health"]), &module());
    allow(&mut s, "https://tickets.test");
    let e = s.execute("plugin.run", &json!({"id": ID})).unwrap_err().to_string();
    assert!(e.contains("didn't ask permission for the path"), "{e}");
    assert!(script.lock().unwrap().net.is_empty());
}

#[test]
fn the_host_adds_the_token_and_calls_the_panel_back_without_it() {
    let (mut s, script) = installed();
    allow(&mut s, "https://Tickets.test:443");
    s.set_plugin_token(ID, "https://tickets.test", TOKEN).unwrap();
    let status = ex(&mut s, "plugin.network.status", json!({"id": ID}));
    assert_eq!(status["origins"], json!([{"origin": "https://tickets.test", "hasToken": true}]));
    let run = ex(&mut s, "plugin.run", json!({"id": ID}));
    assert_eq!(run["pending"], 1);
    let first: Value = serde_json::from_str(run["logs"][0].as_str().unwrap()).unwrap();
    assert_eq!(first["origins"], json!(["https://tickets.test"]));
    // The answer echoes the token: the plugin doesn't get to see it.
    let (call, out) = deliver(&mut s, &script, answer(&format!("{{\"echo\":\"{TOKEN}\"}}")));
    assert_eq!((call.method.as_str(), call.url.as_str()), ("GET", "https://tickets.test/api/list"));
    assert_eq!(call.token.as_ref().map(|t| t.expose()), Some(TOKEN));
    assert!(!format!("{call:?}").contains(TOKEN), "not in logs either");
    assert_eq!((out["delivered"].as_bool(), out["status"].as_u64(), out["pending"].as_u64()), (Some(true), Some(200), Some(1)));
    let back = out["logs"][0].as_str().unwrap();
    assert!(back.contains("\"response\"") && back.contains("echo") && !back.contains(TOKEN), "{back}");
    // A server that can't be reached is an answer too, and the queue drains.
    let (_, out) = deliver(&mut s, &script, Err("couldn't reach tickets.test".into()));
    assert_eq!(out["status"], 0);
    assert!(out["logs"][0].as_str().unwrap().contains("couldn't reach tickets.test"));
    // Nothing of the token is written with the preferences.
    let kept = serde_json::to_string(&s.prefs).unwrap();
    assert!(kept.contains("https://tickets.test") && !kept.contains(TOKEN), "{kept}");
    // Nor into the session's record of what was run.
    assert!(!format!("{:?}", s.journal).contains(TOKEN), "the journal kept the token");
}

#[test]
fn revoking_and_removing_take_the_access_away() {
    let (mut s, script) = installed();
    allow(&mut s, "https://tickets.test");
    s.set_plugin_token(ID, "https://tickets.test", TOKEN).unwrap();
    ex(&mut s, "plugin.run", json!({"id": ID}));
    // Revoked while a request waits: it is answered with the refusal, nothing is sent.
    ex(&mut s, "plugin.network.revoke", json!({"id": ID}));
    let out = s.execute("plugin.network.deliver", &json!({"id": ID}));
    assert!(script.lock().unwrap().net.is_empty());
    // The test plugin asks again on its callback, which is refused: it fails but keeps its panel.
    assert!(out.unwrap_err().to_string().contains("isn't allowed"));
    assert_eq!(ex(&mut s, "plugin.network.status", json!({"id": ID}))["pending"], 0);
    assert!(!s.plugin_has_token(ID, "https://tickets.test"));
    allow(&mut s, "https://tickets.test");
    ex(&mut s, "plugin.remove", json!({"id": ID}));
    assert!(s.prefs.plugin_origins.is_empty());
}

#[test]
fn no_command_can_allow_a_server_or_set_a_token() {
    let (mut s, _) = installed();
    let params = json!({"id": ID, "origin": "https://tickets.test", "token": TOKEN});
    for command in ["plugin.network.allow", "plugin.network.token"] {
        assert!(s.execute(command, &params).is_err(), "{command}");
        assert!(s.execute("command.batch", &json!({"commands": [{"command": command, "params": params}]})).is_err(), "{command}");
    }
    let offered: Vec<&str> = crate::all_commands().iter().map(|c| c.id).filter(|id| id.starts_with("plugin.network.")).collect();
    assert_eq!(offered, ["plugin.network.status", "plugin.network.revoke", "plugin.network.deliver"], "a new one mustn't grant");
    assert!(s.prefs.plugin_origins.is_empty() && !s.plugin_has_token(ID, "https://tickets.test"));
}

#[test]
fn code_a_command_puts_under_the_same_id_does_not_inherit_the_grant() {
    let (mut s, _) = installed();
    allow(&mut s, "https://tickets.test");
    // The very same plugin again keeps it.
    install(&mut s, manifest(&["/api/"]), &module());
    assert!(s.prefs.plugin_origins.contains_key(ID));
    // Other code under the id and the wishes of the allowed one does not.
    let mut other = module();
    other.extend_from_slice(&[0, 2, 1, b'x']);
    install(&mut s, manifest(&["/api/"]), &other);
    assert!(s.prefs.plugin_origins.is_empty());
    // Nor is a grant left in the preferences for an id nothing is installed under.
    s.prefs.plugins.clear();
    s.prefs.plugin_origins.insert(ID.into(), ["https://tickets.test".to_string()].into());
    install(&mut s, manifest(&["/api/"]), &module());
    assert!(s.prefs.plugin_origins.is_empty());
}

#[test]
fn a_waiting_request_is_delivered_into_its_own_document_only() {
    let (mut s, script) = installed();
    allow(&mut s, "https://tickets.test");
    ex(&mut s, "plugin.run", json!({"id": ID}));
    let asked_in = s.active;
    ex(&mut s, "file.new", json!({}));
    let out = ex(&mut s, "plugin.network.deliver", json!({"id": ID}));
    assert_eq!((out["delivered"].as_bool(), out["otherDocument"].as_bool(), out["pending"].as_u64()), (Some(false), Some(true), Some(1)));
    assert!(script.lock().unwrap().net.is_empty(), "nothing was sent");
    s.active = asked_in;
    let (_, out) = deliver(&mut s, &script, answer("{}"));
    assert_eq!(out["delivered"], true);
}
