//! The Dev Mode handoff contract: what a person in the Inspect tab and a coding agent over MCP
//! read, from one source (RSB-168, RSB-169). Every command here only reads: it names its target
//! (layers or a page, never the selection or the page shown), says which document state it read
//! (file, branch, revision) and tells apart what is `present`, `missing` (the file says nothing),
//! `unknown`, `unsupported` (the file format cannot say it) and `notApplicable` for each block of
//! data, so nothing is guessed and no default is invented.
//!
//! - `dev.target`: resolves ids or a page to the layers that exist and those that are gone.
//! - `dev.spec`: per layer, blocks for layout, typography, appearance, tokens (the alias chain and
//!   the effective value in every mode), component and code mapping, states, notes, motion, plus
//!   the responsive intent, assets and dependencies once at the top.
//! - `dev.preview`: what a frame's layout does at another width, worked out on a copy: the
//!   document, its history and its revision stay as they were.
//! - `dev.changes`: what changed between a saved version and another version (or now), direct
//!   property changes first, then what layers inherit from changed main components and from
//!   changed variables, each with its cause.
//!
//! [`read_only_refusal`] is the allow list the read-only development profile of the MCP server
//! enforces: a command that is not on it is refused, whatever tool carries it.

use std::collections::{BTreeMap, BTreeSet};

use reissbrett_doc::{Document, NodeId, NodeKind, VariableValue};
use serde_json::{Map, Value, json};

use crate::cmd::CommandSpec;
use crate::design_context::{components_json, referenced, split, styles_json};
use crate::devcompare::{ChangeKind, PropChange, compare_docs};
use crate::inspect::node_json;
use crate::params::{get, id_of, num, string};
use crate::{Result, Session, bad, spec};

/// The format's version: fields may be added without changing it.
const VERSION: u64 = 1;
/// How deep a spec tree goes by default, and at most.
const DEFAULT_DEPTH: usize = 8;
const MAX_DEPTH: usize = 64;
/// How many layers a spec holds by default, and at most.
const DEFAULT_NODES: usize = 200;
const MAX_NODES: usize = 5_000;
/// Longest alias chain followed.
const MAX_CHAIN: usize = 16;
/// Most variables followed through aliases.
const MAX_VARIABLES: usize = 2_000;
/// Items of `dev.changes` per page by default, and at most.
const DEFAULT_PAGE: usize = 100;
const MAX_PAGE: usize = 500;
/// Layers listed as affected by one cause before the rest is counted.
const MAX_AFFECTED: usize = 50;
/// Variants listed for a component's states.
const MAX_VARIANTS: usize = 50;
/// Layers a preview lists.
const MAX_PREVIEW_LAYERS: usize = 500;

/// Block statuses: what the file says about one kind of data.
pub const PRESENT: &str = "present";
pub const MISSING: &str = "missing";
pub const UNKNOWN: &str = "unknown";
pub const UNSUPPORTED: &str = "unsupported";
pub const NOT_APPLICABLE: &str = "notApplicable";

/// The commands the read-only development profile may run: they read the document and nothing
/// else (a test checks that each is a command that doesn't edit it). Anything else is refused, so
/// a mutating command stays out of reach through `run_command`, `batch` or any other way in.
pub const READ_COMMANDS: &[&str] = &[
    "annotation.categories",
    "annotation.list",
    "branch.list",
    "codeConnect.list",
    "component.list",
    "component.search",
    "context.get",
    "context.list",
    "dev.assets",
    "dev.changes",
    "dev.compare",
    "dev.component",
    "dev.overview",
    "dev.preview",
    "dev.screen",
    "dev.spec",
    "dev.target",
    "dev.tokens",
    "devMode.measurements",
    "devResource.list",
    "doc.list",
    "icons.sets",
    "inspect.assets",
    "inspect.code",
    "inspect.componentCode",
    "inspect.contrast",
    "inspect.designContext",
    "inspect.properties",
    "inspect.readyForDev",
    "motion.evaluate",
    "motion.list",
    "node.find",
    "node.get",
    "page.list",
    "responsive.list",
    "style.list",
    "variable.list",
    "version.list",
];

/// Why the read-only development profile may not run `command` with `params`, if it may not. The
/// answer is the same wherever the command comes from.
pub fn read_only_refusal(command: &str, params: &Value) -> Option<String> {
    if !READ_COMMANDS.contains(&command) {
        return Some(format!("`{command}` isn't available in the read-only development profile: it may read the design, not change it"));
    }
    // Opens a view in the app.
    if command == "dev.compare" && get(params, "show").is_some_and(|v| v != &Value::Bool(false)) {
        return Some("`dev.compare` with `show` opens a view in the app: the development profile only reads".into());
    }
    // Reads a folder of the machine the command runs on.
    if command == "codeConnect.list" && get(params, "root").is_some() {
        return Some("`codeConnect.list` with `root` reads files on the server: the development profile reads the design only".into());
    }
    None
}

// ---------------------------------------------------------------- blocks

/// A block of data: its status, where it comes from (`origin`) and what it holds.
fn block(status: &str, origin: &str, data: Value) -> Value {
    let mut out = json!({"status": status, "origin": origin});
    if let (Some(o), Value::Object(d)) = (out.as_object_mut(), data) {
        o.extend(d);
    }
    out
}

/// A block with nothing to say: `why` is what the reader needs to know.
fn nothing(status: &str, why: &str) -> Value {
    json!({"status": status, "why": why})
}

// ---------------------------------------------------------------- target and snapshot

/// What a request names: layers or a page. The selection and the page shown are never read.
struct Target {
    source: &'static str,
    page: Option<NodeId>,
    roots: Vec<NodeId>,
    /// Named, but not in this document state.
    missing: Vec<NodeId>,
}

