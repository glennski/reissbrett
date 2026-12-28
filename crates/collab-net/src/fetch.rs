//! Reading a web page or picture for a board's link card ([`NetRequest::Web`]): `http` and
//! `https` only, a few seconds at most, a few redirects, and at most [`MAX_WEB_BYTES`] of body
//! (after decompression). Nothing is sent but the request itself: no cookies, no credentials.
//!
//! [`NetRequest::Web`]: reissbrett_engine::live::NetRequest::Web

use std::io::Read;
use std::time::Duration;

use reissbrett_engine::live::{MAX_PLUGIN_BODY, MAX_WEB_BYTES, PluginCall, PluginResponse, WebPage};
use ureq::ResponseExt;

/// Read `url` (see the module docs).
pub(crate) fn web(url: &str) -> Result<WebPage, String> {
    let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https")) {
        return Err("only http and https addresses have previews".into());
    }
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(5)
        .user_agent(concat!("Reissbrett/", env!("CARGO_PKG_VERSION"), " (link preview)"))
        .build()
        .new_agent();
    let mut resp = agent.get(url).call().map_err(|e| format!("couldn't reach {}: {e}", host(url)))?;
    let content_type = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let final_url = resp.get_uri().to_string();
    // The cap is on the decoded body: a small compressed answer can't grow past it.
    let mut body = Vec::new();
    resp.body_mut().with_config().reader().take(MAX_WEB_BYTES as u64).read_to_end(&mut body).map_err(|e| e.to_string())?;
    Ok(WebPage { url: final_url, content_type, body })
}

/// Send a plugin's request (the engine checked it): no redirect is followed, an error status is an
/// answer like any other, and nothing but `call`'s own token identifies anyone.
pub(crate) fn plugin(call: &PluginCall) -> Result<PluginResponse, String> {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(concat!("Reissbrett/", env!("CARGO_PKG_VERSION"), " (plugin)"))
        .build()
        .new_agent();
    let failed = || format!("couldn't reach {}", host(&call.url));
    let mut request = ureq::http::Request::builder().method(call.method.as_str()).uri(&call.url).header("Accept", "application/json");
    if let Some(token) = &call.token {
        request = request.header("Authorization", format!("Bearer {}", token.expose()));
    }
    let sent = match &call.body {
        Some(body) => agent.run(request.header("Content-Type", "application/json").body(body.as_str()).map_err(|_| failed())?),
        None => agent.run(request.body(()).map_err(|_| failed())?),
    };
    let mut resp = sent.map_err(|e| format!("{}: {e}", failed()))?;
    let status = resp.status().as_u16();
    let content_type = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let mut body = Vec::new();
    resp.body_mut().with_config().reader().take(MAX_PLUGIN_BODY as u64 + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
    if body.len() > MAX_PLUGIN_BODY {
        return Err(format!("the answer is larger than {} KB", MAX_PLUGIN_BODY / 1024));
    }
    Ok(PluginResponse { status, content_type, body: String::from_utf8_lossy(&body).into_owned() })
}

/// The host of `url`, for a message (never its path or query, which can carry tokens).
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_addresses_are_read_and_messages_name_only_the_host() {
        assert!(super::web("file:///etc/passwd").is_err());
        assert!(super::web("ftp://example.com/").is_err());
        assert_eq!(super::host("https://user:secret@example.com:8080/a?token=x"), "example.com:8080");
    }

    /// A server that answers one request with `response` and hands back what it was sent.
    fn once(response: String) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut buf).unwrap();
                assert!(n > 0, "the request ended early");
                got.extend_from_slice(&buf[..n]);
            }
            let _ = s.write_all(response.as_bytes());
            String::from_utf8_lossy(&got).into_owned()
        });
        (url, served)
    }

    fn call(url: String) -> reissbrett_engine::live::PluginCall {
        let token = Some(reissbrett_engine::account::Secret::new("t0ken"));
        reissbrett_engine::live::PluginCall { method: "GET".into(), url, body: None, token }
    }

    #[test]
    fn a_plugin_request_carries_its_token_follows_no_redirect_and_is_bounded() {
        let (url, served) = once("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\n\r\n".into());
        let reply = super::plugin(&call(format!("{url}/api/x"))).unwrap();
        assert_eq!((reply.status, reply.body.as_str()), (302, ""), "the redirect is the answer");
        let sent = served.join().unwrap();
        assert!(sent.starts_with("GET /api/x HTTP/1.1\r\n"), "{sent}");
        assert!(sent.to_lowercase().contains("authorization: bearer t0ken"), "{sent}");
        assert!(!sent.to_lowercase().contains("cookie:"), "{sent}");

        let (url, served) = once("HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\nno".into());
        let reply = super::plugin(&call(url)).unwrap();
        assert_eq!((reply.status, reply.content_type.as_str(), reply.body.as_str()), (401, "text/plain", "no"));
        served.join().unwrap();

        let big = reissbrett_engine::live::MAX_PLUGIN_BODY + 1;
        let (url, served) = once(format!("HTTP/1.1 200 OK\r\nContent-Length: {big}\r\nConnection: close\r\n\r\n{}", "x".repeat(big)));
        assert!(super::plugin(&call(url)).unwrap_err().contains("larger than"));
        let _ = served.join();
    }
}
