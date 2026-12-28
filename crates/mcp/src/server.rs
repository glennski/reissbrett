//! JSON-RPC 2.0 framing and the MCP lifecycle / tools / resources / prompts methods.

use std::io::{BufRead, Read, Write};
use std::sync::Arc;

use reissbrett_engine::file_access::{Roots, confined};

use serde_json::{Value, json};

use crate::backend::Backend;
use crate::dev;
use crate::prompts;
use crate::resources;
use crate::tools::{DOCUMENT_TOOLS, ToolResult, call_tool, tool_definitions};

/// The MCP revision we implement.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Revisions we also accept from clients.
pub const SUPPORTED_VERSIONS: &[&str] = &[PROTOCOL_VERSION, "2025-03-26", "2024-11-05"];

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const RESOURCE_NOT_FOUND: i64 = -32002;

/// The longest line we accept (32 MiB); longer lines are rejected without parsing.
const MAX_LINE: usize = 32 * 1024 * 1024;

/// The `instructions` string sent on initialize.
pub const INSTRUCTIONS: &str = "Reißbrett is an interface design tool: pages hold frames, \
groups, shapes, text, components and instances, with auto layout, styles, variables and prototyping. \
Coordinates are page units (1 unit = 1 px at 100% zoom), x right and y DOWN. create_node and set_properties \
take x/y RELATIVE TO THE PARENT (the page when there is no parent, so page coordinates); inspect_document \
reports both x/y relative to the parent frame (groups don't count) and absoluteBounds in page coordinates. Children of an auto-layout frame are \
positioned by the layout (set layout, gap, padding, mainAlign, crossAlign, sizingH/sizingV instead). \
Every menu item, panel action and shortcut is a command: find ids and params with list_commands (use a filter) \
and run them with run_command, or several as one undo step with batch. Commands act on `ids` when given, else \
on the selection; new layers become the selection. Colours are \"#RRGGBB\" or \"#RRGGBBAA\". \
Repeated UI (buttons, inputs, cards, list rows, tab bars, icons) is a component: build it once, make it one with \
component.create (or create_node type component), then place every other copy with \
instance.create {component, parent?, x?, y?} instead of duplicating layers, so every copy follows its main component. \
States and sizes are variants of one set: name the mains Property=value (State=Default, State=Hover) and run \
component.combineVariants on them; component.addVariant {id} adds one more. What changes from copy to copy is a \
component property: component.addProperty {id, name, type: text|boolean|instanceSwap, layer} on the component (on the \
set once its variants are combined, then component.bindProperty {layer, property} for each other variant's layer), and \
instance.setProperties {ids, properties} sets it on each copy. get_node shows whether a layer is an instance and of \
which main. \
Library first: before building anything run component.search {query: \"primary button\", properties?}; it lists the \
published components of the enabled libraries (library) apart from this file's own (local). Place a library one with \
library.place {library, component: key, x, y} (or library.import, which never copies twice, then instance.create) and set \
its variant with instance.setProperties; don't rebuild, copy or detach it. provenance (component.list, get_node, \
design_context, component.search) says what each is: a library component, a local component or an instance of one, and \
whether an update or an unreadable library is involved. Make a new local component only for a real gap, say where it is \
and why; component.create and create_node warn about similar names. Icons: icons.sets lists the icon sets of the file \
and its libraries (place them linked); icons.import makes a set from SVG text. Verify your work: \
inspect_document / get_node return the layer tree as JSON (check sizes, fills, layout, overrides), and \
screenshot returns a PNG of the page or of given layers to look at. undo/redo step through history. \
Comments: comment.list returns threads (text, anchor node id, frame, page, x/y, replies); fix open ones, \
reply with what changed, then resolve (a reply reopens a thread). To react to new feedback, call \
wait_for_changes {after, timeoutMs} and pass the returned cursor back. \
Design review: design.audit {scope} reports spacing, radii, type, colour, contrast, copy and naming findings \
with severities; design.fix repairs the fixable ones as one undo step; design.rules lists the rules and \
presets; design.configure {preset, grid, radii, brand, disabled} sets the file's design system, and \
design.assert {failOn, minScore} is a read-only CI gate. \
Context: the document carries Markdown context entries (design principles, tone, notes on a frame) that you should \
read before designing. context.list {node} returns the document-wide entries plus those bound to a layer and its \
ancestors (each with a relation); context.list {page} returns a page's cards; context.get {id} returns one entry's \
Markdown text. context.add, context.edit, context.bind, context.unbind, context.place, context.resize, context.toRail and context.remove change them; \
an entry can be linked to several layers (context.bind {add: true}; entries report them as `links`). \
Libraries the file uses can publish guidelines: context.list returns them as libraryEntries (follow them too; they \
are read-only, and context.get reads one by its `<library id>/<entry id>`). \
Motion: keyframe animation lives in clips of tracks (a layer and a property: x, y, width, height, rotation, \
opacity, cornerRadius, fill, fontSize) of keyframes with an easing. motion.list shows them, motion.keyframe.set {clip, \
node, property, time, value, easing} sets one, motion.evaluate {clip, time} reads the values as of a time without \
changing a layer, file.export {motionClip, motionTime} writes a still frame, and motion.export {format: json|css|svg|gif|mp4|webm} the animation itself. SVG, PDF, raster, .fig and Penpot \
exports hold no animation: their results say so in motionLoss. \
Resources: figcraft://document, figcraft://node/{id}, figcraft://command/{id}, figcraft://comments, \
figcraft://context, figcraft://context/{id}, figcraft://context/node/{id}. \
A layer link the user copied (Copy link to selection, Cmd/Ctrl+L: figcraft://node/{id}) works wherever a layer id \
goes, and as that layer's resource. \
To build a design in code, use dev_overview, then dev_tokens, dev_component and dev_screen (dev_assets for its pictures): they hand a screen over as facts, code in the framework and styling you choose (react with tailwind by default) and a picture, in pieces a client can read; design_context is the raw tree (pass compact: true unless you need every stored setting). prompts/list has workflows, including fix_comments, design_review and implement_design (build the selected design in a codebase).";

