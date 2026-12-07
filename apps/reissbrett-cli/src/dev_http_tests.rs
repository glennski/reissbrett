//! The local listener of the development profile answers only a request for itself, from no web
//! page and with this launch's token, and what it serves reads and never edits.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

use reissbrett_mcp::{Profile, Server};

use super::handle_connection;

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

/// A listener that serves `requests` connections, then ends; its port.
fn listener(requests: usize) -> (u16, std::thread::JoinHandle<()>) {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut server = Server::headless().with_profile(Profile::DevRead);
        for stream in socket.incoming().flatten().take(requests) {
            handle_connection(&mut server, &stream, port, TOKEN);
        }
    });
    (port, handle)
}

fn post(host: &str, headers: &str, body: &str) -> String {
    format!("POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len())
}

fn exchange(port: u16, request: &str) -> (u16, String) {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let body = out.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    (status, body)
}

#[test]
fn a_request_without_this_launchs_token_for_this_listener_from_no_web_page_is_refused() {
    let (port, done) = listener(5);
    let host = format!("127.0.0.1:{port}");
    let auth = format!("Authorization: Bearer {TOKEN}\r\n");
    assert_eq!(exchange(port, &post(&host, "", "")).0, 401, "no token");
    assert_eq!(exchange(port, &post(&host, "Authorization: Bearer not-the-token\r\n", "")).0, 401, "another token");
    assert_eq!(exchange(port, &post("evil.example:80", &auth, "")).0, 403, "a name that is not this listener's");
    assert_eq!(exchange(port, &post(&host, &format!("{auth}Origin: https://evil.example\r\n"), "")).0, 403, "a web page");
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    assert_eq!(exchange(port, &post(&host, &auth, ping)).0, 200, "the right request is answered");
    done.join().unwrap();
}

#[test]
fn what_it_serves_is_the_read_only_profile() {
    let (port, done) = listener(2);
    let host = format!("localhost:{port}");
    let auth = format!("Authorization: Bearer {TOKEN}\r\n");
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let (status, body) = exchange(port, &post(&host, &auth, list));
    assert_eq!(status, 200);
    assert!(body.contains("dev_spec") && !body.contains("run_command") && !body.contains("create_node"), "{body}");
    let edit = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run_command","arguments":{"command":"shape.rectangle"}}}"#;
    let (_, body) = exchange(port, &post(&host, &auth, edit));
    assert!(body.contains("\"error\""), "an editing tool is not there to call: {body}");
    done.join().unwrap();
}