fn ids_param(v: &Value) -> Option<Vec<NodeId>> {
    match v {
        Value::Array(list) => list.iter().map(id_of).collect(),
        one => id_of(one).map(|i| vec![i]),
    }
}

fn target(s: &Session, cmd: &str, p: &Value) -> Result<Target> {
    let doc = s.doc()?;
    if let Some(v) = get(p, "ids").or_else(|| get(p, "id")) {
        let ids = ids_param(v).ok_or_else(|| bad(cmd, "ids: a list of layer ids (or id: one)"))?;
        let (found, missing): (Vec<NodeId>, Vec<NodeId>) = ids.into_iter().partition(|i| doc.contains(*i));
        let page = found.first().and_then(|i| doc.page_of(*i));
        return Ok(Target { source: "ids", page, roots: found, missing });
    }
    if let Some(v) = get(p, "page") {
        let by_id = id_of(v).filter(|i| doc.pages.contains(i));
        let by_name = v.as_str().and_then(|name| doc.pages.iter().copied().find(|pg| doc.node(*pg).is_some_and(|n| n.name == name)));
        let page = by_id.or(by_name).ok_or_else(|| bad(cmd, "page: no such page (an id or a name; page.list has them)"))?;
        let roots = doc.node(page).map(|n| n.children.clone()).unwrap_or_default();
        return Ok(Target { source: "page", page: Some(page), roots, missing: Vec::new() });
    }
    Err(bad(cmd, "name the layers: `ids` (or `page`). Developer reads never follow the selection or the page shown"))
}

/// What identifies the design as it is now: a hash of its pages, layers, styles, variables,
/// context and images. Who looks at it, in which tab or session, doesn't change it; the same
/// design has the same revision again (after an undo, or opened anew).
pub(crate) fn revision(doc: &Document) -> String {
    let mut value = serde_json::to_value(doc).unwrap_or(Value::Null);
    if let Some(o) = value.as_object_mut() {
        // The id counter, the page last shown and the talk about the design aren't the design.
        for key in ["next_id", "current_page", "comments", "document_colors"] {
            o.remove(key);
        }
    }
    let hash = reissbrett_format::content_hash(value.to_string().as_bytes());
    hash.get(..16).unwrap_or(&hash).to_string()
}

/// A read of a handover: it says which `revision` it read, and with `expectRevision` it is refused
/// when the design is another one by now.
pub(crate) fn at_revision(s: &mut Session, cmd: &str, p: &Value, read: fn(&mut Session, &Value) -> Result<Value>) -> Result<Value> {
    let doc = s.doc()?;
    let now = revision(doc);
    match get(p, "expectRevision") {
        None | Some(Value::Null) => {}
        Some(Value::String(want)) if *want == now => {}
        Some(Value::String(want)) => {
            return Err(bad(
                cmd,
                format!(
                    "the design changed: you expect revision {want}, `{}` is at revision {now} now. Read again what you build from (dev_overview, then dev_tokens, dev_component, dev_screen and dev_assets) and pass expectRevision \"{now}\"",
                    doc.name
                ),
            ));
        }
        Some(_) => return Err(bad(cmd, "expectRevision: the `revision` of an earlier answer")),
    }
    let mut out = read(s, p)?;
    out["revision"] = json!(now);
    Ok(out)
}

/// Which document state a read comes from: the file, its branch and where its history stands.
fn snapshot(s: &Session) -> Result<Value> {
    let ds = s.ds()?;
    let branch = ds.branch_of.as_ref().map(|(main, id)| {
        let found = s.docs.iter().find(|d| d.uid == *main).and_then(|m| m.branches.iter().find(|b| b.id == *id));
        json!({"id": id, "name": found.map(|b| b.name.clone()), "state": found.and_then(|b| serde_json::to_value(b.state).ok())})
    });
    let live = s.live_revision(ds.uid).map(|(seq, access)| json!({"seq": seq, "access": access}));
    let saved = ds.versions.last().map(|v| json!({"id": v.id, "name": v.name, "time": v.time}));
    Ok(json!({
        "document": ds.doc.name,
        // `null`: the main file.
        "branch": branch.unwrap_or(Value::Null),
        "revision": {"content": revision(&ds.doc), "live": live, "latestSavedVersion": saved, "unsavedChanges": ds.is_dirty()},
        "consistency": "one read of one document state: every block of this answer comes from it",
    }))
}

fn page_json(doc: &Document, page: Option<NodeId>) -> Value {
    match page.and_then(|p| doc.node(p).map(|n| (p, n))) {
        Some((id, n)) => json!({"id": id, "name": n.name}),
        None => Value::Null,
    }
}

fn target_json(doc: &Document, t: &Target) -> Value {
    let layers: Vec<Value> = t
        .roots
        .iter()
        .filter_map(|i| doc.node(*i))
        .map(|n| json!({"id": n.id, "name": n.name, "type": n.kind.type_name(), "page": page_json(doc, doc.page_of(n.id))}))
        .collect();
    json!({"source": t.source, "page": page_json(doc, t.page), "layers": layers, "missing": t.missing})
}

fn dev_target(s: &mut Session, p: &Value) -> Result<Value> {
    let t = target(s, "dev.target", p)?;
    let doc = s.doc()?;
    let status = if !t.missing.is_empty() {
        "missing"
    } else if t.roots.is_empty() {
        "empty"
    } else {
        "ok"
    };
    Ok(json!({"version": VERSION, "status": status, "snapshot": snapshot(s)?, "target": target_json(doc, &t)}))
}

// ---------------------------------------------------------------- tokens