/// What a host adds to the standard tools: its own tools, replacing the standard ones of the same
/// name, and the standard ones that mean nothing there (a server with no file system has no
/// `open_file` of a path).
pub trait Extension {
    /// The host's tool definitions, as `tools/list` has them.
    fn tools(&self) -> Vec<Value>;

    /// Standard tools this host doesn't have (not listed, refused when called).
    fn removed(&self) -> &[&'static str] {
        &[]
    }

    /// Run the host's tool `name` (one of [`Extension::tools`]) on `backend`.
    fn call(&mut self, backend: &mut dyn Backend, name: &str, args: &Value) -> ToolResult;

    /// What `initialize` tells the agent about this host, in place of the note on automation roots.
    fn instructions(&self) -> String;

    /// The schema of a `file` argument this host adds to every tool that takes `document`
    /// (`None`: the host has no such argument).
    fn file_schema(&self) -> Option<Value> {
        None
    }

    /// Called by the host every little while between requests: where an extension lets go of what
    /// it keeps open for an agent that has stopped using it.
    fn housekeeping(&mut self, _backend: &mut dyn Backend) {}

    /// The engine `document` a tool's `file` names, opening the file when it isn't open yet.
    /// Only called when [`Extension::file_schema`] is `Some`.
    fn document_of(&mut self, _backend: &mut dyn Backend, _file: &str) -> Result<Value, String> {
        Err("this server has no files to name".into())
    }

    /// The host's own tools that only read (listing files, saying what is open): the only ones the
    /// read-only development profile ([`Profile::DevRead`]) offers besides its own.
    fn read_only_tools(&self) -> &[&'static str] {
        &[]
    }
}

