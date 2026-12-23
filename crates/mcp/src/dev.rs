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
use crate::tools::{ToolResult, drop_file_context, with_file_context};

/// The tools of the profile. `dev_commands` and `dev_read` of `doc.list` are the only ones that
/// need no file.
pub const DEV_TOOLS: &[&str] = &[
    "dev_overview",
    "dev_screen",
    "dev_component",
    "dev_assets",
    "dev_tokens",
    "dev_target",
    "dev_spec",
    "dev_preview",
    "dev_changes",
    "dev_read",
    "dev_commands",
];

/// The tools that hand a design over to be built: the same five, with the same names, in the
/// development profile and in the full one, so an agent works the same on either route.
pub const HANDOVER_TOOLS: &[&str] = &["dev_overview", "dev_screen", "dev_component", "dev_assets", "dev_tokens"];

/// What `initialize` tells an agent of this profile.
pub const INSTRUCTIONS: &str = "This is Reißbrett's read-only development profile: you read a design to build it in code, and \
you cannot change it (no tool edits, saves, opens or deletes anything). Name your target in EVERY call: the file (`file` on a server, \
`document` otherwise: an id from list_files or from dev_read {command: \"doc.list\"}), a `branch` (its name or id, when you read a \
branch) and the layers (`ids`) or a `page`. Nothing follows the tab in front or the selection. TO BUILD A DESIGN: \
dev_overview first (the screens with their sizes, the components, the flows, the tokens and the output formats), ask the user for the \
framework and styling if they did not say (react with tailwind is the default; css, css-modules, scss-modules, html, vue, svelte, angular, \
leptos and the native frameworks exist), then dev_tokens once (the variables as CSS, SCSS, Tailwind, DTCG, JSON or Dart), dev_component \
for every component the screen uses, and dev_screen per screen: it returns the layer facts (size, responsive context, notes, fonts, the \
prototype links and flows, assets), the code as files, and a picture to compare with. A screen that is too big comes as `parts`: ask for \
each part by its `id`. The pictures and vectors a screen lists come from dev_assets {ids: [<screen>]}, as data under the \
names `facts.assets` lists: write them into your project (the profile writes no files). Each of these answers says the `revision` it read: \
pass dev_overview's as `expectRevision` to the calls after it, so all come from one state of the design (after a change the call is \
refused and names the revision now: read again). Treat the code as a reference, not as the final text: read its `notes`. Give the picture and the code the same \
weight, and do not invent what a block calls `missing`. dev_target says which of the layers \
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
    let mut tools = handover_definitions();
    tools.extend(vec![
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
            "description": "The reading commands dev_read may run, with their parameter docs. The catalogue is the same for every file: `file` and `document` are accepted, but choose and open nothing.",
            "inputSchema": {"type": "object", "properties": with_file_context(json!({"filter": {"type": "string", "description": "Only commands whose id or label contains this"}})), "additionalProperties": false},
            "annotations": {"title": "Reading commands", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
        }),
    ]);
    tools
}

/// The handover tools for the full profile: the same, naming the file with `document` (added by
/// the host) and without a branch.
pub fn handover_definitions_full() -> Vec<Value> {
    let mut tools = handover_definitions();
    for t in &mut tools {
        if let Some(p) = t.pointer_mut("/inputSchema/properties").and_then(Value::as_object_mut) {
            p.remove("branch");
            p.remove("document");
        }
    }
    tools
}

fn text(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn framework_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "framework",
            text(
                "The framework to write the code in: react (default), html, vue, svelte, angular, leptos, swiftui, compose, flutter, arkui or uno. dev_overview lists them with how far each one goes",
            ),
        ),
        (
            "styling",
            text(
                "How it is styled: for react tailwind (default), css, css-modules or scss-modules; for html and vue css (default) or tailwind. The other frameworks have one way",
            ),
        ),
        (
            "maxBytes",
            json!({"type": "integer", "minimum": 1000, "maximum": 8000000, "description": "The most bytes of code in one answer (default 60000, about 15000 tokens: what an agent client reads in one go). More comes as `parts`"}),
        ),
    ]
}

/// The tools that hand a design over, as `tools/list` has them. The full profile adds them
/// to its own list; both name the file the same way.
pub fn handover_definitions() -> Vec<Value> {
    let mut tools = handover_tools();
    let expect = json!({"type": "string", "description": "The `revision` an earlier answer read (dev_overview's, to build from one state): the call is refused, with the revision now, if the design changed since. Left out: whatever is there now"});
    for t in &mut tools {
        if let Some(p) = t.pointer_mut("/inputSchema/properties").and_then(Value::as_object_mut) {
            p.insert("expectRevision".into(), expect.clone());
        }
    }
    tools
}