/// A resolved value as a reader wants it: colours as hex, numbers as numbers.
fn effective_json(v: &VariableValue) -> Value {
    match v {
        VariableValue::Color(c) => json!(c.to_css_hex()),
        VariableValue::Number(n) => json!(n),
        VariableValue::String(s) => json!(s),
        VariableValue::Boolean(b) => json!(b),
        other => json!(other.display()),
    }
}

fn kind_of(v: &VariableValue) -> &'static str {
    match v {
        VariableValue::Alias(_) => "alias",
        VariableValue::ColorAlpha { .. } => "colorAlpha",
        VariableValue::ColorMix { .. } => "colorMix",
        _ => "value",
    }
}

/// The alias chain of variable `start` in `mode` of `collection`: each step names the variable,
/// its collection, the mode read there and what it stores. It ends at a stored value, a calculation,
/// a missing variable or a cycle.
fn chain(doc: &Document, start: &str, collection: &str, mode: &str) -> Vec<Value> {
    let vars = &doc.variables;
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut cur = start.to_string();
    while out.len() < MAX_CHAIN {
        if !seen.insert(cur.clone()) {
            out.push(json!({"variable": cur, "problem": "cycle"}));
            break;
        }
        let Some(var) = vars.get_by_id(&cur) else {
            out.push(json!({"variable": cur, "problem": "missing: the variable isn't in this file"}));
            break;
        };
        let coll = vars.collection_by_id(&var.collection);
        // The mode chosen for the first variable's collection applies where a variable has a value
        // in it; any other collection is read in its default mode.
        let chosen = if var.collection == collection && var.values.contains_key(mode) { Some(mode.to_string()) } else { None };
        let mode_id = chosen.or_else(|| coll.and_then(|c| c.default_mode().cloned()));
        let value = mode_id.as_ref().and_then(|m| var.values.get(m)).or_else(|| var.values.values().next());
        let name_of = |id: &str| vars.get_by_id(id).map(|v| v.name.clone()).unwrap_or_else(|| id.to_string());
        out.push(json!({
            "variable": var.id,
            "name": var.name,
            "collection": coll.map(|c| c.name.clone()),
            "mode": mode_id.as_ref().and_then(|m| coll.and_then(|c| c.mode_by_id(m))).map(|m| m.name.clone()),
            "kind": value.map(kind_of),
            "stored": value.map(|v| v.display_with(&name_of)),
        }));
        match value {
            Some(VariableValue::Alias(next)) => cur = next.clone(),
            _ => break,
        }
    }
    out
}

/// One variable: for each mode of its collection the alias chain and the effective value.
fn token_json(doc: &Document, id: &str) -> Value {
    let vars = &doc.variables;
    let Some(var) = vars.get_by_id(id) else {
        return json!({"status": MISSING, "why": "a layer is bound to it, but it isn't in this file"});
    };
    let coll = vars.collection_by_id(&var.collection);
    let modes: Vec<Value> = coll
        .map(|c| c.modes.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let chosen = BTreeMap::from([(var.collection.clone(), m.id.clone())]);
            json!({
                "mode": m.name,
                "modeId": m.id,
                "chain": chain(doc, id, &var.collection, &m.id),
                "effective": vars.resolve(id, &chosen).as_ref().map(effective_json),
            })
        })
        .collect();
    let mut out = json!({
        "status": PRESENT,
        "origin": "file variable",
        "name": var.name,
        "collection": coll.map(|c| c.name.clone()),
        "type": var.kind,
        "scopes": var.scopes,
        "modes": modes,
    });
    if !var.code_syntax.is_empty() {
        out["codeName"] = json!(var.code_syntax);
    }
    if !var.description.is_empty() {
        out["description"] = json!(var.description);
    }
    out
}

// ---------------------------------------------------------------- one layer

const LAYOUT_KEYS: &[&str] = &[
    "x",
    "y",
    "width",
    "height",
    "absoluteBounds",
    "rotation",
    "sizing",
    "constraints",
    "layout",
    "gridCell",
    "minWidth",
    "maxWidth",
    "minHeight",
    "maxHeight",
    "cornerRadius",
    "cornerSmoothing",
    "clip",
];
const TEXT_KEYS: &[&str] = &[
    "characters",
    "fontFamily",
    "fontStyle",
    "fontWeight",
    "fontSize",
    "lineHeight",
    "letterSpacing",
    "textAlign",
    "textAlignVertical",
    "textAutoResize",
    "textCase",
    "textDecoration",
    "paragraphSpacing",
    "paragraphIndent",
    "maxLines",
    "fontVariations",
];
const LOOK_KEYS: &[&str] = &["fills", "strokes", "strokeWeight", "strokeAlign", "effects", "blend", "opacity", "visible"];

/// The keys of `all` named in `keys`, moved out.
fn take(all: &mut Map<String, Value>, keys: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    for k in keys {
        if let Some(v) = all.remove(*k) {
            out.insert((*k).to_string(), v);
        }
    }
    out
}

/// What a read of one spec used, to join at the top.
#[derive(Default)]
struct Used {
    variables: BTreeSet<String>,
    styles: BTreeSet<String>,
    components: BTreeSet<NodeId>,
    placed: BTreeSet<NodeId>,
    nodes: usize,
    left_out: usize,
    cut_by_depth: bool,
}

/// The tokens block: the variables and styles bound on the layer.
fn tokens_block(doc: &Document, n: &reissbrett_doc::Node, used: &mut Used) -> Value {
    let mut bindings = Vec::new();
    for (field, id) in &n.bound {
        used.variables.insert(id.clone());
        let name = doc.variables.get_by_id(id).map(|v| v.name.clone());
        bindings.push(json!({"field": field, "variable": id, "name": name}));
    }
    let refs = &n.styles;
    let mut styles = Vec::new();
    for (kind, id) in [("fill", &refs.fill), ("stroke", &refs.stroke), ("effect", &refs.effect), ("grid", &refs.grid), ("text", &refs.text)] {
        if let Some(id) = id {
            used.styles.insert(id.clone());
            let name = doc.styles.iter().find(|s| s.id == *id).map(|s| s.name.clone());
            styles.push(json!({"kind": kind, "style": id, "name": name}));
        }
    }
    if bindings.is_empty() && styles.is_empty() {
        return nothing(MISSING, "no variable or style is bound to this layer: its values are literal");
    }
    block(PRESENT, "file variables and styles", json!({"bindings": bindings, "styles": styles}))
}