/// What a server lets its client do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Every tool, resource and prompt: design and edit.
    #[default]
    Full,
    /// The read-only development profile (see [`crate::dev`]): the tools that read a design for
    /// development, no resource and no prompt, and a backend that refuses anything that is not a
    /// read.
    DevRead,
}

/// An MCP server bound to one backend.
pub struct Server {
    backend: Box<dyn Backend>,
    extension: Option<(Box<dyn Extension>, Vec<String>)>,
    profile: Profile,
    initialized: bool,
    /// The automation roots every request's file access is confined to (`--automation-read-root`,
    /// `--automation-write-root`), if any.
    roots: Option<Arc<Roots>>,
    /// The client's name from `initialize` (`clientInfo.title`, else `.name`; empty until then):
    /// every command runs as this AI agent, so its comments are signed with it, not the user's name.
    agent: String,
}

/// The backend as the MCP client's AI agent: `engine.execute` carries its name (`agent`).
struct AsAgent<'a> {
    inner: &'a mut dyn Backend,
    agent: &'a str,
}

impl Backend for AsAgent<'_> {
    fn call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        if method == "engine.execute"
            && let Some(p) = params.as_object_mut()
        {
            p.insert("agent".into(), json!(self.agent));
        }
        self.inner.call(method, params)
    }

    fn has_ui(&self) -> bool {
        self.inner.has_ui()
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn render_png(&mut self, ids: &[u64], scale: f64) -> Result<Vec<u8>, String> {
        self.inner.render_png(ids, scale)
    }

    fn screenshot_png(&mut self) -> Result<Vec<u8>, String> {
        self.inner.screenshot_png()
    }

    fn window_png(&mut self, window: u64) -> Result<Vec<u8>, String> {
        self.inner.window_png(window)
    }
}

fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

/// The name an `initialize` request gives its client (`clientInfo.title`, else `.name`; empty
/// without one). The engine keeps 64 characters of it; this only bounds what each call carries.
fn client_name(params: &Value) -> String {
    let name = |k: &str| params.get("clientInfo").and_then(|i| i.get(k)).and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    name("title").or_else(|| name("name")).unwrap_or_default().chars().take(256).collect()
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload.downcast_ref::<&str>().map(ToString::to_string).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into())
}

