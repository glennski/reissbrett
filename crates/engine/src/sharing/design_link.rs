//! Design links: an address that opens one file of a server account at the place a person means:
//! the file, a branch of it, a page, some layers, a spot on the canvas, and the Inspect tab when it is
//! a handoff to a developer (`docs/server-accounts.md`, "Links to a place in a file").
//!
//! `https://host[:port]/?open=<file>&branch=<id>&page=<id>&nodes=4,9&view=<x>,<y>,<zoom>&mode=dev`
//!
//! A link names things; it grants nothing. It carries no token, code or key (a link that does is
//! refused), so a link in a chat or a ticket gives nobody access: the person opening it must be
//! signed in to an account the file is shared with, and the page sends anyone who isn't to the sign-in
//! form and back here (the query survives it). Without `branch` the link is to the main file. The
//! desktop form is the same pairs on the app's own scheme, `figcraft://open?server=wss://host/&file=…`,
//! so both are one thing to the engine. This module only builds and reads the text; opening it is
//! `link.open` (`live/link.rs`).

/// The most layers one link names.
pub const MAX_NODES: usize = 64;

/// The longest link made or taken: the server keeps the address through sign-in (it keeps 2000).
pub const MAX_LEN: usize = 1900;

/// Words in a link's query that would carry access: a link with one is refused, whatever it is for.
const SECRETS: [&str; 7] = ["token", "code", "key", "secret", "password", "ticket", "access_token"];

/// Where a design link leads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignLink {
    /// The server's web address (`https://host[:port]`); empty for a link given without one.
    pub origin: String,
    /// The account's file.
    pub file: String,
    /// A branch of the file (`None`: the main file).
    pub branch: Option<String>,
    /// A page, by its layer id.
    pub page: Option<u64>,
    /// Layers to select.
    pub nodes: Vec<u64>,
    /// A canvas position: the page coordinate at the centre, and the zoom.
    pub view: Option<[f64; 3]>,
    /// Open with the Inspect tab (a handoff).
    pub dev: bool,
}