/// The component block, with the code mapping said outright, also when there is none.
fn component_block(doc: &Document, n: &reissbrett_doc::Node, used: &mut Used) -> Value {
    let (main, role) = match &n.kind {
        NodeKind::Instance { component, .. } => (Some(*component), "instance"),
        NodeKind::Component { .. } => (Some(n.id), "component"),
        NodeKind::ComponentSet { .. } => (None, "set"),
        _ => {
            return match n.source {
                Some(src) => block(PRESENT, "inherited", json!({"role": "layer in an instance", "mirrors": src, "overrides": n.overrides})),
                None => nothing(NOT_APPLICABLE, "not a component, a set or an instance"),
            };
        }
    };
    if let Some(owner) = crate::code_connect::owner(doc, n.id) {
        used.components.insert(owner);
    }
    let main_node = main.and_then(|m| doc.node(m));
    let set = main.and_then(|m| crate::components::variant_set(doc, m)).or(if role == "set" { Some(n.id) } else { None });
    let mapping = match crate::code_connect::owner(doc, n.id).and_then(|o| doc.node(o)) {
        Some(owner) if !owner.code_links.is_empty() => {
            json!({"status": PRESENT, "origin": "code connection", "links": owner.code_links.iter().map(crate::code_connect::link_fields).collect::<Vec<_>>()})
        }
        _ => nothing(MISSING, "no code component is connected to this component"),
    };
    let mut data = json!({
        "role": role,
        "main": main_node.map(|m| json!({"id": m.id, "name": m.name})),
        "set": set.and_then(|s| doc.node(s)).map(|s| json!({"id": s.id, "name": s.name})),
        "codeMapping": mapping,
    });
    if let NodeKind::Instance { props, .. } = &n.kind {
        data["properties"] = json!(props);
        data["overrides"] = json!(n.overrides);
    }
    if let Some(m) = main_node {
        data["variant"] = json!(crate::components::variant_props(&m.name));
    }
    block(PRESENT, "file components", data)
}

/// The states block: the variants of the component's set that differ in a `State` property.
fn states_block(doc: &Document, n: &reissbrett_doc::Node) -> Value {
    let main = match &n.kind {
        NodeKind::Instance { component, .. } => Some(*component),
        NodeKind::Component { .. } => Some(n.id),
        NodeKind::ComponentSet { .. } => None,
        _ => return nothing(NOT_APPLICABLE, "only components, sets and instances have states"),
    };
    let set = match main {
        Some(m) => crate::components::variant_set(doc, m),
        None => Some(n.id),
    };
    let Some(set) = set else { return nothing(MISSING, "the component has no variants, so no states are documented") };
    let options = crate::components::variant_options(doc, set);
    let Some((key, values)) = options.iter().find(|(k, _)| k.eq_ignore_ascii_case("state")) else {
        let names: Vec<&String> = options.iter().map(|(k, _)| k).collect();
        return json!({"status": MISSING, "why": "the set has no `State` variant property", "variantProperties": names});
    };
    let variants: Vec<Value> = doc
        .node(set)
        .map(|s| s.children.to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| doc.node(c))
        .filter(|c| matches!(c.kind, NodeKind::Component { .. }))
        .take(MAX_VARIANTS)
        .map(|c| json!({"id": c.id, "name": c.name, "properties": crate::components::variant_props(&c.name)}))
        .collect();
    block(PRESENT, "file variants", json!({"property": key, "values": values, "variants": variants}))
}

/// The prototype block: what the layer does when the viewer clicks, hovers or presses it, and
/// which screen it goes to. A layer with no interaction has nothing to build.
fn prototype_block(doc: &Document, n: &reissbrett_doc::Node) -> Value {
    let list = crate::handover::interactions_on(doc, n.id);
    if list.is_empty() {
        return nothing(NOT_APPLICABLE, "no interaction starts on this layer");
    }
    block(PRESENT, "prototype interactions", json!({"interactions": list}))
}

/// The notes block: annotations, dev resources and the handoff status.
fn notes_block(doc: &Document, n: &reissbrett_doc::Node) -> Value {
    let annotations: Vec<Value> = n.annotations.iter().enumerate().map(|(i, a)| crate::annotations::annotation_json(doc, n.id, i, a)).collect();
    let resources = crate::dev_resources::list_json(doc, n.id);
    let has_resources = resources.as_array().is_some_and(|r| !r.is_empty());
    let status = serde_json::to_value(n.dev_status).unwrap_or(Value::Null);
    if annotations.is_empty() && !has_resources && n.dev_note.is_empty() && n.dev_status.is_none() {
        return nothing(MISSING, "no annotation, dev resource, note or handoff status on this layer");
    }
    block(
        PRESENT,
        "annotations and dev resources",
        json!({"annotations": annotations, "resources": resources, "devStatus": status, "changedSinceReady": n.dev_changed, "devNote": n.dev_note}),
    )
}

