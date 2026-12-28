//! The reference plugin end to end: the built Periscope module, imported as an author would, asks a
//! mock server through the app's own link. Needs `cargo xtask plugins` first:
//! `PERISCOPE_DIR=<target>/plugins/dist/periscope cargo nextest run -p reissbrett-collab-net --run-ignored all -E 'test(periscope)'`

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::NetLink;

const ID: &str = "org.figcraft.examples.periscope";
const TOKEN: &str = "mock-token";

/// Answer `bodies` in turn, one request each, and hand back what was sent.
fn mock(bodies: &[&'static str]) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let bodies = bodies.to_vec();
    let served = std::thread::spawn(move || {
        let mut sent = Vec::new();
        for body in bodies {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut buf).unwrap();
                assert!(n > 0, "the request ended early");
                got.extend_from_slice(&buf[..n]);
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            s.write_all(head.as_bytes()).unwrap();
            s.write_all(body.as_bytes()).unwrap();
            sent.push(String::from_utf8_lossy(&got).into_owned());
        }
        sent
    });
    (origin, served)
}

fn deliver(s: &mut Session) -> Value {
    if let Some(done) = s.start_background("plugin.network.deliver", json!({"id": ID})).unwrap() {
        return done;
    }
    let start = Instant::now();
    loop {
        s.live_poll();
        if let Some((_, done)) = s.take_background_done() {
            return done.unwrap();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the built Periscope plugin (PERISCOPE_DIR)"]
fn periscope_reads_a_mock_server_through_the_host() {
    let dir = std::env::var("PERISCOPE_DIR").unwrap();
    let (origin, served) = mock(&[
        r#"{"projects": [{"id": "p1", "key": "RSB", "name": "Board"}]}"#,
        r#"{"issues": [{"id": "1", "key": "RSB-1", "title": "Folders", "status": "Done"}]}"#,
    ]);
    let mut s = Session::new();
    s.live.install(Box::new(NetLink::new(Arc::new(|| {}))));
    let mut run = |command: &str, params: Value| s.execute(command, &params).unwrap();
    run("plugin.import", json!({"path": dir}));
    run("plugin.network.allow", json!({"id": ID, "origin": origin}));
    run("plugin.network.token", json!({"id": ID, "origin": origin, "token": TOKEN}));
    assert_eq!(run("plugin.run", json!({"id": ID}))["pending"], 1);
    assert_eq!(deliver(&mut s)["status"], 200);
    assert_eq!(s.execute("plugin.event", &json!({"id": ID, "control": "load"})).unwrap()["pending"], 1);
    assert_eq!(deliver(&mut s)["status"], 200);
    let panel = s.execute("plugin.ui", &json!({"id": ID})).unwrap().to_string();
    assert!(panel.contains("RSB-1 Folders [Done]") && !panel.contains(TOKEN), "{panel}");
    let sent = served.join().unwrap();
    assert!(sent[0].starts_with("GET /api/projects HTTP/1.1\r\n"), "{}", sent[0]);
    assert!(sent[1].starts_with("GET /api/projects/p1/issues HTTP/1.1\r\n"), "{}", sent[1]);
    assert!(sent.iter().all(|r| r.to_lowercase().contains("authorization: bearer mock-token")));
}
