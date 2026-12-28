//! The documentation of the public interfaces, checked against what the software offers: the MCP
//! reference is generated from the servers' own `tools/list`, the HTTP reference is compared with
//! the route tables, and the request examples of the integration guide are run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use reissbrett_engine::file_access::Roots;
use reissbrett_mcp::{Profile, Server};
use serde_json::{Value, json};

use crate::accounts::Accounts;
use crate::config::Config;
use crate::oauth_tests::{PASSWORD, connect, request, serve};
use crate::test_util::{TempDir, config};

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

/// A document of the repository, with `\n` line ends on every checkout.
fn read(path: &str) -> String {
    std::fs::read_to_string(repo(path)).unwrap_or_else(|e| panic!("{path}: {e}")).replace("\r\n", "\n")
}

/// One profile's answers, in the order of the reference's columns.
struct Offer {
    name: &'static str,
    tools: Vec<Value>,
    resources: Vec<Value>,
    templates: Vec<Value>,
    prompts: Vec<Value>,
}

fn offer(name: &'static str, mut ask: impl FnMut(&str) -> Value) -> Offer {
    let mut list = |method: &str, key: &str| ask(method)["result"][key].as_array().cloned().unwrap_or_default();
    Offer {
        name,
        tools: list("tools/list", "tools"),
        resources: list("resources/list", "resources"),
        templates: list("resources/templates/list", "resourceTemplates"),
        prompts: list("prompts/list", "prompts"),
    }
}

fn local(name: &'static str, profile: Profile) -> Offer {
    let mut server = Server::headless().with_profile(profile);
    offer(name, |method| server.handle(json!({"jsonrpc": "2.0", "id": 1, "method": method})).unwrap())
}

fn offers() -> Vec<Offer> {
    let dir = TempDir::new("docs-mcp");
    let (server, _cfg) = serve(&dir);
    let addr = server.addr();
    let (tokens, _, _) = connect(addr, "mcp mcp.dev");
    let bearer = format!("Bearer {}", tokens["access_token"].as_str().unwrap());
    let remote = |name: &'static str, path: &'static str| {
        offer(name, |method| {
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": method}).to_string();
            let headers = [("Content-Type", "application/json"), ("Authorization", bearer.as_str())];
            let r = request(addr, "POST", path, &headers, body.as_bytes());
            assert_eq!(r.status, 200, "{}", r.text());
            r.json()
        })
    };
    vec![local("Local", Profile::Full), local("Local dev", Profile::DevRead), remote("Remote", "/mcp"), remote("Remote dev", "/mcp/dev")]
}

fn cell(text: &str) -> String {
    text.replace('\n', " ").replace('|', "\\|")
}

/// What a schema accepts, in words.
fn kind(schema: &Value) -> String {
    let options = |v: &Value| v.as_array().map(|a| a.iter().map(kind).collect::<Vec<_>>().join(" or "));
    if let Some(any) = schema.get("anyOf").and_then(options).or_else(|| schema.get("oneOf").and_then(options)) {
        return any;
    }
    let mut out = match &schema["type"] {
        Value::String(t) if t == "array" => match schema.get("items") {
            Some(items) => format!("array of {}", kind(items)),
            None => "array".into(),
        },
        Value::String(t) => t.clone(),
        Value::Array(t) => t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" or "),
        _ => "any".into(),
    };
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let values: Vec<String> = values.iter().map(|v| format!("`{}`", v.as_str().map_or_else(|| v.to_string(), String::from))).collect();
        let _ = write!(out, ": {}", values.join(", "));
    }
    match (schema.get("minimum"), schema.get("maximum")) {
        (Some(a), Some(b)) => {
            let _ = write!(out, " ({a} to {b})");
        }
        (Some(a), None) => {
            let _ = write!(out, " (at least {a})");
        }
        (None, Some(b)) => {
            let _ = write!(out, " (at most {b})");
        }
        (None, None) => {}
    }
    // The members of an object, or of the objects in an array.
    let object = schema.get("items").unwrap_or(schema);
    if let Some(members) = object.get("properties").and_then(Value::as_object) {
        let required: BTreeSet<&str> = object["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let members: Vec<String> =
            members.keys().map(|k| format!("`{k}`{}", if required.contains(k.as_str()) { " (required)" } else { "" })).collect();
        let _ = write!(out, " with {}", members.join(", "));
    }
    out
}

