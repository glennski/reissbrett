//! The optional local listener of the read-only development profile (RSB-166): the same tools, the
//! same file and branch targeting as the server's `/mcp/dev` (RSB-165), for an agent on this
//! computer that speaks MCP over HTTP. It is off unless `reissbrett-cli mcp --dev --listen PORT` is
//! started, and it is strictly local:
//!
//! - it binds `127.0.0.1` only, never another address;
//! - it answers a request only when its `Host` is this listener's own address (a page that reaches
//!   it through a rebound name is refused) and it carries no `Origin` (a browser sends one; an agent
//!   does not);
//! - every request carries a bearer token that was made for this launch: it is written to a file
//!   only the user can read and never printed or logged, and it ends with the listener;
//! - what it serves is [`reissbrett_mcp::Profile::DevRead`]: it reads, it never changes anything.
//!
//! One request is answered at a time on the thread that runs it (the engine session is not shared),
//! and a connection that is slow to send is dropped after [`IO_TIMEOUT`].

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use reissbrett_mcp::Server;

/// The longest request head accepted, request line and headers together.
const MAX_HEAD: usize = 16 * 1024;
/// The longest body accepted.
const MAX_BODY: usize = 8 * 1024 * 1024;
/// How long a client has to send, or take, a message.
const IO_TIMEOUT: Duration = Duration::from_secs(30);
/// The one path served.
pub const PATH: &str = "/mcp";

/// The token file of the listener on `port`: `control/dev-mcp-<port>.token` in the settings folder,
/// beside the app's control token files.
pub fn token_path(port: u16) -> Option<PathBuf> {
    Some(crate::live::settings_dir()?.join("control").join(format!("dev-mcp-{port}.token")))
}

/// Listen on `127.0.0.1:port` (0: a free port) and serve `server` until the process ends.
pub fn serve(server: &mut Server, port: u16, io: &mut crate::Io) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("can't listen on 127.0.0.1:{port}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = craft_control::server::new_token().ok_or("no secure random numbers for the access token")?;
    let path = token_path(bound).ok_or("no settings folder to keep the access token in")?;
    crate::live::control_app().write_token_file(&path, &token).map_err(|e| format!("can't write the access token file: {e}"))?;
    // The file goes with the listener (an end by a signal leaves one nothing accepts any more).
    let _guard = craft_control::auth::TokenFile(path.clone(), token.clone());
    errln!(io, "reissbrett MCP development profile (read-only) on http://127.0.0.1:{bound}{PATH}");
    errln!(io, "send the token in the file {} as `Authorization: Bearer <token>`; it is not printed and changes with each start", path.display());
    for stream in listener.incoming().flatten() {
        handle_connection(server, &stream, bound, &token);
    }
    Ok(())
}

/// What a request's head says, as far as the listener looks at it.
struct Head {
    method: String,
    path: String,
    host: String,
    origin: bool,
    bearer: String,
    length: Option<usize>,
    chunked: bool,
}

/// Why a request is not served: its status and what to say.
type Refusal = (u16, &'static str);

/// Answer the one request on `stream`. `port` is the one the listener is bound to.
pub fn handle_connection(server: &mut Server, stream: &TcpStream, port: u16, token: &str) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let mut reader = BufReader::new(stream);
    let answer = match read_head(&mut reader).and_then(|head| admit(&head, port, token).map(|()| head)) {
        Ok(head) => match head.method.as_str() {
            "POST" => read_body(&mut reader, &head).map(|body| run(server, &body)),
            _ => Ok((204, Vec::new())),
        },
        Err(refusal) => Err(refusal),
    };
    let mut out = stream;
    match answer {
        Ok((status, body)) => respond(&mut out, status, "application/json", &[], &body),
        Err((status, why)) => {
            let allow: &[(&str, &str)] = if status == 405 { &[("Allow", "POST, DELETE")] } else { &[] };
            let challenge: &[(&str, &str)] = if status == 401 { &[("WWW-Authenticate", "Bearer")] } else { &[] };
            let extra: Vec<(&str, &str)> = allow.iter().chain(challenge).copied().collect();
            respond(&mut out, status, "text/plain; charset=utf-8", &extra, format!("{why}\n").as_bytes());
        }
    }
}

