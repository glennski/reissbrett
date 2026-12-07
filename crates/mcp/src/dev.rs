//! The read-only development profile (RSB-165, RSB-166, RSB-168, RSB-169): the tools a coding agent
//! reads a design with, and nothing that changes it.
//!
//! Three layers keep it read-only, so a mistake in one does not open the others:
//!
//! 1. `tools/list` offers only the tools here (and the host's own read-only ones): no
//!    `run_command`, `batch`, `create_node`, `set_properties`, `open_file`, `save_file`, `undo` or
//!    any tool of a UI.
//! 2. [`ReadOnly`] wraps the backend of every call: it passes `engine.commands`,
//!    `document.inspect`, `node.get` and `engine.execute` of a command on the engine's allow list
//!    ([`reissbrett_engine::handoff::READ_COMMANDS`]); every other control-channel method and
//!    command is refused, whichever tool asked.
//! 3. The host admits the connection with read access only (the server's `mcp.dev` scope and its
//!    view-only link to the file), so a command that slipped past is still refused by the file.
//!
//! Every tool names its target in each call: the file (`document`, or `file` on the server), the
//! `branch` if any, and the layers or page. Nothing follows the tab in front or the selection, so
//! two agents, or an agent and a person, never read each other's state.

use reissbrett_engine::handoff::{READ_COMMANDS, read_only_refusal};
use serde_json::{Map, Value, json};

use crate::backend::Backend;
use crate::tools::ToolResult;

/// The tools of the profile. `dev_commands` and `dev_read` of `doc.list` are the only ones that
/// need no file.
pub const DEV_TOOLS: &[&str] = &["dev_target", "dev_spec", "dev_preview", "dev_changes", "dev_read", "dev_commands"];

/// What `initialize` tells an agent of this profile.
pub const INSTRUCTIONS: &str = "This is Reißbrett's read-only development profile: you read a design to build it in code, and \
you cannot change it (no tool edits, saves, opens or deletes anything). Name your target in EVERY call: the file (`file` on a server, \
`document` otherwise: an id from list_files or from dev_read {command: \"doc.list\"}), a `branch` (its name or id, when you read a \
branch) and the layers (`ids`) or a `page`. Nothing follows the tab in front or the selection. dev_target says which of the layers \
you named exist and which file state (branch, revision) answers. dev_spec returns, per layer, blocks for layout, typography, \
appearance, tokens (the alias chain and the value in every mode), component with its code mapping, states, notes and motion: each \
block has a `status` of present, missing (the file says nothing: do not invent it), unknown, unsupported (the file format cannot say \
it) or notApplicable. dev_preview shows what a frame's layout does at another width, on a copy that leaves the file as it is; it is \
observed behaviour, not intent (`documentedIntent` holds the intent the file states). dev_changes lists what changed since a saved \
version (dev_read {command: \"version.list\"}): direct changes first, then what instances inherit from changed main components and \
what layers inherit from changed variables, each with its cause; it reports the status marked for development but does not bind it \
to a reviewed revision. dev_read runs one other reading command (dev_commands lists them).";

/// The shared targeting arguments' schemas.
fn document_schema() -> Value {
    json!({"description": "The open file to read: its `id` from dev_read {command: \"doc.list\"}. Required in every call that reads a file (on a server, use `file`)"})
}

fn branch_schema() -> Value {
    json!({"type": "string", "description": "The branch of the file to read, by name or id (dev_read {command: \"branch.list\"}). It must be open in this session: the profile opens nothing. Left out: the file itself"})
}

fn ids_schema() -> Value {
    json!({"type": "array", "items": {"type": ["integer", "string"]}, "description": "The layers to read (ids, or figcraft://node/ links). Never the selection"})
}

fn page_schema() -> Value {
    json!({"type": ["integer", "string"], "description": "Read the layers on this page instead (its id or name). Never the page shown"})
}

fn definition(name: &str, title: &str, description: &str, mut properties: Map<String, Value>, required: &[&str]) -> Value {
    properties.insert("document".into(), document_schema());
    properties.insert("branch".into(), branch_schema());
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
        "annotations": {"title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
    })
}