fn find<'a>(offer: &'a Offer, tool: &str) -> Option<&'a Value> {
    offer.tools.iter().find(|t| t["name"] == tool)
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "-" }
}

fn reference(offers: &[Offer]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for t in offers.iter().flat_map(|o| &o.tools) {
        let name = t["name"].as_str().unwrap();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut out = String::from(
        "# MCP reference: tools, resources and prompts\n\n\
         <!-- Generated by apps/reissbrett-server/src/docs_tests.rs. Do not edit: run\n\
         `REISSBRETT_UPDATE_DOCS=1 cargo test -p reissbrett-server docs_tests` to rewrite it. -->\n\n\
         This page is written from what the four MCP profiles answer to `tools/list`,\n\
         `resources/list`, `resources/templates/list` and `prompts/list`. A test fails when it no\n\
         longer matches. How to connect is in the [integration guide](integration.md); how the\n\
         tools behave together is in [mcp.md](mcp.md).\n\n\
         | Profile | How it is served |\n| --- | --- |\n\
         | Local | `reissbrett-cli mcp` (stdio) |\n\
         | Local dev | `reissbrett-cli mcp --dev` (stdio, or HTTP on 127.0.0.1 with `--listen`) |\n\
         | Remote | `https://<server>/mcp`, or `reissbrett-cli mcp --server` |\n\
         | Remote dev | `https://<server>/mcp/dev` |\n\n\
         ## Which profile has which tool\n\n\
         \"Read-only\" is the tool's `readOnlyHint` annotation.\n\n",
    );
    let _ = writeln!(out, "| Tool | {} | Read-only |", offers.iter().map(|o| o.name).collect::<Vec<_>>().join(" | "));
    let _ = writeln!(out, "| --- |{}", " --- |".repeat(offers.len() + 1));
    for name in &names {
        let has: Vec<&str> = offers.iter().map(|o| yes(find(o, name).is_some())).collect();
        let read = offers.iter().find_map(|o| find(o, name)).unwrap()["annotations"]["readOnlyHint"].as_bool() == Some(true);
        let _ = writeln!(out, "| [`{name}`](#{name}) | {} | {} |", has.join(" | "), if read { "yes" } else { "no" });
    }
    out.push_str("\n## Tools\n");
    for name in &names {
        let with: Vec<(&str, &Value)> = offers.iter().filter_map(|o| find(o, name).map(|t| (o.name, t))).collect();
        let tool = with[0].1;
        let _ = write!(out, "\n### {name}\n\n{}. {}\n", tool["title"].as_str().unwrap_or_default(), tool["description"].as_str().unwrap_or_default());
        // Parameters of every profile that has the tool; a profile without one is named.
        let mut params: Vec<&str> = Vec::new();
        for (_, t) in &with {
            for k in t["inputSchema"]["properties"].as_object().into_iter().flat_map(|p| p.keys()) {
                if !params.contains(&k.as_str()) {
                    params.push(k);
                }
            }
        }
        if params.is_empty() {
            out.push_str("\nNo parameters.\n");
        } else {
            out.push_str("\n| Parameter | Type | Required | Description |\n| --- | --- | --- | --- |\n");
            for p in params {
                let having: Vec<(&str, &Value)> = with.iter().copied().filter(|(_, t)| t["inputSchema"]["properties"].get(p).is_some()).collect();
                let (_, t) = having[0];
                let schema = &t["inputSchema"]["properties"][p];
                let required: Vec<&str> = having
                    .iter()
                    .filter(|(_, t)| t["inputSchema"]["required"].as_array().is_some_and(|r| r.iter().any(|v| v == p)))
                    .map(|(n, _)| *n)
                    .collect();
                let required = if required.is_empty() {
                    "-".to_string()
                } else if required.len() == having.len() {
                    "yes".to_string()
                } else {
                    format!("in {}", required.join(", "))
                };
                let mut description = schema["description"].as_str().unwrap_or_default().to_string();
                if let Some(default) = schema.get("default") {
                    let _ = write!(description, " (default `{default}`)");
                }
                if having.len() < with.len() {
                    let only: Vec<&str> = having.iter().map(|(n, _)| *n).collect();
                    description = format!("{} only. {description}", only.join(", "));
                }
                let _ = writeln!(out, "| `{p}` | {} | {required} | {} |", cell(&kind(schema)), cell(&description));
            }
        }
        if let Some(result) = tool.get("outputSchema") {
            let keys: Vec<String> = result["properties"].as_object().into_iter().flat_map(|p| p.keys()).map(|k| format!("`{k}`")).collect();
            let _ = writeln!(out, "\nAlso answers `structuredContent` (its `outputSchema`): {}.", keys.join(", "));
        }
    }
    let having = |count: fn(&Offer) -> usize| offers.iter().filter(|o| count(o) > 0).map(|o| o.name).collect::<Vec<_>>().join(", ");
    let _ = write!(
        out,
        "\n## Resources\n\nOffered by: {}.\n\n| URI | Name | Type | What it holds |\n| --- | --- | --- | --- |\n",
        having(|o| o.resources.len())
    );
    let full = &offers[0];
    for r in full.resources.iter().chain(&full.templates) {
        let uri = r.get("uri").or_else(|| r.get("uriTemplate")).and_then(Value::as_str).unwrap_or_default();
        let _ = writeln!(
            out,
            "| `{uri}` | {} | {} | {} |",
            cell(r["name"].as_str().unwrap_or_default()),
            r["mimeType"].as_str().unwrap_or("-"),
            cell(r["description"].as_str().unwrap_or_default())
        );
    }
    let _ = write!(
        out,
        "\n## Prompts\n\nOffered by: {}. A `*` marks a required argument.\n\n| Prompt | Arguments | What it asks for |\n| --- | --- | --- |\n",
        having(|o| o.prompts.len())
    );
    for p in &full.prompts {
        let args: Vec<String> = p["arguments"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| format!("`{}`{}", a["name"].as_str().unwrap_or_default(), if a["required"] == true { "\\*" } else { "" }))
            .collect();
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            p["name"].as_str().unwrap_or_default(),
            args.join(", "),
            cell(p["description"].as_str().unwrap_or_default())
        );
    }
    out
}