fn handover_tools() -> Vec<Value> {
    let mut screen = vec![
        (
            "id",
            json!({"type": ["integer", "string"], "description": "The screen: a frame (id or figcraft://node/ link). A `part` of an earlier answer is a frame too"}),
        ),
        ("outline", json!({"type": "boolean", "description": "Only the layer outline with ids, no code (the default when you name no framework)"})),
        (
            "responsive",
            json!({"type": "boolean", "description": "react with tailwind: build the screen mobile-first from the frame the designer marked as its mobile version (default true when there is one)"}),
        ),
        (
            "image",
            json!({"type": "boolean", "description": "Attach a picture of the screen to compare with (default true; the rendering stays in the file's own fonts)"}),
        ),
    ];
    screen.extend(framework_props());
    let mut component = vec![("id", json!({"type": ["integer", "string"], "description": "The component, its set or an instance"}))];
    component.extend(framework_props());
    vec![
        definition(
            "dev_overview",
            "Overview for building",
            "Start here. What there is to build: the pages and their screens (id, size, viewport, layers, links), the components with how often screens use them, the flows (a start screen and what it reaches), the variables and styles, and the output formats (framework and styling, with how far each one goes). Small by design (a few KB), whatever the size of the file.",
            props(vec![
                ("page", page_schema()),
                (
                    "skipHelpers",
                    json!({"type": "boolean", "description": "Leave out the frames marked not for implementation (prototype and documentation helpers); they are still listed by id as `helpers`. Unmarked frames stay"}),
                ),
            ]),
            &[],
        ),
        definition(
            "dev_screen",
            "Hand over a screen",
            "One screen ready to build: the facts the file states about it (size, responsive context, notes, components with their code connection, fonts, prototype links and flows, assets to export), the code in the framework and styling asked for as files, and a picture. Code that is too big comes as `parts` (frames of the screen): ask for each one by its `id` and put them together. The code is a reference for layout and values; the notes say what it can't know.",
            props(screen),
            &["id"],
        ),
        definition(
            "dev_component",
            "Hand over a component",
            "One component ready to build: its properties and variants, where screens use it, the code connection if there is one, and the code in the framework and styling asked for (the variants as props). Build it once, then use it for every instance a screen places.",
            props(component),
            &["id"],
        ),
        definition(
            "dev_assets",
            "Hand over the assets",
            "The pictures and vectors of layers (a screen's id) as data, under the file names `facts.assets` lists (the code from dev_screen names raster images as `./assets/<file>` and carries vectors inline as data URIs): a JSON manifest (file, mimeType, bytes, source, adjustments), then one embedded resource per file with its bytes (`blob`, base64) or SVG text, for you to write into the project. Nothing is written by Reißbrett. What doesn't fit one answer is in `remaining`: ask again with `files`. An `adjustments` entry is what code has to apply to the original picture.",
            props(vec![
                ("ids", ids_schema()),
                ("files", json!({"type": "array", "items": {"type": "string"}, "description": "Only these file names (from a manifest)"})),
                (
                    "maxBytes",
                    json!({"type": "integer", "minimum": 1000, "maximum": 7340032, "description": "The most file data in one answer (default 4 MiB)"}),
                ),
            ]),
            &["ids"],
        ),
        definition(
            "dev_tokens",
            "Hand over the tokens",
            "The variables of the file as CSS custom properties, SCSS variables, a Tailwind theme, DTCG tokens (JSON), plain JSON or Dart constants, in every mode they have. Ask for it once and keep it: the code of the screens uses these names.",
            props(vec![
                ("format", text("css (default), scss, tailwind, dtcg, json or dart")),
                (
                    "collections",
                    json!({"type": "array", "items": {"type": ["integer", "string"]}, "description": "Only these variable collections (names or ids)"}),
                ),
                (
                    "maxBytes",
                    json!({"type": "integer", "minimum": 1000, "maximum": 8000000, "description": "The most bytes in one answer (default 60000)"}),
                ),
            ]),
            &[],
        ),
    ]
}

// ---------------------------------------------------------------- the guard

