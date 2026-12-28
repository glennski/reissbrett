//! What a plugin may ask of the network (API 8). The plugin never opens a connection: it hands the
//! host a request, the host checks it against the manifest and the origins the user allowed, sends
//! it itself (adding the credential, which the plugin never sees) and calls the plugin back with
//! the answer.

use serde::{Deserialize, Serialize};

/// The methods a manifest may ask for.
pub const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];
/// Longest address a plugin may ask for, in bytes.
pub const MAX_URL: usize = 4096;
/// Largest body a plugin may send, in bytes.
pub const MAX_REQUEST_BODY: usize = 256 * 1024;
/// Largest request (JSON) a plugin may hand over.
pub const MAX_REQUEST_BYTES: usize = MAX_REQUEST_BODY + 2 * MAX_URL;
const MAX_PATHS: usize = 16;
const MAX_TAG: usize = 64;

/// `permissions.network` of a manifest: what the plugin asks to do on origins the user allows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Network {
    /// Methods it may use (none given: `GET`).
    #[serde(default)]
    pub methods: Vec<String>,
    /// Path prefixes it may ask for (none given: any path of an allowed origin).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Why, shown when the user is asked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

/// One request, as a plugin hands it to the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpRequest {
    /// The plugin's own name for it, given back with the answer.
    #[serde(default)]
    pub id: String,
    #[serde(default = "get")]
    pub method: String,
    /// `https://host[:port]/path?query` (`http` only for this machine).
    pub url: String,
    /// Sent as `application/json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

fn get() -> String {
    "GET".into()
}

impl HttpRequest {
    /// Parse and check what a plugin handed over (its address is checked by [`split_url`]).
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_REQUEST_BYTES {
            return Err("the request is too large".into());
        }
        let mut r: Self = serde_json::from_str(text).map_err(|e| format!("request: {e}"))?;
        r.method = r.method.to_ascii_uppercase();
        if !METHODS.contains(&r.method.as_str()) {
            return Err(format!("the method must be one of {}", METHODS.join(", ")));
        }
        if r.id.chars().count() > MAX_TAG || r.id.chars().any(char::is_control) {
            return Err(format!("a request's `id` is at most {MAX_TAG} characters"));
        }
        if r.body.as_ref().is_some_and(|b| b.len() > MAX_REQUEST_BODY) {
            return Err(format!("a request's body is limited to {} KB", MAX_REQUEST_BODY / 1024));
        }
        split_url(&r.url)?;
        Ok(r)
    }
}

/// `url` as its origin (`scheme://host[:port]`, lower case, default port left out) and its path
/// with the query. Refused: any scheme but `https` (`http` only to this machine), a user or
/// password, a fragment, `..` or encoded separators in the path, spaces and control characters.
pub fn split_url(url: &str) -> Result<(String, String), String> {
    if url.len() > MAX_URL || url.chars().any(|c| !c.is_ascii_graphic() || c == '\\') {
        return Err("not a usable address (ASCII without spaces; encode the rest)".into());
    }
    let (scheme, rest) = url.split_once("://").ok_or("the address must start with https://")?;
    let scheme = scheme.to_ascii_lowercase();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at_checked(end).unwrap_or((rest, ""));
    let origin = origin(&scheme, authority)?;
    if path.contains('#') {
        return Err("the address must not have a fragment".into());
    }
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let bare = path.split('?').next().unwrap_or_default().to_ascii_lowercase();
    let dots = |s: &str| matches!(s.replace("%2e", ".").as_str(), "." | "..");
    if bare.contains("%2f") || bare.contains("%5c") || bare.split('/').any(dots) {
        return Err("the path must not contain `.`, `..` or encoded separators".into());
    }
    Ok((origin, path))
}