#[test]
fn the_mcp_reference_is_what_the_servers_offer() {
    let offers = offers();
    // The resources and prompts are listed once: the profiles that have them must agree.
    for o in &offers[1..] {
        for (mine, full) in [(&o.resources, &offers[0].resources), (&o.templates, &offers[0].templates), (&o.prompts, &offers[0].prompts)] {
            assert!(mine.is_empty() || mine == full, "{} lists something else than {}", o.name, offers[0].name);
        }
    }
    let generated = reference(&offers);
    if std::env::var_os("REISSBRETT_UPDATE_DOCS").is_some() {
        std::fs::write(repo("docs/mcp-tools.md"), &generated).unwrap();
    }
    let written = read("docs/mcp-tools.md");
    let first_difference = written.lines().zip(generated.lines()).find(|(a, b)| a != b);
    assert!(
        written == generated,
        "docs/mcp-tools.md is stale: run `REISSBRETT_UPDATE_DOCS=1 cargo test -p reissbrett-server docs_tests` ({first_difference:?})"
    );
}

/// The quoted strings of `text`.
fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// `METHOD /path` of every route the source matches on: the JSON API's
/// `("GET", ["files", id])` arms and the pages' `("/oauth/token", "POST")` arms.
fn source_routes() -> BTreeSet<String> {
    const METHODS: [&str; 4] = ["GET", "POST", "PATCH", "DELETE"];
    let mut routes = BTreeSet::new();
    for line in include_str!("web/api.rs").lines().map(str::trim) {
        let Some((method, rest)) = line.strip_prefix("(\"").and_then(|l| l.split_once("\", [")) else { continue };
        let Some((segments, _)) = rest.split_once("])") else { continue };
        let path: Vec<String> = segments
            .split(", ")
            .map(|s| match s.strip_prefix('"') {
                Some(word) => word.trim_end_matches('"').to_string(),
                None => format!("{{{s}}}"),
            })
            .collect();
        routes.insert(format!("{method} /api/v1/{}", path.join("/")));
    }
    for source in [include_str!("web/oauth.rs"), include_str!("web/login.rs")] {
        for line in source.lines().map(str::trim) {
            let Some((pattern, _)) = line.split_once(" => ") else { continue };
            let strings = quoted(pattern);
            let Some((method, paths)) = strings.split_last() else { continue };
            if pattern.starts_with('(') && METHODS.contains(method) {
                routes.extend(paths.iter().filter(|p| p.starts_with('/')).map(|p| format!("{method} {p}")));
            }
        }
    }
    routes
}