fn props(items: Vec<(&str, Value)>) -> Map<String, Value> {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn integer(description: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": description})
}

/// The tool definitions of the profile, as `tools/list` has them.
pub fn tool_definitions() -> Vec<Value> {
    vec![
        definition(
            "dev_target",
            "Resolve target",
            "Which of the layers you name exist in this file state, and which state answers (file, branch, revision). Call it first: a layer that is gone is reported, never replaced.",
            props(vec![("ids", ids_schema()), ("page", page_schema())]),
            &[],
        ),
        definition(
            "dev_spec",
            "Structured spec",
            "The structured development spec of layers or a page: per layer the blocks layout, typography, appearance, tokens, component (with code mapping), states, notes and motion, each with a `status` (present, missing, unknown, unsupported, notApplicable) and its `origin`; the tokens once at the top with the alias chain and the effective value in every mode; styles, components, responsive intent, assets and what is missing. A block that is `missing` is not a default: do not make one up. A big spec is cut (`truncated` says how): ask again for the parts you need.",
            props(vec![
                ("ids", ids_schema()),
                ("page", page_schema()),
                ("depth", integer("How many levels of children (default 8)")),
                ("maxNodes", integer("Most layers in the answer (default 200)")),
                ("maxBytes", integer("Fewest-bytes budget for the answer (default 400000): the spec is cut to fit")),
            ]),
            &[],
        ),
        definition(
            "dev_preview",
            "Preview at a width",
            "What a frame's auto layout, wrapping and constraints do at another width, worked out on a copy: the file, its history and its revision stay as they are. Observed behaviour, not intent: `documentedIntent` holds what the file states about responsive design.",
            props(vec![
                ("id", json!({"type": ["integer", "string"], "description": "The frame, component or section to preview"})),
                ("width", json!({"type": "number", "minimum": 1, "maximum": 20000, "description": "Pixels"})),
                ("height", json!({"type": "number", "minimum": 1, "maximum": 20000, "description": "Pixels (default the designed height)"})),
            ]),
            &["id", "width"],
        ),
        definition(
            "dev_changes",
            "Changes since a version",
            "What changed in the file since a saved version (`base`, an id from dev_read {command: \"version.list\"}) and another one (`to`) or now: direct property changes, then what layers inherit from changed main components (those that follow and those that keep their own value) and from changed variables, each with its cause, plus the layers' development status. A baseline that does not exist is refused, never replaced by another. Page through with `cursor`.",
            props(vec![
                ("base", json!({"type": "string", "description": "The saved version to compare from"})),
                ("to", json!({"type": "string", "description": "The saved version to compare with (default the file now)"})),
                ("ids", ids_schema()),
                ("page", page_schema()),
                ("limit", integer("Items per page (default 100)")),
                ("cursor", json!({"type": "string", "description": "`nextCursor` of the earlier answer"})),
            ]),
            &["base"],
        ),
        definition(
            "dev_read",
            "Read command",
            &format!(
                "Run one reading command of the design file with its parameters (dev_commands has their docs). Available: {}. Any other command is refused.",
                READ_COMMANDS.join(", ")
            ),
            props(vec![
                ("command", json!({"type": "string", "enum": READ_COMMANDS, "description": "A reading command id"})),
                ("params", json!({"type": "object", "description": "The command's parameters"})),
            ]),
            &["command"],
        ),
        json!({
            "name": "dev_commands",
            "title": "Reading commands",
            "description": "The reading commands dev_read may run, with their parameter docs.",
            "inputSchema": {"type": "object", "properties": {"filter": {"type": "string", "description": "Only commands whose id or label contains this"}}, "additionalProperties": false},
            "annotations": {"title": "Reading commands", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
        }),
    ]
}

// ---------------------------------------------------------------- the guard

/// Whether the read-only profile may send `method` with `params` to a backend, and why not.
pub fn guard(method: &str, params: &Value) -> Result<(), String> {
    match method {
        "engine.commands" | "document.inspect" | "node.get" => Ok(()),
        "engine.execute" => {
            let command = params.get("command").and_then(Value::as_str).ok_or("engine.execute: `command` is required")?;
            let inner = params.get("params").cloned().unwrap_or(Value::Null);
            match read_only_refusal(command, &inner) {
                Some(why) => Err(why),
                None => Ok(()),
            }
        }
        other => {
            Err(format!("`{other}` isn't available in the read-only development profile: it may read the design, not change it or drive a window"))
        }
    }
}

/// A backend that passes only what [`guard`] allows, and names `document` in every call it makes.
pub struct ReadOnly<'a> {
    inner: &'a mut dyn Backend,
    document: Option<Value>,
}

impl<'a> ReadOnly<'a> {
    pub fn new(inner: &'a mut dyn Backend, document: Option<Value>) -> Self {
        Self { inner, document }
    }
}

const NO_WINDOW: &str = "the read-only development profile doesn't take pictures or drive a window";

impl Backend for ReadOnly<'_> {
    fn call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        guard(method, &params)?;
        if let (Some(document), Some(o)) = (&self.document, params.as_object_mut()) {
            o.insert("document".into(), document.clone());
        }
        self.inner.call(method, params)
    }

    fn has_ui(&self) -> bool {
        false
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn render_png(&mut self, _: &[u64], _: f64) -> Result<Vec<u8>, String> {
        Err(NO_WINDOW.into())
    }

    fn screenshot_png(&mut self) -> Result<Vec<u8>, String> {
        Err(NO_WINDOW.into())
    }

    fn window_png(&mut self, _: u64) -> Result<Vec<u8>, String> {
        Err(NO_WINDOW.into())
    }
}