/// The message `body` carries, run on the server: `202` for a notification.
fn run(server: &mut Server, body: &[u8]) -> (u16, Vec<u8>) {
    match server.handle_line(&String::from_utf8_lossy(body)) {
        Some(reply) => (200, reply.into_bytes()),
        None => (202, Vec::new()),
    }
}

fn read_head(reader: &mut BufReader<&TcpStream>) -> Result<Head, Refusal> {
    let mut budget = MAX_HEAD;
    let mut lines: Vec<String> = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = (&mut *reader).take(budget as u64 + 1).read_until(b'\n', &mut line).map_err(|_| (408, "the request did not arrive in time"))?;
        if n == 0 {
            return Err((400, "the connection closed before the request was complete"));
        }
        if n > budget || line.last() != Some(&b'\n') {
            return Err((431, "the request head is too large"));
        }
        budget -= n;
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            if lines.is_empty() {
                return Err((400, "no request"));
            }
            break;
        }
        lines.push(text.to_string());
    }
    let mut first = lines.first().map(String::as_str).unwrap_or_default().split_whitespace();
    let (Some(method), Some(target)) = (first.next(), first.next()) else { return Err((400, "no request line")) };
    let mut head = Head {
        method: method.to_string(),
        path: target.split('?').next().unwrap_or_default().to_string(),
        host: String::new(),
        origin: false,
        bearer: String::new(),
        length: None,
        chunked: false,
    };
    for line in lines.iter().skip(1) {
        let Some((name, value)) = line.split_once(':') else { return Err((400, "a header has no name")) };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "host" => head.host = value.to_ascii_lowercase(),
            "origin" => head.origin = true,
            "authorization" => {
                if let Some((scheme, token)) = value.split_once(' ')
                    && scheme.eq_ignore_ascii_case("bearer")
                {
                    head.bearer = token.trim().to_string();
                }
            }
            "content-length" => head.length = Some(value.parse::<usize>().map_err(|_| (400, "content-length is not a number"))?),
            "transfer-encoding" => head.chunked = true,
            _ => {}
        }
    }
    Ok(head)
}

/// Whether the request may be served: it is for this listener, from no web page, with the token.
fn admit(head: &Head, port: u16, token: &str) -> Result<(), Refusal> {
    if head.host != format!("127.0.0.1:{port}") && head.host != format!("localhost:{port}") {
        return Err((403, "this listener answers requests for 127.0.0.1 and localhost only"));
    }
    if head.origin {
        return Err((403, "this endpoint is not for web pages"));
    }
    if head.path != PATH {
        return Err((404, "the MCP endpoint is /mcp"));
    }
    if !matches!(head.method.as_str(), "POST" | "DELETE") {
        return Err((405, "this endpoint answers POST (and DELETE to end a session)"));
    }
    if head.bearer.is_empty() || !craft_control::auth::tokens_match(&head.bearer, token) {
        return Err((401, "send the access token of this launch as a bearer token"));
    }
    Ok(())
}

fn read_body(reader: &mut BufReader<&TcpStream>, head: &Head) -> Result<Vec<u8>, Refusal> {
    if head.chunked {
        return Err((400, "send the body with a content-length, not chunked"));
    }
    let Some(length) = head.length else { return Err((411, "send a content-length")) };
    if length > MAX_BODY {
        return Err((413, "the message is too large"));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|_| (408, "the body did not arrive in time"))?;
    Ok(body)
}

fn respond(out: &mut &TcpStream, status: u16, content_type: &str, extra: &[(&str, &str)], body: &[u8]) {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        body.len()
    );
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(body);
    let _ = out.flush();
}

#[cfg(test)]
#[path = "dev_http_tests.rs"]
mod tests;