#[test]
fn the_http_reference_lists_the_routes_the_server_has() {
    let documented: BTreeSet<String> = read("docs/http-api.md")
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split_once('`'))
        .map(|(route, _)| route.to_string())
        .filter(|r| r.split_once(' ').is_some_and(|(_, p)| p.starts_with('/')))
        .collect();
    // Routes that are not a `match` arm of the three files read above.
    let mut routes = source_routes();
    for other in [
        "GET /healthz",
        "GET /favicon.svg",
        "GET /setup",
        "POST /setup",
        "POST /mcp",
        "DELETE /mcp",
        "GET /mcp",
        "POST /mcp/dev",
        "DELETE /mcp/dev",
        "GET /mcp/dev",
    ] {
        routes.insert(other.into());
    }
    assert!(routes.len() > 30, "the route tables were not read: {routes:?}");
    assert_eq!(documented, routes, "docs/http-api.md (left) and the server's routes (right)");
}

/// The guide's table of tools has each tool in one row.
#[test]
fn the_mcp_guide_lists_every_tool_once() {
    let guide = read("docs/mcp.md");
    let table = guide.split_once("\n## Tools\n").and_then(|(_, rest)| rest.split_once("\n### ")).expect("the Tools table").0;
    for name in reissbrett_mcp::TOOL_NAMES {
        // A row may name a pair, such as `undo` / `redo`.
        let rows = table
            .lines()
            .filter_map(|l| l.strip_prefix("| `")?.split(" | ").next())
            .filter(|cell| cell.split('`').any(|part| part.split(' ').next() == Some(name)))
            .count();
        assert_eq!(rows, 1, "rows for `{name}` in the Tools table of docs/mcp.md");
    }
}

/// Every method the app's control channel and the headless backend answer has its section.
#[test]
fn the_control_protocol_describes_every_method() {
    let doc = read("docs/control-protocol.md");
    let mut methods = BTreeSet::new();
    for source in [include_str!("../../../crates/ui-egui/src/control.rs"), include_str!("../../../crates/mcp/src/headless.rs")] {
        for line in source.lines().map(str::trim).filter(|l| l.starts_with('"')) {
            let Some((pattern, _)) = line.split_once(" =>") else { continue };
            let known = ["engine.", "document.", "node.", "window.", "ui.", "events.", "app."];
            // `select.none` and the like are commands the headless backend runs, not methods.
            methods.extend(quoted(pattern).into_iter().filter(|m| known.iter().any(|k| m.starts_with(k))));
        }
    }
    assert!(methods.len() > 15, "the methods were not read: {methods:?}");
    for method in methods {
        assert!(doc.contains(&format!("### `{method}")), "docs/control-protocol.md has no section for `{method}`");
    }
}

/// The fenced blocks of a Markdown document with the comment before each: `(info, comment, body)`.
fn blocks(markdown: &str) -> Vec<(&str, &str, String)> {
    let mut out = Vec::new();
    let mut lines = markdown.lines();
    let mut comment = "";
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(info) = trimmed.strip_prefix("```") {
            let body: Vec<&str> = lines.by_ref().take_while(|l| l.trim() != "```").collect();
            out.push((info, comment, body.join("\n")));
            comment = "";
        } else if let Some(c) = trimmed.strip_prefix("<!--") {
            comment = c.trim_end_matches("-->").trim();
        } else if !trimmed.is_empty() {
            comment = "";
        }
    }
    out
}