impl Server {
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self { backend, extension: None, profile: Profile::Full, initialized: false, roots: None, agent: String::new() }
    }

    /// Serve `profile`: [`Profile::DevRead`] makes this a read-only server for development.
    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Add the tools of `extension` (see [`Extension`]).
    pub fn with_extension(mut self, extension: Box<dyn Extension>) -> Self {
        let own = extension.tools().iter().filter_map(|t| t.get("name").and_then(Value::as_str).map(String::from)).collect();
        self.extension = Some((extension, own));
        self
    }

    /// Confine the files every request reads and writes to `roots` (see
    /// [`reissbrett_engine::file_access`]).
    pub fn with_roots(mut self, roots: Option<Roots>) -> Self {
        self.roots = roots.map(Arc::new);
        self
    }

    /// A server over a fresh headless session.
    pub fn headless() -> Self {
        Self::new(Box::new(crate::Headless::new()))
    }

    pub fn backend(&mut self) -> &mut dyn Backend {
        self.backend.as_mut()
    }

    /// Let the extension (if any) let go of what an idle agent left open; call it between requests.
    pub fn housekeeping(&mut self) {
        if let Some((x, _)) = self.extension.as_mut() {
            x.housekeeping(self.backend.as_mut());
        }
    }

    /// Whether the client has sent `notifications/initialized`.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Serve newline-delimited JSON-RPC until `input` closes. stdout is the protocol stream; logs
    /// go to stderr. An oversized frame gets an error and closes the stream without draining it.
    pub fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        let mut line = Vec::new();
        loop {
            line.clear();
            if (&mut input).take((MAX_LINE + 1) as u64).read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.len() > MAX_LINE {
                writeln!(output, "{}", error(Value::Null, INVALID_REQUEST, "message too large"))?;
                output.flush()?;
                break;
            }
            let text = String::from_utf8_lossy(&line);
            if let Some(reply) = self.handle_line(&text) {
                output.write_all(reply.as_bytes())?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    /// Handle one line; returns the reply line (None for notifications and blank lines).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        if line.len() > MAX_LINE {
            return Some(error(Value::Null, INVALID_REQUEST, "message too large").to_string());
        }
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(Value::Array(batch)) => {
                // Batches were removed in 2025-06-18; still answer older clients sensibly.
                if batch.is_empty() {
                    Some(error(Value::Null, INVALID_REQUEST, "empty batch"))
                } else {
                    let replies: Vec<Value> = batch.into_iter().take(1000).filter_map(|m| self.handle(m)).collect();
                    (!replies.is_empty()).then_some(Value::Array(replies))
                }
            }
            Ok(msg) => self.handle(msg),
            Err(e) => Some(error(Value::Null, PARSE_ERROR, format!("parse error: {e}"))),
        };
        reply.map(|r| r.to_string())
    }

    /// Handle one JSON-RPC message; `None` for notifications and responses.
    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        let Value::Object(o) = &msg else { return Some(error(Value::Null, INVALID_REQUEST, "message must be a JSON object")) };
        let id = o.get("id").cloned();
        let Some(method) = o.get("method").and_then(Value::as_str) else {
            // A response to a server→client request (we send none): ignore.
            if o.contains_key("result") || o.contains_key("error") {
                return None;
            }
            return Some(error(id.filter(|i| i.is_string() || i.is_number()).unwrap_or(Value::Null), INVALID_REQUEST, "missing `method` (a string)"));
        };
        let params = o.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            self.notification(method);
            return None;
        };
        if !(id.is_string() || id.is_number()) {
            return Some(error(Value::Null, INVALID_REQUEST, "`id` must be a string or number"));
        }
        if !(params.is_object() || params.is_null()) {
            return Some(error(id, INVALID_PARAMS, "`params` must be an object"));
        }
        // A bug that panics fails this request only; the server keeps serving.
        let roots = self.roots.clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| confined(roots.as_ref(), || self.request(method, &params)))).unwrap_or_else(
            |p| Err((INTERNAL_ERROR, format!("internal error in `{method}`: {} (please report this bug)", panic_message(p.as_ref())))),
        );
        Some(match r {
            Ok(r) => response(id, r),
            Err((code, m)) => error(id, code, m),
        })
    }

    /// What `initialize` says about the automation roots.
    fn roots_note(&self) -> String {
        if let Some((x, _)) = &self.extension {
            return format!(" {}", x.instructions());
        }
        let Some(r) = &self.roots else { return String::new() };
        let j = r.to_json();
        let files = format!(" Files: only these folders may be read: {}; written: {} (any other path is refused).", j["read"], j["write"]);
        if r.allowed_servers().is_empty() {
            files
        } else {
            format!(
                "{files} Collaboration: may only join links on {} and publish or share files there; other network requests are refused.",
                j["allowedServers"]
            )
        }
    }

    fn notification(&mut self, method: &str) {
        match method {
            "notifications/initialized" => self.initialized = true,
            "notifications/cancelled" | "notifications/progress" | "notifications/roots/list_changed" => {}
            other => log::debug!("ignoring notification {other}"),
        }
    }

    /// The tools `tools/list` has: the standard ones, less and plus the extension's.
    fn tools(&self) -> Vec<Value> {
        if self.profile == Profile::DevRead {
            return self.dev_tools();
        }
        let mut tools = tool_definitions();
        if let Some((x, own)) = &self.extension {
            let removed = x.removed();
            tools.retain(|t| t.get("name").and_then(Value::as_str).is_some_and(|n| !own.iter().any(|o| o == n) && !removed.contains(&n)));
            if let Some(file) = x.file_schema() {
                for t in &mut tools {
                    let takes_document = t.get("name").and_then(Value::as_str).is_some_and(|n| DOCUMENT_TOOLS.contains(&n));
                    if takes_document && let Some(props) = t.pointer_mut("/inputSchema/properties").and_then(Value::as_object_mut) {
                        props.insert("file".into(), file.clone());
                    }
                }
            }
            tools.extend(x.tools());
        }
        tools
    }

    /// The tools of the read-only development profile: its own, each naming its file, and the
    /// host's own read-only ones.
    fn dev_tools(&self) -> Vec<Value> {
        let mut tools = dev::tool_definitions();
        let Some((x, _)) = &self.extension else { return tools };
        if let Some(file) = x.file_schema() {
            for t in &mut tools {
                let takes_file = t.get("name").and_then(Value::as_str).is_some_and(|n| n != "dev_commands");
                if takes_file && let Some(props) = t.pointer_mut("/inputSchema/properties").and_then(Value::as_object_mut) {
                    props.insert("file".into(), file.clone());
                }
            }
        }
        let read_only = x.read_only_tools();
        tools.extend(x.tools().into_iter().filter(|t| t.get("name").and_then(Value::as_str).is_some_and(|n| read_only.contains(&n))));
        tools
    }

    /// What `initialize` tells an agent of the read-only development profile.
    fn dev_instructions(&self) -> String {
        let files = match &self.extension {
            Some((x, _)) if x.file_schema().is_some() => {
                " Files: this server keeps the signed-in account's files: list_files has them, and every tool takes `file` (an id from it)."
            }
            _ => "",
        };
        format!("{} Backend: {}.{files}", dev::INSTRUCTIONS, self.backend.describe())
    }

    /// `tools/call` of the read-only development profile: its own tools and the host's read-only
    /// ones, nothing else, each on a backend that refuses whatever is not a read.
    fn call_dev(&mut self, name: &str, args: Value) -> Result<Value, (i64, String)> {
        let unknown = || (INVALID_PARAMS, format!("unknown tool `{name}`"));
        if let Some((x, own)) = self.extension.as_mut()
            && own.iter().any(|n| n == name)
        {
            if !x.read_only_tools().contains(&name) {
                return Err(unknown());
            }
            let mut agent = AsAgent { inner: self.backend.as_mut(), agent: &self.agent };
            let mut read = dev::ReadOnly::new(&mut agent, None);
            return Ok(x.call(&mut read, name, &args).to_value());
        }
        if !dev::DEV_TOOLS.contains(&name) {
            return Err(unknown());
        }
        let args = match self.name_document(name, args) {
            Ok(a) => a,
            Err(e) => return Ok(ToolResult::error(e).to_value()),
        };
        Ok(dev::call_tool(&mut self.as_agent(), name, &args).to_value())
    }

    /// The backend, acting as the client's agent.
    fn as_agent(&mut self) -> AsAgent<'_> {
        AsAgent { inner: self.backend.as_mut(), agent: &self.agent }
    }

    /// A tool's `file` argument (when the host offers one) turned into the `document` it names.
    fn name_document(&mut self, tool: &str, mut args: Value) -> Result<Value, String> {
        let takes_document =
            DOCUMENT_TOOLS.contains(&tool) || (self.profile == Profile::DevRead && tool != "dev_commands" && dev::DEV_TOOLS.contains(&tool));
        let Some((x, _)) = self.extension.as_mut() else { return Ok(args) };
        let Some(o) = args.as_object_mut() else { return Ok(args) };
        if x.file_schema().is_none() || !takes_document {
            return Ok(args);
        }
        let Some(file) = o.remove("file").filter(|f| !f.is_null()) else { return Ok(args) };
        let file = file.as_str().ok_or("`file` must be a file id (a string, from list_files)")?;
        if o.get("document").is_some_and(|d| !d.is_null()) {
            return Err("give `file` or `document`, not both".into());
        }
        let mut agent = AsAgent { inner: self.backend.as_mut(), agent: &self.agent };
        let document = x.document_of(&mut agent, file)?;
        o.insert("document".into(), document);
        Ok(args)
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        if self.profile == Profile::DevRead {
            // The development profile has no resources and no prompts.
            match method {
                "resources/list" => return Ok(json!({"resources": []})),
                "resources/templates/list" => return Ok(json!({"resourceTemplates": []})),
                "prompts/list" => return Ok(json!({"prompts": []})),
                "resources/read" => {
                    return Err((RESOURCE_NOT_FOUND, "the read-only development profile has no resources: use its dev_ tools".into()));
                }
                "prompts/get" => return Err((INVALID_PARAMS, "the read-only development profile has no prompts".into())),
                _ => {}
            }
        }
        match method {
            "initialize" => {
                self.agent = client_name(params);
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
                let version = if SUPPORTED_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSION };
                let (capabilities, instructions) = if self.profile == Profile::DevRead {
                    (json!({"tools": {"listChanged": false}}), self.dev_instructions())
                } else {
                    (
                        json!({
                            "tools": {"listChanged": false},
                            "resources": {"subscribe": false, "listChanged": false},
                            "prompts": {"listChanged": false},
                        }),
                        format!("{INSTRUCTIONS} Backend: {}.{}", self.backend.describe(), self.roots_note()),
                    )
                };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": capabilities,
                    "serverInfo": {"name": "reissbrett", "title": "Reißbrett", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": instructions,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": self.tools()})),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).ok_or((INVALID_PARAMS, "missing tool `name` (a string)".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                if !(args.is_object() || args.is_null()) {
                    return Err((INVALID_PARAMS, "`arguments` must be an object".into()));
                }
                if self.profile == Profile::DevRead {
                    return self.call_dev(name, args);
                }
                if let Some((x, own)) = self.extension.as_mut() {
                    if own.iter().any(|n| n == name) {
                        let mut agent = AsAgent { inner: self.backend.as_mut(), agent: &self.agent };
                        return Ok(x.call(&mut agent, name, &args).to_value());
                    }
                    if x.removed().contains(&name) {
                        return Err((INVALID_PARAMS, format!("unknown tool `{name}`")));
                    }
                }
                if !crate::tools::TOOL_NAMES.contains(&name) {
                    return Err((INVALID_PARAMS, format!("unknown tool `{name}`")));
                }
                let args = match self.name_document(name, args) {
                    Ok(a) => a,
                    Err(e) => return Ok(ToolResult::error(e).to_value()),
                };
                Ok(call_tool(&mut self.as_agent(), name, &args).to_value())
            }
            "resources/list" => Ok(resources::list()),
            "resources/templates/list" => Ok(resources::templates()),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).ok_or((INVALID_PARAMS, "missing `uri` (a string)".to_string()))?;
                let v = resources::read(&mut self.as_agent(), uri).map_err(|e| match e {
                    resources::ReadError::NotFound(uri) => (RESOURCE_NOT_FOUND, format!("resource not found: {uri}")),
                    resources::ReadError::Backend(why) => (INTERNAL_ERROR, why),
                })?;
                Ok(json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": serde_json::to_string(&v).unwrap_or_default()}]}))
            }
            "prompts/list" => Ok(prompts::list()),
            "prompts/get" => {
                let name = params.get("name").and_then(Value::as_str).ok_or((INVALID_PARAMS, "missing prompt `name` (a string)".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                prompts::get(name, &args).map_err(|e| (INVALID_PARAMS, e))
            }
            "logging/setLevel" => Ok(json!({})),
            other => Err((METHOD_NOT_FOUND, format!("method not found: {other}"))),
        }
    }
}