/// The motion block: the keyframes of every clip that animates the layer, as the timeline stores
/// them. A description in an annotation is a note (see `notes`), not motion.
fn motion_block(doc: &Document, id: NodeId) -> Value {
    let mut tracks = Vec::new();
    for clip in &doc.motion {
        for t in clip.tracks.iter().filter(|t| t.node == id) {
            let first = t.keyframes.first();
            let last = t.keyframes.last();
            tracks.push(json!({
                "clip": {"id": clip.id, "name": clip.name, "durationMs": clip.duration, "looping": clip.looping},
                "property": t.property,
                "state": doc.motion_track_state(t).id(),
                "from": first.map(|k| serde_json::to_value(k.value).unwrap_or(Value::Null)),
                "to": last.map(|k| serde_json::to_value(k.value).unwrap_or(Value::Null)),
                "startMs": first.map(|k| k.time),
                "durationMs": first.zip(last).map(|(a, b)| b.time.saturating_sub(a.time)),
                "keyframes": t.keyframes,
            }));
        }
    }
    if tracks.is_empty() {
        return nothing(MISSING, "no motion clip animates this layer: nothing is documented");
    }
    block(
        PRESENT,
        "timeline",
        json!({
            "tracks": tracks,
            "stagger": nothing(UNSUPPORTED, "the file has no stagger between layers"),
            "reducedMotion": nothing(UNSUPPORTED, "the file stores no reduced-motion alternative for a clip"),
        }),
    )
}

/// Layer `id` and, to `depth`, what is under it, while the cap holds.
fn layer(doc: &Document, id: NodeId, depth: usize, cap: usize, used: &mut Used) -> Option<Value> {
    let n = doc.node(id)?;
    used.nodes += 1;
    used.placed.insert(id);
    let Value::Object(mut all) = node_json(doc, id, 0) else { return None };
    let mut layout = take(&mut all, LAYOUT_KEYS);
    let derived = split(doc, n, &mut layout);
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("name".into(), json!(n.name));
    out.insert("type".into(), json!(n.kind.type_name()));
    out.insert(
        "layout".into(),
        block(
            PRESENT,
            "explicit and derived",
            json!({"units": {"length": "px (page units)", "rotation": "degrees"}, "explicit": layout, "derived": derived}),
        ),
    );
    let typography = if n.kind.text().is_some() {
        let t = take(&mut all, TEXT_KEYS);
        block(PRESENT, "explicit", json!({"units": {"fontSize": "px"}, "values": t}))
    } else {
        nothing(NOT_APPLICABLE, "not a text layer")
    };
    out.insert("typography".into(), typography);
    out.insert("appearance".into(), block(PRESENT, "explicit", json!({"values": take(&mut all, LOOK_KEYS)})));
    out.insert("tokens".into(), tokens_block(doc, n, used));
    out.insert("component".into(), component_block(doc, n, used));
    out.insert("states".into(), states_block(doc, n));
    out.insert("prototype".into(), prototype_block(doc, n));
    out.insert("notes".into(), notes_block(doc, n));
    out.insert("motion".into(), motion_block(doc, id));
    if n.children.is_empty() {
        return Some(Value::Object(out));
    }
    if depth == 0 {
        used.cut_by_depth = true;
        out.insert("childCount".into(), json!(n.children.len()));
        return Some(Value::Object(out));
    }
    let mut children = Vec::new();
    for c in &n.children {
        if used.nodes >= cap {
            used.left_out += 1;
            continue;
        }
        children.extend(layer(doc, *c, depth - 1, cap, used));
    }
    if children.len() < n.children.len() {
        out.insert("childCount".into(), json!(n.children.len()));
    }
    out.insert("children".into(), Value::Array(children));
    Some(Value::Object(out))
}

/// A whole-number parameter within `0..=max`.
fn limit_param(cmd: &str, p: &Value, key: &str, default: usize, max: usize) -> Result<usize> {
    match get(p, key) {
        None => Ok(default),
        Some(_) => match num(p, key).filter(|v| *v >= 0.0 && v.fract() == 0.0) {
            Some(v) => Ok((v as usize).min(max)),
            None => Err(bad(cmd, format!("{key}: a whole number"))),
        },
    }
}