/// The text of a tool result or of a JSON-RPC error.
fn said(reply: &Value) -> String {
    let error = reply.pointer("/error/message").and_then(Value::as_str);
    error.or_else(|| reply.pointer("/result/content/0/text").and_then(Value::as_str)).unwrap_or_default().to_string()
}

/// Where the requests of an example block go, and what its placeholders stand for by now.
struct Runner {
    name: String,
    to: To,
    /// `<KEY>` in a later request.
    values: BTreeMap<&'static str, String>,
}

enum To {
    Local(Box<Server>),
    /// `/mcp/dev` of a server, with a token made by the password sign-in. The `Running` keeps it up.
    Remote {
        server: Box<crate::Running>,
        bearer: String,
    },
}

impl Runner {
    /// `dev` in the name: the read-only profile. `attach`: the same on an app that has
    /// `ridgeline-app.figcraft` open. `server`: the read-only endpoint of a server whose account
    /// has that file.
    fn new(name: &str, dir: &Path) -> Runner {
        let (read_root, write_root) = (slashes(&dir.join("read")), slashes(&dir.join("write")));
        let mut values = BTreeMap::from([("<READ_ROOT>", read_root.clone()), ("<WRITE_ROOT>", write_root.clone())]);
        let to = if name == "server" {
            let (server, bearer) = server_with_the_example(dir);
            To::Remote { server: Box::new(server), bearer }
        } else {
            let roots = Roots::new(std::slice::from_ref(&read_root), &[write_root]).unwrap();
            let mut server = Server::headless().with_roots(Some(roots));
            if name == "attach" {
                let opened = call(&mut server, "open_file", json!({"path": format!("{read_root}/ridgeline-app.figcraft")}));
                values.insert("<DOCUMENT>", opened["document"]["id"].to_string());
            }
            let profile = if name == "attach" || name.contains("dev") { Profile::DevRead } else { Profile::Full };
            To::Local(Box::new(server.with_profile(profile)))
        };
        Runner { name: name.into(), to, values }
    }

    fn send(&mut self, line: &str, doc: &str) -> Option<Value> {
        let mut line = line.to_string();
        for (key, value) in &self.values {
            line = line.replace(key, value);
        }
        let message: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{doc}: {e} in {line}"));
        let reply = match &mut self.to {
            To::Local(server) => server.handle(message)?,
            To::Remote { server, bearer } => {
                let headers = [("Content-Type", "application/json"), ("Authorization", bearer.as_str())];
                let r = request(server.addr(), "POST", "/mcp/dev", &headers, line.as_bytes());
                assert_eq!(r.status, 200, "{doc}: {line}\n{}", r.text());
                r.json()
            }
        };
        self.learn(&reply);
        Some(reply)
    }

    /// What a reader copies from an answer into the next request.
    fn learn(&mut self, reply: &Value) {
        let Some(data) = reply.pointer("/result/content/0/text").and_then(Value::as_str) else { return };
        let Ok(data) = serde_json::from_str::<Value>(data) else { return };
        let id_of = |list: &Value, name: &str| list.as_array().into_iter().flatten().find(|x| x["name"] == name).map(|x| x["id"].to_string());
        if let Some(file) = data.pointer("/files/0/id").and_then(Value::as_str) {
            self.values.insert("<FILE>", file.into());
        }
        if let Some(id) = id_of(&data["components"], "Trail card") {
            self.values.insert("<COMPONENT>", id);
        }
        let screen = data["pages"].as_array().into_iter().flatten().find_map(|p| id_of(&p["screens"], "Trail — Light"));
        if let Some(id) = screen {
            self.values.insert("<SCREEN>", id);
        }
        if let Some(revision) = data["revision"].as_str() {
            self.values.insert("<REVISION>", revision.into());
        }
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A tool call of the full profile; its data.
fn call(server: &mut Server, tool: &str, arguments: Value) -> Value {
    let reply = server.handle(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})).unwrap();
    assert_eq!(reply.pointer("/result/isError"), Some(&json!(false)), "{tool}: {reply}");
    serde_json::from_str(reply.pointer("/result/content/0/text").and_then(Value::as_str).unwrap()).unwrap()
}