fn exec(b: &mut dyn Backend, command: &str, params: Value) -> Result<Value, String> {
    b.call("engine.execute", json!({"command": command, "params": params}))
}

// ---------------------------------------------------------------- targets

const NAME_THE_FILE: &str = "name the file to read: `file` (an id from list_files) on a server, else `document` (an id from dev_read {command: \"doc.list\"}). Reads never follow the tab in front";

/// The tab of branch `branch` (a name or an id) of the file `document`, which has to be open: the
/// profile opens no tab, so a branch that isn't open is said so instead of reading the main file.
fn branch_document(b: &mut dyn Backend, document: &Value, branch: &str) -> Result<Value, String> {
    let wanted = branch.trim();
    let list = exec(&mut ReadOnly::new(b, Some(document.clone())), "branch.list", json!({}))?;
    let all = list.as_array().cloned().unwrap_or_default();
    let by_id: Vec<&Value> = all.iter().filter(|e| e.get("id").and_then(Value::as_str) == Some(wanted)).collect();
    let found: Vec<&Value> =
        if by_id.is_empty() { all.iter().filter(|e| e.get("name").and_then(Value::as_str) == Some(wanted)).collect() } else { by_id };
    let names: Vec<String> = all.iter().filter_map(|e| e.get("name").and_then(Value::as_str)).map(str::to_string).collect();
    let entry = match found.as_slice() {
        [one] => *one,
        [] => {
            return Err(format!(
                "no branch `{wanted}` on this file (it has: {}). The main file is not read in its place",
                if names.is_empty() { "none".into() } else { names.join(", ") }
            ));
        }
        _ => return Err(format!("more than one branch is called `{wanted}`: use its id (dev_read {{command: \"branch.list\"}})")),
    };
    let index = entry.get("index").and_then(Value::as_u64).ok_or_else(|| {
        format!("branch `{wanted}` isn't open in this session, and the read-only profile opens nothing: open it first (in the app, or with a tool that may). The main file is not read in its place")
    })?;
    let docs = exec(&mut ReadOnly::new(b, None), "doc.list", json!({}))?;
    docs.as_array()
        .and_then(|d| d.iter().find(|x| x.get("index").and_then(Value::as_u64) == Some(index)))
        .and_then(|x| x.get("id").cloned())
        .ok_or_else(|| format!("the tab of branch `{wanted}` is gone: ask again"))
}

/// The `document` a call reads: the one it names, or the tab of its branch.
fn target_document(b: &mut dyn Backend, a: &Map<String, Value>) -> Result<Value, String> {
    let document = a.get("document").filter(|d| !d.is_null()).cloned().ok_or(NAME_THE_FILE)?;
    match a.get("branch") {
        None | Some(Value::Null) => Ok(document),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(document),
        Some(Value::String(s)) => branch_document(b, &document, s),
        Some(_) => Err("`branch` must be a branch's name or id (a string)".into()),
    }
}

// ---------------------------------------------------------------- tools

/// What a spec may weigh in bytes unless `maxBytes` says otherwise.
const DEFAULT_BYTES: usize = 400_000;

fn wire_size(v: &Value) -> usize {
    serde_json::to_string(v).map(|s| s.len()).unwrap_or(0)
}