fn dev_spec(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.spec";
    let t = target(s, cmd, p)?;
    let depth = limit_param(cmd, p, "depth", DEFAULT_DEPTH, MAX_DEPTH)?;
    let cap = limit_param(cmd, p, "maxNodes", DEFAULT_NODES, MAX_NODES)?.max(1);
    let snap = snapshot(s)?;
    let sources = crate::provenance::sources(s);
    let doc = s.doc()?;
    let mut used = Used::default();
    let mut nodes = Vec::new();
    for id in &t.roots {
        if used.nodes >= cap {
            used.left_out += 1;
            continue;
        }
        nodes.extend(layer(doc, *id, depth, cap, &mut used));
    }
    let (joined, complete) = referenced(doc, &used.variables, &used.styles, MAX_VARIABLES);
    let mut tokens = Map::new();
    for id in &joined {
        tokens.insert(id.clone(), token_json(doc, id));
    }
    let mut missing = Vec::new();
    let responsive = crate::responsive::context(doc, &t.roots);
    if responsive["explicit"] != true {
        missing.push(json!({"what": "responsive behaviour", "status": MISSING, "why": "the file stores no breakpoints and no screen-size marks for this target: observed behaviour (dev.preview) is not intent"}));
    }
    for gone in &t.missing {
        missing.push(
            json!({"what": "layer", "id": gone, "status": MISSING, "why": "not in this document state: deleted, or in another file or branch"}),
        );
    }
    let found = crate::devinspect::assets(doc, &t.roots);
    let assets: Vec<&crate::devinspect::Asset> = found.iter().filter(|a| used.placed.contains(&a.id)).collect();
    let assets_block = if assets.is_empty() {
        nothing(MISSING, "no export settings, icons or images in this target")
    } else {
        json!({"status": PRESENT, "origin": "export settings and icons", "items": assets})
    };
    let styles = styles_json(doc, &used.styles, &mut missing);
    let mut out = json!({
        "version": VERSION,
        "snapshot": snap,
        "target": {"source": t.source, "page": page_json(doc, t.page), "ids": t.roots, "layers": used.nodes},
        "nodes": nodes,
        "tokens": tokens,
        "styles": styles,
        "components": components_json(doc, &sources, &used.components),
        "responsive": responsive,
        "assets": assets_block,
        "missing": missing,
    });
    if used.left_out > 0 || used.cut_by_depth || !complete {
        out["truncated"] = json!({
            "layersLeftOut": used.left_out,
            "depth": used.cut_by_depth,
            "maxNodes": cap,
            "variablesComplete": complete,
            "hint": "call again with the ids of the parts you need",
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- preview

/// A layer's box in its parent, as the preview reports it.
fn preview_box(doc: &Document, id: NodeId) -> Value {
    let c = doc.frame_relative(id).as_coeffs();
    match doc.node(id) {
        Some(n) => json!({"id": id, "name": n.name, "x": c[4], "y": c[5], "width": n.width, "height": n.height}),
        None => Value::Null,
    }
}

fn dev_preview(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.preview";
    let id = get(p, "id").and_then(id_of).ok_or_else(|| bad(cmd, "id: the frame to preview (a layer id)"))?;
    let width = num(p, "width").filter(|w| *w >= 1.0 && *w <= 20_000.0).ok_or_else(|| bad(cmd, "width: pixels, from 1 to 20000"))?;
    let snap = snapshot(s)?;
    let doc = s.doc()?;
    let node = doc.node(id).ok_or_else(|| bad(cmd, format!("no layer {id}")))?;
    if !node.kind.is_frame_like() {
        return Err(bad(cmd, "preview a frame, a component or a section"));
    }
    let height = match num(p, "height") {
        Some(h) if (1.0..=20_000.0).contains(&h) => h,
        Some(_) => return Err(bad(cmd, "height: pixels, from 1 to 20000")),
        None => node.height,
    };
    // A copy: the session's document, its history and its revision are never touched.
    let before: Document = doc.clone();
    let mut after: Document = before.clone();
    let hugs_width = after.node(id).is_some_and(|n| n.child_layout.sizing_h != reissbrett_doc::Sizing::Fixed);
    if hugs_width && let Some(n) = after.node_mut(id) {
        n.child_layout.sizing_h = reissbrett_doc::Sizing::Fixed;
    }
    crate::cmd::props::resize_node(&mut after, id, width, height)?;
    crate::normalize(&mut after, &before);
    let subtree: Vec<NodeId> = after.subtree(id).into_iter().take(MAX_PREVIEW_LAYERS).collect();
    let mut layers = Vec::new();
    let mut overflowing = Vec::new();
    for i in &subtree {
        let (Some(b), Some(a)) = (before.node(*i), after.node(*i)) else { continue };
        let moved = (a.width - b.width).abs() > 1e-6 || (a.height - b.height).abs() > 1e-6 || before.frame_relative(*i) != after.frame_relative(*i);
        layers.push(json!({"id": i, "name": a.name, "designed": preview_box(&before, *i), "atWidth": preview_box(&after, *i), "changed": moved}));
        if let Some(parent) = a.parent.and_then(|pid| after.node(pid)).filter(|_| *i != id) {
            let c = after.frame_relative(*i).as_coeffs();
            if parent.kind.is_frame_like() && (c[4] + a.width > parent.width + 1e-6 || c[5] + a.height > parent.height + 1e-6 || c[4] < -1e-6) {
                overflowing.push(json!(i));
            }
        }
    }
    Ok(json!({
        "version": VERSION,
        "snapshot": snap,
        "frame": {"id": id, "name": node.name, "designedWidth": node.width, "designedHeight": node.height},
        "preview": {"width": width, "height": height, "isolated": true, "documentChanged": false},
        "observed": {
            "kind": "observed",
            "note": "what the layout and constraints do at this width; observed behaviour, not stated intent",
            "layers": layers,
            "overflowing": overflowing,
            "truncated": subtree.len() >= MAX_PREVIEW_LAYERS,
        },
        "documentedIntent": crate::responsive::context(doc, &[id]),
    }))
}

// ---------------------------------------------------------------- changes

/// The override group a changed property belongs to, when it can be told.
fn override_group_of(c: &PropChange) -> Option<&'static str> {
    match c.section {
        "Fills" => Some("fills"),
        "Strokes" => Some("strokes"),
        "Effects" => Some("effects"),
        "Typography" => Some("textStyle"),
        _ => match c.property.as_str() {
            "name" => Some("name"),
            "visibility" => Some("visible"),
            "text" => Some("characters"),
            "opacity" | "blend" => Some("opacity"),
            "corner radius" => Some("corners"),
            "width" | "height" => Some("size"),
            "gap" => Some("gap"),
            p if p.starts_with("padding") => Some("padding"),
            _ => None,
        },
    }
}

fn layer_ref(doc: &Document, id: NodeId) -> Value {
    json!({"id": id, "name": doc.node(id).map(|n| n.name.clone())})
}

/// The main component a layer belongs to: itself if it is one, else its nearest component above.
fn main_of_layer(doc: &Document, id: NodeId) -> Option<NodeId> {
    std::iter::once(id).chain(doc.ancestors(id)).find(|i| doc.node(*i).is_some_and(|n| matches!(n.kind, NodeKind::Component { .. })))
}

/// What the layers of instances take from the layers of changed main components: for each direct
/// change inside a main component, the instances that mirror the layer, split into those that
/// follow it and those that override the property.
fn inherited_from_masters(after: &Document, direct: &[(NodeId, Vec<PropChange>)], scope: &Option<BTreeSet<NodeId>>) -> Vec<Value> {
    let mut mirrors: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for n in after.nodes() {
        if let Some(src) = n.source {
            mirrors.entry(src).or_default().push(n.id);
        }
    }
    let mut out = Vec::new();
    for (layer_id, changes) in direct {
        // A change inside an instance is that instance's own override, not an edit of a main.
        if crate::components::inside_instance(after, *layer_id) {
            continue;
        }
        let Some(comp) = main_of_layer(after, *layer_id) else { continue };
        for c in changes {
            let group = override_group_of(c);
            let mut follow = Vec::new();
            let mut overridden = Vec::new();
            // A change to the component itself reaches its instances; one to a layer inside it, the
            // layers that mirror it.
            let reached: Vec<NodeId> =
                if *layer_id == comp { crate::components::instances_of(after, comp) } else { mirrors.get(layer_id).cloned().unwrap_or_default() };
            for m in &reached {
                let Some(mn) = after.node(*m) else { continue };
                if scope.as_ref().is_some_and(|s| !s.contains(m)) {
                    continue;
                }
                let inst = if *layer_id == comp {
                    Some(*m)
                } else {
                    after.ancestors(*m).into_iter().find(|a| after.node(*a).is_some_and(|x| matches!(x.kind, NodeKind::Instance { .. })))
                };
                let entry = json!({"layer": layer_ref(after, *m), "instance": inst.map(|i| layer_ref(after, i))});
                match group {
                    Some(g) if mn.overrides.contains(g) => overridden.push(entry),
                    _ => follow.push(entry),
                }
            }
            if follow.is_empty() && overridden.is_empty() {
                continue;
            }
            out.push(json!({
                "kind": "master",
                "cause": {
                    "component": layer_ref(after, comp),
                    "layer": layer_ref(after, *layer_id),
                    "property": c.property,
                    "before": c.before,
                    "after": c.after,
                    "text": c.text,
                },
                "affectedCount": follow.len(),
                "affected": follow.iter().take(MAX_AFFECTED).collect::<Vec<_>>(),
                "keepOwnValue": overridden.iter().take(MAX_AFFECTED).collect::<Vec<_>>(),
                "keepOwnValueCount": overridden.len(),
                "overrideCheck": if group.is_some() { "by override group" } else { "unmapped property: overrides could not be checked" },
            }));
        }
    }
    out
}

/// The effective value of `id` in `mode`, as text.
fn effective_text(doc: &Document, id: &str, collection: &str, mode: &str) -> Option<Value> {
    let chosen = BTreeMap::from([(collection.to_string(), mode.to_string())]);
    doc.variables.resolve(id, &chosen).as_ref().map(effective_json)
}

/// The variables whose value changed between two documents, and the layers bound to them. A
/// variable changes directly (its stored value) or through an alias it follows.
fn inherited_from_variables(before: &Document, after: &Document, direct_ids: &BTreeSet<NodeId>, scope: &Option<BTreeSet<NodeId>>) -> Vec<Value> {
    let mut bound: BTreeMap<String, Vec<(NodeId, String)>> = BTreeMap::new();
    for n in after.nodes() {
        for (field, var) in &n.bound {
            bound.entry(var.clone()).or_default().push((n.id, field.clone()));
        }
    }
    let mut out = Vec::new();
    for var in &after.variables.variables {
        let Some(old) = before.variables.get_by_id(&var.id) else { continue };
        let Some(coll) = after.variables.collection_by_id(&var.collection) else { continue };
        let mut modes = Vec::new();
        let mut stored_changed = false;
        for m in &coll.modes {
            let (was, now) = (effective_text(before, &var.id, &var.collection, &m.id), effective_text(after, &var.id, &var.collection, &m.id));
            if was != now {
                modes.push(json!({"mode": m.name, "before": was, "after": now}));
            }
            if old.values.get(&m.id) != var.values.get(&m.id) {
                stored_changed = true;
            }
        }
        if modes.is_empty() {
            continue;
        }
        let users: Vec<&(NodeId, String)> =
            bound.get(&var.id).into_iter().flatten().filter(|(i, _)| scope.as_ref().is_none_or(|s| s.contains(i))).collect();
        let affected: Vec<Value> = users
            .iter()
            .take(MAX_AFFECTED)
            .map(|(i, field)| json!({"layer": layer_ref(after, *i), "field": field, "alsoChangedDirectly": direct_ids.contains(i)}))
            .collect();
        out.push(json!({
            "kind": "token",
            "cause": {
                "variable": {"id": var.id, "name": var.name, "collection": coll.name},
                "via": if stored_changed { "its own value" } else { "an alias it follows" },
                "modes": modes,
            },
            "affectedCount": users.len(),
            "affected": affected,
        }));
    }
    out
}

/// The layers of `ids` and everything under them in `doc`.
fn within(doc: &Document, ids: &[NodeId]) -> BTreeSet<NodeId> {
    ids.iter().flat_map(|i| doc.subtree(*i)).collect()
}

fn version_json(v: &reissbrett_format::Version) -> Value {
    json!({"id": v.id, "name": v.name, "time": v.time})
}

fn dev_changes(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.changes";
    let limit = limit_param(cmd, p, "limit", DEFAULT_PAGE, MAX_PAGE)?.max(1);
    let offset = match get(p, "cursor") {
        None => 0,
        Some(v) => v
            .as_str()
            .and_then(|c| c.parse::<usize>().ok())
            .or_else(|| v.as_u64().map(|n| n as usize))
            .ok_or_else(|| bad(cmd, "cursor: the `nextCursor` of an earlier answer"))?,
    };
    let ds = s.ds()?;
    let known: Vec<String> = ds.versions.iter().map(|v| v.id.clone()).collect();
    // On a shared file an empty history is the rule, not an oversight: say what to use instead.
    let why = if known.is_empty() && s.joined_as_guest(ds.uid) {
        format!(". {} Use the `revision` of dev_overview to notice changes.", crate::cmd::file::SHARED_HAS_NO_VERSIONS)
    } else {
        String::new()
    };
    let find = |key: &str, id: &str| -> Result<(Value, std::sync::Arc<Document>)> {
        let v = ds.versions.iter().find(|v| v.id == id).ok_or_else(|| {
            bad(
                cmd,
                format!(
                    "{key}: no saved version `{id}` in this file (version.list has: {}). It is not replaced by another baseline{why}",
                    known.join(", ")
                ),
            )
        })?;
        Ok((version_json(v), crate::cmd::file::read_version(v)?))
    };
    let base_id = string(p, "base")
        .ok_or_else(|| bad(cmd, format!("base: the saved version to compare from (version.list has: {}){why}", known.join(", "))))?;
    let (base_info, before) = find("base", &base_id)?;
    let (to_info, after): (Value, std::sync::Arc<Document>) = match string(p, "to") {
        Some(id) => find("to", &id)?,
        None => (json!({"current": snapshot(s)?}), ds.doc.clone()),
    };
    let t = if get(p, "ids").is_some() || get(p, "id").is_some() || get(p, "page").is_some() { Some(target(s, cmd, p)?) } else { None };
    // The scope: layers under the named roots, as they are in either document.
    let scope: Option<BTreeSet<NodeId>> = t.as_ref().map(|t| {
        let mut set = within(&after, &t.roots);
        set.extend(within(&before, &t.roots));
        set
    });
    let cmp = compare_docs(&before, &after);
    let mut items: Vec<Value> = Vec::new();
    let mut direct: Vec<(NodeId, Vec<PropChange>)> = Vec::new();
    let mut direct_ids: BTreeSet<NodeId> = BTreeSet::new();
    for c in cmp.changes.iter().filter(|c| scope.as_ref().is_none_or(|s| s.contains(&c.id))) {
        direct_ids.insert(c.id);
        if c.change == ChangeKind::Changed {
            direct.push((c.id, c.properties.clone()));
        }
        items.push(json!({
            "kind": "direct",
            "layer": {"id": c.id, "name": c.name, "type": c.type_name},
            "change": c.change,
            "layers": c.layers,
            "properties": c.properties,
        }));
    }
    let masters = inherited_from_masters(&after, &direct, &scope);
    let tokens = inherited_from_variables(&before, &after, &direct_ids, &scope);
    let counts = json!({"direct": items.len(), "viaMaster": masters.len(), "viaToken": tokens.len()});
    items.extend(masters);
    items.extend(tokens);
    let total = items.len();
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).collect();
    let next = (offset + page.len() < total).then(|| (offset + page.len()).to_string());
    let ready: Vec<Value> = crate::devinspect::dev_items(&after, None, None)
        .into_iter()
        .filter(|i| scope.as_ref().is_none_or(|s| s.contains(&i.id)))
        .map(|i| json!({"id": i.id, "name": i.name, "status": i.status, "changedSinceMarked": i.changed}))
        .collect();
    let scope_json = match &t {
        Some(t) => target_json(&after, t),
        None => json!({"source": "document"}),
    };
    Ok(json!({
        "version": VERSION,
        "snapshot": snapshot(s)?,
        "base": base_info,
        "target": to_info,
        "scope": scope_json,
        "counts": counts,
        "total": total,
        "items": page,
        "nextCursor": next,
        "readiness": {
            "layers": ready,
            "note": "the status the file holds now; it is not bound to a reviewed revision, and `changedSinceMarked` compares with the copy kept when the layer first changed after it was marked",
        },
        "limits": [
            "a variable bound only through a shared style is not traced to its layers",
            "a layer renamed or moved is matched by id: a copy under a new id counts as removed and added",
        ],
        "truncated": cmp.truncated,
    }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "dev.target",
            "Resolve Developer Mode target",
            "{ids? | id? | page? (an id or a name)}  which of the named layers exist in this document state, and which document state that is (file, branch, revision); never the selection → {version, status: ok|missing|empty, snapshot, target {source, page, layers, missing}}",
            false,
            dev_target
        ),
        spec!(
            "dev.spec",
            "Developer Mode spec",
            "{ids? | id? | page?, depth? (default 8), maxNodes? (default 200)}  the structured handoff of the named layers (never the selection): per layer blocks layout, typography, appearance, tokens, component (with code mapping), states, notes, motion, each {status: present|missing|unknown|unsupported|notApplicable, origin, …}; tokens once at the top with the alias chain and the effective value in every mode → {version, snapshot, target, nodes, tokens, styles, components, responsive, assets, missing, truncated?}",
            false,
            dev_spec
        ),
        spec!(
            "dev.preview",
            "Preview at a width",
            "{id (a frame), width, height?}  what the frame's auto layout, wrapping and constraints do at another width, worked out on a copy: the document, its history and its revision don't change → {version, snapshot, frame, preview, observed {layers [{id, name, designed, atWidth, changed}], overflowing}, documentedIntent}",
            false,
            dev_preview
        ),
        spec!(
            "dev.changes",
            "Changes since a version",
            "{base (a version id from version.list), to? (another version id; default the document now), ids? | page? (limit to those layers), limit? (default 100), cursor?}  what changed: direct property changes, then what layers inherit from changed main components (those that follow it, those that keep their own value) and from changed variables, each with its cause → {version, snapshot, base, target, counts, total, items [{kind: direct|master|token, …}], nextCursor?, readiness, limits}",
            false,
            dev_changes
        ),
    ]
}

#[cfg(test)]
#[path = "handoff_tests.rs"]
mod tests;