/// A server with one account that has `ridgeline-app.figcraft`, and the `Authorization` of its
/// password sign-in.
fn server_with_the_example(dir: &Path) -> (crate::Running, String) {
    let cfg = Config { accounts: true, data: dir.join("data"), ..config(dir) };
    std::fs::create_dir_all(&cfg.data).unwrap();
    Accounts::open(&cfg.data).unwrap().add("Ada", "ada@example.com", PASSWORD, true, crate::store::now()).unwrap();
    let server = crate::start(&cfg).unwrap();
    let json_type = [("Content-Type", "application/json")];
    let body = json!({"email": "ada@example.com", "password": PASSWORD}).to_string();
    let signed_in = request(server.addr(), "POST", "/api/v1/session", &json_type, body.as_bytes()).json();
    let bearer = format!("Bearer {}", signed_in["access_token"].as_str().unwrap());

    let mut session = reissbrett_engine::Session::empty();
    session.execute("file.open", &json!({"path": repo("examples/ridgeline-app.figcraft")})).unwrap();
    let snapshot = reissbrett_collab::Replica::new(session.doc().unwrap().clone()).snapshot().unwrap();
    let headers = [("Content-Type", "application/vnd.figcraft.snapshot"), ("Authorization", bearer.as_str())];
    let made = request(server.addr(), "POST", "/api/v1/files?name=Ridgeline", &headers, &reissbrett_collab::message::encode(&snapshot).unwrap());
    assert_eq!(made.status, 201, "{}", made.text());
    (server, bearer)
}

/// A sample answer shows nothing the real one hasn't: each member of an object is in the real
/// object, each entry of a list fits one of the real entries.
fn fits(sample: &Value, real: &Value) -> bool {
    match (sample, real) {
        (Value::Object(s), Value::Object(r)) => s.iter().all(|(k, v)| r.get(k).is_some_and(|r| fits(v, r))),
        (Value::Array(s), Value::Array(r)) => s.iter().all(|v| r.iter().any(|r| fits(v, r))),
        (Value::Object(_) | Value::Array(_), _) => false,
        _ => true,
    }
}

/// What each `dev_*` tool answers about `ridgeline-app.figcraft`, after a saved version and one
/// renamed screen, for the samples.
fn real_answers(dir: &Path) -> BTreeMap<&'static str, Value> {
    let read_root = slashes(&dir.join("read"));
    let roots = Roots::new(std::slice::from_ref(&read_root), &[slashes(&dir.join("write"))]).unwrap();
    let mut server = Server::headless().with_roots(Some(roots));
    let opened = call(&mut server, "open_file", json!({"path": format!("{read_root}/ridgeline-app.figcraft")}));
    let version = call(&mut server, "run_command", json!({"command": "file.saveVersion", "params": {"name": "Before review"}}));
    call(&mut server, "run_command", json!({"command": "node.set", "params": {"ids": [178], "name": "Trail"}}));
    let mut server = server.with_profile(Profile::DevRead);
    let d = opened["document"]["id"].clone();
    let asked = [
        ("dev_changes", json!({"document": d, "base": version["id"]})),
        ("dev_overview", json!({"document": d})),
        ("dev_tokens", json!({"document": d})),
        ("dev_component", json!({"document": d, "id": 29, "framework": "react", "styling": "tailwind"})),
        ("dev_screen", json!({"document": d, "id": 178, "framework": "react", "styling": "tailwind"})),
        ("dev_assets", json!({"document": d, "ids": [178]})),
        ("dev_target", json!({"document": d, "ids": [178, 99999]})),
        ("dev_spec", json!({"document": d, "ids": [29], "depth": 1})),
        ("dev_preview", json!({"document": d, "id": 178, "width": 768})),
        ("dev_read", json!({"document": d, "command": "page.list"})),
        ("dev_commands", json!({"filter": "dev.changes"})),
    ];
    asked
        .into_iter()
        .map(|(tool, arguments)| {
            let reply =
                server.handle(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})).unwrap();
            assert_eq!(reply.pointer("/result/isError"), Some(&json!(false)), "{tool}: {reply}");
            // The manifest of the assets is the first text; a screen's picture and its caption come
            // before its data.
            let mut texts = reply["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str());
            let data = if tool == "dev_assets" { texts.next() } else { texts.next_back() }.unwrap();
            (tool, serde_json::from_str(data).unwrap())
        })
        .collect()
}