fn dev_command(b: &mut dyn Backend, command: &str, a: &Map<String, Value>) -> Result<ToolResult, String> {
    let document = target_document(b, a)?;
    let budget = match a.get("maxBytes") {
        None | Some(Value::Null) => DEFAULT_BYTES,
        Some(v) => v.as_u64().filter(|n| *n >= 1_000).map(|n| n as usize).ok_or("`maxBytes` must be a whole number of at least 1000")?,
    };
    let mut params = a.clone();
    for k in ["document", "branch", "maxBytes"] {
        params.remove(k);
    }
    let mut ro = ReadOnly::new(b, Some(document));
    loop {
        let value = exec(&mut ro, command, Value::Object(params.clone()))?;
        if command != "dev.spec" || wire_size(&value) <= budget {
            return Ok(ToolResult::json(&value));
        }
        // Fewer layers until it fits what the client can read.
        let layers = value.get("target").and_then(|t| t.get("layers")).and_then(Value::as_u64).unwrap_or(0);
        if layers <= 1 {
            return Err(format!("one layer's spec is larger than {budget} bytes: ask for a smaller `depth` or raise `maxBytes`"));
        }
        params.insert("maxNodes".into(), json!(layers / 2));
    }
}

fn dev_read(b: &mut dyn Backend, a: &Map<String, Value>) -> Result<ToolResult, String> {
    let command = a.get("command").and_then(Value::as_str).ok_or("`command` is required (a string)")?;
    let params = match a.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(p @ Value::Object(_)) => p.clone(),
        Some(_) => return Err("`params` must be an object".into()),
    };
    // The same check the backend makes, for a message that names the way out.
    if let Some(why) = read_only_refusal(command, &params) {
        return Err(why);
    }
    // Listing the open files needs none; every other read names its file.
    let document = if command == "doc.list" { None } else { Some(target_document(b, a)?) };
    let mut ro = ReadOnly::new(b, document);
    exec(&mut ro, command, params).map(|v| ToolResult::json(&v))
}

fn dev_commands(b: &mut dyn Backend, a: &Map<String, Value>) -> Result<ToolResult, String> {
    let filter = match a.get("filter") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.to_lowercase(),
        Some(_) => return Err("`filter` must be a string".into()),
    };
    let all = ReadOnly::new(b, None).call("engine.commands", json!({}))?;
    let list: Vec<Value> = all
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c.get("id").and_then(Value::as_str).is_some_and(|id| READ_COMMANDS.contains(&id)))
                .filter(|c| {
                    let text = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or_default().to_lowercase();
                    filter.is_empty() || text("id").contains(&filter) || text("label").contains(&filter)
                })
                .map(|c| json!({"id": c.get("id"), "label": c.get("label"), "params": c.get("params")}))
                .collect()
        })
        .unwrap_or_default();
    Ok(ToolResult::json(&json!({"commands": list})))
}

/// Refuse an argument the tool doesn't have (a misspelt name must not be ignored).
fn refuse_unknown(name: &str, a: &Map<String, Value>) -> Result<(), String> {
    let defs = tool_definitions();
    let schema = defs.iter().find(|t| t.get("name").and_then(Value::as_str) == Some(name)).and_then(|t| t.pointer("/inputSchema/properties"));
    let Some(Value::Object(known)) = schema else { return Ok(()) };
    let unknown: Vec<String> = a.keys().filter(|k| !known.contains_key(*k)).map(|k| format!("`{k}`")).collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let takes: Vec<&str> = known.keys().map(String::as_str).collect();
    Err(format!("{name}: unknown argument {} (it takes {})", unknown.join(", "), takes.join(", ")))
}

/// Run one tool of the profile on `b`. Every failure is an `isError` result.
pub fn call_tool(b: &mut dyn Backend, name: &str, args: &Value) -> ToolResult {
    let a = match args {
        Value::Object(o) => o.clone(),
        Value::Null => Map::new(),
        _ => return ToolResult::error("`arguments` must be an object"),
    };
    if let Err(e) = refuse_unknown(name, &a) {
        return ToolResult::error(e);
    }
    let r = match name {
        "dev_target" => dev_command(b, "dev.target", &a),
        "dev_spec" => dev_command(b, "dev.spec", &a),
        "dev_preview" => dev_command(b, "dev.preview", &a),
        "dev_changes" => dev_command(b, "dev.changes", &a),
        "dev_read" => dev_read(b, &a),
        "dev_commands" => dev_commands(b, &a),
        other => Err(format!("unknown tool `{other}` (tools/list has: {})", DEV_TOOLS.join(", "))),
    };
    r.unwrap_or_else(ToolResult::error)
}

#[cfg(test)]
#[path = "dev_tests.rs"]
mod tests;