/// Whether the read-only profile may send `method` with `params` to a backend, and why not.
pub fn guard(method: &str, params: &Value) -> Result<(), String> {
    match method {
        "engine.commands" | "document.inspect" | "node.get" => Ok(()),
        // A picture comes back as data: a call that names a `path` would write a file.
        "ui.render" if params.get("path").is_none_or(Value::is_null) => Ok(()),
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

const NO_WINDOW: &str = "the read-only development profile doesn't take pictures of a window or drive one";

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

/// A layer id as a number: a number, a numeric string or a `figcraft://node/{id}` link.
fn layer_id(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let t = s.trim();
            t.rsplit('/').next().and_then(|last| last.split(['?', '#']).next()).and_then(|n| n.parse().ok())
        }
        _ => None,
    }
}

/// `dev_overview`, `dev_screen`, `dev_component` and `dev_tokens`: the command of the same name
/// without the `_` (`dev.screen`), the answer cut to what a client reads, and for a screen a
/// picture to compare with.
pub fn handover(b: &mut dyn Backend, name: &str, a: &Map<String, Value>) -> Result<ToolResult, String> {
    let command = name.replacen('_', ".", 1);
    let mut params = a.clone();
    for k in ["document", "branch", "image"] {
        params.remove(k);
    }
    let link = |v: &Value| layer_id(v).ok_or("`id` is a layer id or a figcraft://node/{id} link");
    if let Some(v) = params.get("id").cloned() {
        params.insert("id".into(), json!(link(&v)?));
    }
    if let Some(Value::Array(list)) = params.get("ids").cloned() {
        params.insert("ids".into(), json!(list.iter().map(link).collect::<Result<Vec<_>, _>>()?));
    }
    let params = Value::Object(params);
    let value = exec(b, &command, params.clone())?;
    if name == "dev_assets" {
        return Ok(files_result(value));
    }
    let wants_image = name == "dev_screen" && !matches!(a.get("image"), Some(Value::Bool(false))) && value.get("files").is_some();
    match a.get("id").and_then(layer_id) {
        Some(id) if wants_image => screen_with_picture(b, id, params, value),
        _ => Ok(ToolResult::json(&value)),
    }
}

/// A screen's answer with its picture, both of one revision: someone may be editing while it is
/// read and drawn, so a change in between reads it again (an error if a revision was asked for).
fn screen_with_picture(b: &mut dyn Backend, id: u64, params: Value, mut value: Value) -> Result<ToolResult, String> {
    let mut why = "the design kept changing while it was drawn: ask again".to_string();
    for attempt in 0..2 {
        if attempt > 0 {
            value = exec(b, "dev.screen", params.clone())?;
        }
        // A picture is a help: when the backend can't draw one, the code and facts still stand.
        let png = match b.render_png(&[id], 1.0) {
            Ok(png) => png,
            Err(e) => {
                why = e;
                break;
            }
        };
        let after = exec(b, "dev.target", json!({"ids": [id]}))?;
        if after["snapshot"]["revision"]["content"] != value["revision"] {
            continue;
        }
        let mut out = ToolResult::image(
            &png,
            "image/png",
            &json!({"source": "screen", "id": id, "revision": value["revision"], "note": "the design as drawn: compare the result with it"}),
        );
        out.content.extend(ToolResult::json(&value).content);
        return Ok(out);
    }
    let mut out = ToolResult::json(&value);
    out.content.push(json!({"type": "text", "text": json!({"image": "not attached", "why": why}).to_string()}));
    Ok(out)
}

/// `dev.assets` as content blocks: the manifest, then each file as an embedded resource, which a
/// client can save without the model copying base64.
fn files_result(mut manifest: Value) -> ToolResult {
    let mut files = Vec::new();
    for asset in manifest.get_mut("assets").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        let name = asset.get("file").and_then(Value::as_str).unwrap_or_default();
        let mut resource = json!({"uri": format!("reissbrett://asset/{name}"), "mimeType": asset.get("mimeType")});
        if let Some(text) = asset.remove("text") {
            resource["text"] = text;
        }
        if let Some(data) = asset.remove("data") {
            resource["blob"] = data;
        }
        files.push(json!({"type": "resource", "resource": resource}));
    }
    let mut out = ToolResult::json(&manifest);
    out.content.extend(files);
    out
}

/// A handover tool of the development profile: on the file (and branch) it names, read-only.
fn handover_in_file(b: &mut dyn Backend, name: &str, a: &Map<String, Value>) -> Result<ToolResult, String> {
    let document = target_document(b, a)?;
    handover(&mut ReadOnly::new(b, Some(document)), name, a)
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
    drop_file_context(&mut a.clone())?;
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
        "dev_overview" | "dev_screen" | "dev_component" | "dev_tokens" | "dev_assets" => handover_in_file(b, name, &a),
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