/// Every `json` and `jsonl` example parses, and the requests of a block marked `<!-- run: NAME -->`
/// run (see [`Runner::new`]): all blocks of one NAME in one session, in order. A block marked
/// `<!-- run: NAME, refused: TEXT -->` must be refused with TEXT in the message; every other
/// request must succeed. A `json` block marked `<!-- sample: TOOL -->` is an abridged answer of
/// that tool.
#[test]
fn the_json_examples_of_the_public_docs_are_valid_and_the_marked_requests_run() {
    let mut samples = BTreeSet::new();
    for doc in ["docs/integration.md", "docs/http-api.md"] {
        let markdown = read(doc);
        let dir = TempDir::new("docs-run");
        let (read_root, write_root) = (dir.path().join("read"), dir.path().join("write"));
        std::fs::create_dir_all(&read_root).unwrap();
        std::fs::create_dir_all(&write_root).unwrap();
        // The files the guide tells the reader to use.
        for example in ["ridgeline-onboarding.figcraft", "ridgeline-app.figcraft"] {
            std::fs::copy(repo("examples").join(example), read_root.join(example)).unwrap();
        }
        let mut runners: Vec<Runner> = Vec::new();
        let mut real = BTreeMap::new();
        for (info, comment, body) in blocks(&markdown) {
            if info == "json" {
                let value: Value = serde_json::from_str(&body).unwrap_or_else(|e| panic!("{doc}: {e} in\n{body}"));
                if let Some(tool) = comment.strip_prefix("sample:").map(str::trim) {
                    if real.is_empty() {
                        real = real_answers(dir.path());
                    }
                    let real = real.get(tool).unwrap_or_else(|| panic!("{doc}: no `{tool}` to compare with"));
                    assert!(fits(&value, real), "{doc}: the sample of `{tool}` shows what the answer hasn't:\n{real}");
                    samples.insert(tool.to_string());
                }
            }
            if info != "jsonl" {
                continue;
            }
            let run = comment.strip_prefix("run:").map(str::trim);
            let (name, refused) = match run.and_then(|r| r.split_once(", refused:")) {
                Some((name, text)) => (Some(name.trim()), Some(text.trim())),
                None => (run, None),
            };
            for line in body.lines().filter(|l| !l.trim().is_empty()) {
                let Some(name) = name else {
                    serde_json::from_str::<Value>(line).unwrap_or_else(|e| panic!("{doc}: {e} in {line}"));
                    continue;
                };
                if !runners.iter().any(|r| r.name == name) {
                    runners.push(Runner::new(name, dir.path()));
                }
                let runner = runners.iter_mut().find(|r| r.name == name).unwrap();
                let Some(reply) = runner.send(line, doc) else { continue };
                let failed = reply.get("error").is_some() || reply.pointer("/result/isError") == Some(&json!(true));
                match refused {
                    Some(text) => assert!(failed && said(&reply).contains(text), "{doc}: {line}\nshould be refused with `{text}`: {reply}"),
                    None => assert!(!failed, "{doc}: {line}\nfailed: {}", said(&reply)),
                }
            }
        }
    }
    let documented: Vec<&str> = samples.iter().map(String::as_str).collect();
    let mut tools: Vec<String> =
        offers()[1].tools.iter().filter_map(|t| t["name"].as_str()).filter(|n| n.starts_with("dev_")).map(String::from).collect();
    tools.sort();
    assert_eq!(documented, tools, "a sample answer for each dev_* tool");
}
