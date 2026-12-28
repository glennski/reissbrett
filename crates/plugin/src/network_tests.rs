//! The network host functions from a module's side, and the manifest that asks for them.

use serde_json::json;

use crate::{Host, Limits, Manifest, run};

#[derive(Default)]
struct Asked {
    requests: Vec<String>,
}

impl Host for Asked {
    fn call(&mut self, _: &str, _: &str) -> Result<String, String> {
        Err("no commands here".into())
    }
    fn selection(&mut self) -> String {
        "[]".into()
    }
    fn notify(&mut self, _: &str) {}
    fn http_request(&mut self, spec: &str) -> Result<(), String> {
        self.requests.push(spec.into());
        Ok(())
    }
}

#[test]
fn a_module_hands_the_host_its_request_and_hears_whether_it_was_taken() {
    // Asks for one address to be fetched and one to be opened (which this host refuses), and
    // returns the second status as its own: 1.
    let wat = r#"(module
        (import "figcraft" "http_request" (func $get (param i32 i32) (result i32)))
        (import "figcraft" "open_url" (func $open (param i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{\22url\22:\22https://a.test/x\22}")
        (func (export "figcraft_run") (param i32) (result i32)
            (drop (call $get (i32.const 0) (i32.const 26)))
            (call $open (i32.const 0) (i32.const 26))))"#;
    let wasm = wat::parse_str(wat).expect("the module");
    let mut host = Asked::default();
    let failed = run(&wasm, "{}", &Limits::default(), &mut host).expect_err("status 1");
    assert_eq!(failed.to_string(), "the plugin failed (status 1)");
    assert_eq!(host.requests, [r#"{"url":"https://a.test/x"}"#]);
}

#[test]
fn the_network_permission_needs_api_8_and_known_methods() {
    let manifest = |api: u32, network: serde_json::Value| {
        Manifest::from_value(&json!({"id": "a.b", "name": "B", "main": "b.wasm", "api": api, "permissions": {"network": network}}))
    };
    assert!(manifest(7, json!({})).is_err());
    assert_eq!(manifest(8, json!({})).map(|m| m.permissions.network.map(|n| n.methods)), Ok(Some(vec!["GET".to_string()])));
    assert!(manifest(8, json!({"methods": ["CONNECT"]})).is_err());
    assert!(manifest(8, json!({"paths": ["api"]})).is_err());
}