/// An id the way servers and branches make them, and nothing a link could be bent with.
pub fn valid_token(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The web address (`https://host[:port]`) of the server whose WebSocket (or web) address is
/// `server`; `None` for anything that isn't one, or that carries a name and password.
pub fn web_origin(server: &str) -> Option<String> {
    let s = server.trim();
    let (scheme, rest) = if let Some(r) = s.strip_prefix("wss://").or_else(|| s.strip_prefix("https://")) {
        ("https", r)
    } else if let Some(r) = s.strip_prefix("ws://").or_else(|| s.strip_prefix("http://")) {
        ("http", r)
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') || authority.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(format!("{scheme}://{}", authority.to_ascii_lowercase()))
}

/// Whether `origin` is this computer: nobody else can open a link to it.
fn is_loopback(origin: &str) -> bool {
    let authority = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    host == "localhost" || host.ends_with(".localhost") || host.starts_with("127.") || host == "::1" || host == "0.0.0.0" || host == "::"
}

/// Whether `text` is a design link (so `collab.join` can hand it over): its query has `open=` (or
/// `file=` on the app's own `figcraft://open`).
pub fn looks_like(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("figcraft://open?") || t.split_once('?').is_some_and(|(_, q)| q.split(['&', '#']).any(|p| p.starts_with("open=")))
}

impl DesignLink {
    /// A link to `file` of the server at `origin`, with nothing more named.
    pub fn to_file(origin: &str, file: &str) -> Self {
        Self { origin: origin.to_string(), file: file.to_string(), ..Self::default() }
    }

    /// The query of the link, `open=…&…`.
    fn query(&self) -> String {
        let mut q = format!("open={}", self.file);
        if let Some(b) = &self.branch {
            q.push_str(&format!("&branch={b}"));
        }
        if let Some(p) = self.page {
            q.push_str(&format!("&page={p}"));
        }
        if !self.nodes.is_empty() {
            let ids: Vec<String> = self.nodes.iter().map(u64::to_string).collect();
            q.push_str(&format!("&nodes={}", ids.join(",")));
        }
        if let Some([x, y, z]) = self.view {
            q.push_str(&format!("&view={x:.1},{y:.1},{z:.3}"));
        }
        if self.dev {
            q.push_str("&mode=dev");
        }
        q
    }

    /// The link for a browser: `https://host/?open=…`. Refused for a server on this computer (nobody
    /// else could open it), without a server, or when it would be too long.
    pub fn url(&self) -> Result<String, String> {
        self.check()?;
        if self.origin.is_empty() {
            return Err("no server address to put in the link".into());
        }
        if is_loopback(&self.origin) {
            return Err("this server runs on this computer: a link to it would open nowhere else (use a server others can reach)".into());
        }
        let url = format!("{}/?{}", self.origin, self.query());
        if url.len() > MAX_LEN {
            return Err("the link would be too long: name fewer layers".into());
        }
        Ok(url)
    }

    /// The link for the desktop app: `figcraft://open?server=wss://host/&file=…` (the same pairs).
    pub fn deep_link(&self) -> Result<String, String> {
        let url = self.url()?;
        let server = match self.origin.split_once("://") {
            Some(("https", rest)) => format!("wss://{rest}/"),
            Some((_, rest)) => format!("ws://{rest}/"),
            None => return Err("no server address to put in the link".into()),
        };
        Ok(format!("figcraft://open?server={server}&{}", self.query().replacen("open=", "file=", 1)))
    }

    /// Whether what the link names is well formed.
    fn check(&self) -> Result<(), String> {
        if !valid_token(&self.file) {
            return Err("the link's file isn't a file id".into());
        }
        if self.branch.as_deref().is_some_and(|b| !valid_token(b)) {
            return Err("the link's branch isn't a branch id".into());
        }
        if self.nodes.len() > MAX_NODES {
            return Err(format!("a link names at most {MAX_NODES} layers"));
        }
        if self.view.is_some_and(|v| !v.iter().all(|n| n.is_finite()) || v[2] <= 0.0) {
            return Err("the link's canvas position isn't a position".into());
        }
        Ok(())
    }

    /// Read a link: the browser form (`https://host/?open=…`), the desktop form
    /// (`figcraft://open?server=…&file=…`) or just the query (`?open=…`, what a page that was opened
    /// at the link holds). A link with a token, code or key in it is refused: it would share access
    /// that a link must not carry.
    pub fn parse(text: &str) -> Result<Self, String> {
        let t = text.trim();
        if t.len() > MAX_LEN || t.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("that isn't a link to a place in a file".into());
        }
        let (head, query) = t.split_once('?').ok_or("that isn't a link to a place in a file")?;
        let query = query.split('#').next().unwrap_or_default();
        let mut link = Self::default();
        let (mut file, mut server) = (None, None);
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = key.to_ascii_lowercase();
            if SECRETS.contains(&key.as_str()) {
                return Err(
                    "a link that carries a token, code or key isn't a design link: those give access, and a link to a place gives none".into()
                );
            }
            match key.as_str() {
                "open" | "file" => file = Some(value.to_string()),
                "server" => server = Some(value.to_string()),
                "branch" => link.branch = Some(value.to_string()).filter(|b| !b.is_empty()),
                "page" => link.page = Some(value.parse::<u64>().map_err(|_| "the link's page isn't a layer id")?),
                "nodes" => {
                    for n in value.split(',').filter(|n| !n.is_empty()) {
                        if link.nodes.len() >= MAX_NODES {
                            return Err(format!("a link names at most {MAX_NODES} layers"));
                        }
                        link.nodes.push(n.parse::<u64>().map_err(|_| "the link's layers aren't layer ids")?);
                    }
                }
                "view" => {
                    let parts: Vec<f64> = value.split(',').filter_map(|n| n.parse::<f64>().ok()).collect();
                    let &[x, y, z] = parts.as_slice() else { return Err("the link's canvas position isn't x,y,zoom".into()) };
                    link.view = Some([x, y, z]);
                }
                "mode" => link.dev = value == "dev",
                _ => {}
            }
        }
        link.file = file.ok_or("the link names no file")?;
        // The address: the page's own, or the server the desktop form names.
        link.origin = match (head.split_once("://"), server) {
            (Some(("figcraft", _)), Some(s)) => web_origin(&s).ok_or("the link's server isn't an address")?,
            (Some(("figcraft", _)), None) => return Err("the link names no server".into()),
            (Some(_), _) => web_origin(head).ok_or("the link's address isn't a web address")?,
            (None, _) => String::new(),
        };
        link.check()?;
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> DesignLink {
        DesignLink {
            origin: "https://design.example.com".into(),
            file: "f0a1".into(),
            branch: Some("b7".into()),
            page: Some(3),
            nodes: vec![12, 40],
            view: Some([120.5, -40.0, 1.5]),
            dev: true,
        }
    }

    #[test]
    fn a_link_reads_back_as_what_it_was_made_from_in_both_forms() {
        let link = full();
        assert_eq!(DesignLink::parse(&link.url().unwrap()).unwrap(), link);
        assert_eq!(DesignLink::parse(&link.deep_link().unwrap()).unwrap(), link);
        let main = DesignLink::to_file("https://design.example.com", "f0a1");
        assert_eq!(DesignLink::parse(&main.url().unwrap()).unwrap().branch, None, "no branch is the main file");
    }

    #[test]
    fn a_link_never_carries_access_and_never_points_at_this_computer() {
        for bad in [
            "https://h.example/?open=f1&token=abc",
            "https://h.example/?open=f1&code=ABCD-EFGH",
            "figcraft://open?server=wss://h.example/&file=f1&key=k",
        ] {
            assert!(DesignLink::parse(bad).is_err(), "{bad}");
        }
        for origin in ["http://localhost:8080", "http://127.0.0.1:9000", "http://[::1]:80"] {
            assert!(DesignLink::to_file(origin, "f1").url().is_err(), "{origin}");
        }
    }

    #[test]
    fn what_the_link_names_is_bounded_and_checked() {
        let mut many = full();
        many.nodes = (1..=MAX_NODES as u64 + 1).collect();
        assert!(many.url().is_err());
        assert!(DesignLink::parse("https://h.example/?open=a/../b").is_err(), "an id can't bend a path");
        assert!(DesignLink::parse("https://h.example/?open=f1&nodes=1,x").is_err());
        assert!(DesignLink::parse("https://h.example/?open=f1&view=1,2").is_err());
        assert!(DesignLink::parse("https://h.example/?nodes=1").is_err(), "a link to nothing");
    }
}
