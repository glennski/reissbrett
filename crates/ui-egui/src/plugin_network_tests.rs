//! A plugin's network access in Manage plugins, driven headless: only the person's own input
//! allows a server and sets its token (injected input does neither), the app sends what the open
//! panel waits for by itself, and Revoke takes the access away.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use reissbrett_engine::Session;
use reissbrett_engine::live::{Event, HostOptions, LiveLink, NetReply, NetRequest, PluginResponse, Presence, SessionInfo};
use reissbrett_engine::reissbrett_collab::message::ClientMsg;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::plugins_browse_tests::{centre, click, named};

const ID: &str = "org.test.net";
const ORIGIN: &str = "https://tickets.test";

/// A network that answers each plugin request at the next poll and keeps the tokens sent.
#[derive(Default)]
struct Wire {
    tokens: Vec<String>,
    answers: Vec<Event>,
}

struct Link(Arc<Mutex<Wire>>);

impl LiveLink for Link {
    fn host(&mut self, _: u64, _: HostOptions) -> Result<SessionInfo, String> {
        Err("no".into())
    }
    fn join(&mut self, _: u64, _: &str, _: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn leave(&mut self, _: u64) {}
    fn presence(&mut self, _: u64, _: &Presence) {}
    fn send(&mut self, _: u64, _: ClientMsg) {}
    fn poll(&mut self) -> Vec<(u64, Event)> {
        std::mem::take(&mut self.0.lock().unwrap().answers).into_iter().map(|e| (0, e)).collect()
    }
    fn background(&mut self, job: u64, req: NetRequest) -> bool {
        if let NetRequest::PluginHttp(call) = req {
            let mut w = self.0.lock().unwrap();
            w.tokens.extend(call.token.map(|t| t.expose().to_string()));
            let answer = PluginResponse { status: 200, content_type: "application/json".into(), body: "[]".into() };
            w.answers.push(Event::Net { job, reply: Box::new(NetReply::PluginHttp(Ok(answer))) });
        }
        true
    }
}

/// A plugin whose first call shows a panel and asks for one address; later calls say it was answered.
fn module() -> Vec<u8> {
    let first = r#"{"title":"T","controls":[{"type":"note","label":"Waiting"}]}"#;
    let then = r#"{"title":"T","controls":[{"type":"note","label":"Answered"}]}"#;
    let request = format!(r#"{{"url":"{ORIGIN}/api/list"}}"#);
    let lit = |s: &str| s.replace('"', "\\\"");
    let wat = format!(
        r#"(module
          (import "figcraft" "ui_show" (func $ui_show (param i32 i32) (result i32)))
          (import "figcraft" "http_request" (func $get (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "{}") (data (i32.const 1000) "{}") (data (i32.const 2000) "{}")
          (func (export "figcraft_run") (param i32) (result i32)
            (i32.store (i32.const 4000) (i32.add (i32.load (i32.const 4000)) (i32.const 1)))
            (if (i32.eq (i32.load (i32.const 4000)) (i32.const 1))
              (then
                (drop (call $ui_show (i32.const 0) (i32.const {})))
                (drop (call $get (i32.const 1000) (i32.const {}))))
              (else (drop (call $ui_show (i32.const 2000) (i32.const {})))))
            (i32.const 0)))"#,
        lit(first),
        lit(&request),
        lit(then),
        first.len(),
        request.len(),
        then.len(),
    );
    wat::parse_str(&wat).unwrap()
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

fn press(u: &mut Ui, label: &str) {
    let found = named(u, label);
    assert_eq!(found.len(), 1, "one control named {label:?}");
    click(u, centre(&found[0]));
}

/// Type `text` into the field named `label` and press Enter.
fn enter(u: &mut Ui, label: &str, text: &str) {
    press(u, label);
    u.frame(vec![]);
    u.frame(vec![egui::Event::Text(text.into())]);
    u.frame(vec![key(egui::Key::Enter)]);
    u.frame(vec![]);
}

#[test]
fn a_server_is_allowed_given_a_token_used_and_revoked() {
    let wire = Arc::new(Mutex::new(Wire::default()));
    let mut s = Session::new();
    s.live.install(Box::new(Link(wire.clone())));
    let manifest = json!({"id": ID, "name": "Net", "main": "n.wasm", "api": 8, "permissions": {"network": {"reason": "Lists tickets"}}});
    let wasm = base64::engine::general_purpose::STANDARD.encode(module());
    s.execute("plugin.import", &json!({"manifest": manifest, "wasm": wasm})).unwrap();
    let mut u = Ui::new(s);
    u.app.ui.plugins_window = true;
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    assert!(u.app.session.prefs.plugin_origins.is_empty());
    // Events injected through the control channel neither type the address nor press Allow.
    u.app.control_synthetic = true;
    enter(&mut u, "Server address (https://host)", ORIGIN);
    press(&mut u, "Allow");
    u.app.control_synthetic = false;
    u.frame(vec![]);
    assert!(u.app.session.prefs.plugin_origins.is_empty() && u.app.ui.plugins_manage.origins.values().all(String::is_empty));
    // The person types it; Enter alone allows nothing.
    enter(&mut u, "Server address (https://host)", ORIGIN);
    assert!(u.app.session.prefs.plugin_origins.is_empty());
    // An injected click on Allow does nothing with the address they typed either.
    u.app.control_synthetic = true;
    press(&mut u, "Allow");
    u.app.control_synthetic = false;
    u.frame(vec![]);
    assert!(u.app.session.prefs.plugin_origins.is_empty());
    press(&mut u, "Allow");
    u.frame(vec![]);
    assert!(u.app.session.prefs.plugin_origins.get(ID).is_some_and(|o| o.contains(ORIGIN)), "{:?}", u.app.ui.toast);
    let token = format!("Access token for {ORIGIN}");
    u.app.control_synthetic = true;
    enter(&mut u, &token, "agents-own");
    u.app.control_synthetic = false;
    // Nothing waits in the field for the person's next click or Enter to commit.
    u.frame(vec![key(egui::Key::Enter)]);
    press(&mut u, "Allow");
    u.frame(vec![]);
    assert!(!u.app.session.plugin_has_token(ID, ORIGIN));
    enter(&mut u, &token, "t0ken");
    assert!(u.app.session.plugin_has_token(ID, ORIGIN));
    u.app.ui.plugins_window = false;
    u.app.run("plugin.run", json!({"id": ID}));
    for _ in 0..4 {
        u.frame(vec![]);
    }
    assert_eq!(wire.lock().unwrap().tokens, ["t0ken"], "sent once, by the app itself");
    let panel = u.app.session.plugins.panel(ID).unwrap();
    assert!(panel.requests.is_empty());
    assert!(format!("{:?}", panel.panel).contains("Answered"), "{:?}", panel.panel);
    u.app.run("plugin.close", json!({"id": ID}));
    u.app.ui.plugins_window = true;
    u.frame(vec![]);
    press(&mut u, &format!("Revoke {ORIGIN}"));
    assert!(u.app.session.prefs.plugin_origins.is_empty());
    assert!(!u.app.session.plugin_has_token(ID, ORIGIN));
}