fn origin(scheme: &str, authority: &str) -> Result<String, String> {
    if authority.contains('@') {
        return Err("the address must not carry a user or password".into());
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']').ok_or("not a usable address")?;
            host.parse::<std::net::Ipv6Addr>().map_err(|_| "not a usable address")?;
            let port = if after.is_empty() { None } else { Some(after.strip_prefix(':').ok_or("not a usable address")?) };
            (format!("[{}]", host.to_ascii_lowercase()), port)
        }
        None => {
            let (host, port) = authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p)));
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
                return Err("not a usable host name".into());
            }
            (host, port)
        }
    };
    let port = port.map(|p| p.parse::<u16>().ok().filter(|p| *p != 0).ok_or("not a usable port")).transpose()?;
    let local = host == "localhost" || host == "127.0.0.1" || host == "[::1]";
    let usual = match scheme {
        "https" => 443,
        "http" if local => 80,
        "http" => return Err("only https (plain http is for this machine alone)".into()),
        _ => return Err("only https addresses".into()),
    };
    Ok(match port.filter(|p| *p != usual) {
        Some(p) => format!("{scheme}://{host}:{p}"),
        None => format!("{scheme}://{host}"),
    })
}

/// `text` as an origin a user can allow: an address with no path or query.
pub fn parse_origin(text: &str) -> Result<String, String> {
    let (origin, path) = split_url(text.trim())?;
    if path != "/" {
        return Err("give the server's address without a path (https://host or https://host:port)".into());
    }
    Ok(origin)
}

impl Network {
    pub(crate) fn check_manifest(&mut self) -> Result<(), String> {
        if self.methods.is_empty() {
            self.methods.push(get());
        }
        if let Some(m) = self.methods.iter().find(|m| !METHODS.contains(&m.as_str())) {
            return Err(format!("`permissions.network.methods`: `{}` isn't one of {}", m.chars().take(12).collect::<String>(), METHODS.join(", ")));
        }
        if self.paths.len() > MAX_PATHS || self.paths.iter().any(|p| !p.starts_with('/') || p.len() > 256 || p.contains("..")) {
            return Err(format!("`permissions.network.paths`: at most {MAX_PATHS} prefixes starting with `/`"));
        }
        self.reason = crate::manifest::clean("`permissions.network.reason`", &self.reason, 200)?;
        Ok(())
    }

    /// Whether the manifest covers `method` on `path` (with its query, as [`split_url`] gives it).
    pub fn check(&self, method: &str, path: &str) -> Result<(), String> {
        if !self.methods.iter().any(|m| m == method) {
            return Err(format!("the plugin didn't ask permission to use {method}"));
        }
        let bare = path.split('?').next().unwrap_or_default();
        let under = |p: &String| bare == p || bare.strip_prefix(p.as_str()).is_some_and(|rest| p.ends_with('/') || rest.starts_with('/'));
        if !self.paths.is_empty() && !self.paths.iter().any(under) {
            return Err(format!("the plugin didn't ask permission for the path {bare}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_normalised_and_odd_ones_refused() {
        assert_eq!(split_url("HTTPS://Example.COM:443/a?b=1"), Ok(("https://example.com".into(), "/a?b=1".into())));
        assert_eq!(split_url("http://127.0.0.1:8080"), Ok(("http://127.0.0.1:8080".into(), "/".into())));
        assert_eq!(split_url("https://[::1]:9/x"), Ok(("https://[::1]:9".into(), "/x".into())));
        for bad in [
            "http://example.com/",
            "file:///etc/passwd",
            "https://user:pw@example.com/",
            "https://example.com@evil.test/",
            "https://example.com/a/../b",
            "https://example.com/%2e%2E/b",
            "https://example.com/a%2fb",
            "https://example.com\\@evil.test/",
            "https://example.com/a b",
            "https://example.com/#frag",
            "https://exa mple.com/",
            "https:///path",
            "https://example.com:0/",
        ] {
            assert!(split_url(bad).is_err(), "{bad}");
        }
        assert!(parse_origin("https://example.com/").is_ok());
        assert!(parse_origin("https://example.com/api").is_err());
    }

    #[test]
    fn the_manifest_bounds_methods_and_paths() {
        let mut n = Network { paths: vec!["/api/".into(), "/health".into()], ..Network::default() };
        assert!(n.check_manifest().is_ok());
        assert!(n.check("GET", "/api/projects?x=1").is_ok());
        assert!(n.check("GET", "/health").is_ok());
        assert!(n.check("GET", "/healthz").is_err(), "a prefix ends at a `/`");
        assert!(n.check("GET", "/admin").is_err());
        assert!(n.check("POST", "/api/projects").is_err());
    }
}
