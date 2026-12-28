//! Where a component comes from, and the library-first search (RSB-69).
//!
//! Everything here is read from the document's library records and the libraries themselves,
//! never guessed from names. What can't be told says `unknown`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use reissbrett_doc::{Document, NodeId, NodeKind, PublishedLibrary};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::component::describe_props;
use crate::components::{variant_props, variant_set};
use crate::library::{asset_folder, asset_root, find_link, library_source, local_components};
use crate::library_server::is_server_link;
use crate::params::{get, string};
use crate::{EngineError, Result, bad};

/// Most candidates a search lists on each side by default, and at most.
const LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;
/// Most variants listed for one set.
const MAX_VARIANTS: usize = 40;
/// Most similar components named when a new one is made.
const MAX_SIMILAR: usize = 5;

/// An enabled library as far as it can be read now.
pub(crate) struct Source {
    name: String,
    lib: Option<Arc<PublishedLibrary>>,
    /// `ready` | `offline` (the last version fetched stands in) | `unavailable` | `notChecked` |
    /// `waiting`.
    status: &'static str,
    detail: Option<String>,
}

impl Source {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn status(&self) -> &'static str {
        self.status
    }

    /// The library as far as it could be read.
    pub(crate) fn library(&self) -> Option<&PublishedLibrary> {
        self.lib.as_deref()
    }
}

pub(crate) type Sources = BTreeMap<String, Source>;

/// The enabled libraries of the active document, by id. A library file is read (again when it
/// changed); a team library's server is asked only when you added or checked it here (#1097).
pub(crate) fn sources(s: &mut Session) -> Sources {
    let links = s.doc().map(|d| d.libraries.enabled.clone()).unwrap_or_default();
    let mut out = Sources::new();
    for l in links {
        let server = is_server_link(&l.path);
        let cached = server && s.libraries.cached(&l.path).is_some();
        let read = if server && !cached && !s.library_allowed(&l.path) {
            Err(("notChecked", "its server hasn't been asked on this computer (library.check)".to_string()))
        } else {
            match s.load_library(&l.path) {
                Ok(lib) if lib.manifest.id == l.id => Ok(lib),
                Ok(lib) => Err(("unavailable", format!("the file now holds another library (\"{}\")", lib.manifest.name))),
                Err(EngineError::Waiting) => Err(("waiting", "asking its server; try again".to_string())),
                Err(e) => Err(("unavailable", e.to_string())),
            }
        };
        let source = match read {
            Ok(lib) => {
                let stale = s.libraries.stale(&l.path).map(str::to_string);
                Source { name: l.name, lib: Some(lib), status: if stale.is_some() { "offline" } else { "ready" }, detail: stale }
            }
            Err((status, detail)) => Source { name: l.name, lib: None, status, detail: Some(detail) },
        };
        out.insert(l.id, source);
    }
    out
}

/// Where component, set, variant or instance `id` comes from; `Null` for any other layer.
/// Without `sources` (inspection, which reads no library) no update status is given.
pub(crate) fn of(doc: &Document, sources: Option<&Sources>, id: NodeId) -> Value {
    let Some(n) = doc.node(id) else { return Value::Null };
    match &n.kind {
        NodeKind::Instance { component, .. } => {
            if !doc.contains(*component) {
                return json!({"kind": "instance", "origin": "unknown", "mainMissing": true});
            }
            let main = of(doc, sources, *component);
            json!({"kind": "instance", "origin": main["origin"].clone(), "main": main})
        }
        NodeKind::Component { description, .. } | NodeKind::ComponentSet { description } => {
            let set = variant_set(doc, id);
            let kind = match (&n.kind, set) {
                (NodeKind::ComponentSet { .. }, _) => "componentSet",
                (_, Some(_)) => "variant",
                _ => "component",
            };
            let mut out = json!({"kind": kind, "id": id, "name": n.name});
            let mut guideline = description.clone();
            if let Some(set) = set.and_then(|s| doc.node(s)) {
                out["set"] = json!({"id": set.id, "name": set.name});
                out["variant"] = json!(variant_props(&n.name));
                if guideline.is_empty()
                    && let NodeKind::ComponentSet { description } = &set.kind
                {
                    guideline = description.clone();
                }
            }
            if !guideline.is_empty() {
                out["description"] = json!(guideline);
            }
            origin(doc, sources, id, &mut out);
            out
        }
        _ => Value::Null,
    }
}

/// The compact form inspection gives every component and instance layer.
pub(crate) fn brief(doc: &Document, id: NodeId) -> Value {
    let v = of(doc, None, id);
    let main = if v["kind"] == "instance" { &v["main"] } else { &v };
    let mut out = json!({"origin": v["origin"]});
    for k in ["library", "key", "published", "mainMissing"] {
        if let Some(x) = main.get(k).or_else(|| v.get(k)) {
            out[k] = x.clone();
        }
    }
    out
}

/// `origin` and what goes with it, for the component or set `id`.
fn origin(doc: &Document, sources: Option<&Sources>, id: NodeId, out: &mut Value) {
    if !doc.is_remote(id) {
        out["origin"] = json!("local");
        let root = asset_root(doc, id).unwrap_or(id);
        // Whether this file offers it as a library: a design system component, not a part of one
        // screen or feature.
        let asset = doc.published.as_ref().and_then(|p| p.manifest.component(root)).filter(|a| a.published);
        out["published"] = json!(asset.is_some());
        if let Some(a) = asset {
            out["publishedVersion"] = json!(a.version);
        }
        return;
    }
    let found = library_source(doc, id).zip(asset_root(doc, id).and_then(|r| doc.libraries.import_of(r)));
    let Some(((lid, key), record)) = found else {
        out["origin"] = json!("unknown");
        out["why"] = json!("a library copy with no link to its library (it came with an imported file)");
        out["readOnly"] = json!(true);
        return;
    };
    let link = doc.libraries.link(lid);
    out["origin"] = json!("library");
    out["library"] = json!({"id": lid, "name": link.map(|l| l.name.clone())});
    out["key"] = json!(key);
    out["version"] = json!(record.version);
    out["readOnly"] = json!(true);
    let Some(sources) = sources else { return };
    let (status, detail) = match sources.get(lid) {
        _ if link.is_none() => ("notEnabled", None),
        None => ("unavailable", None),
        Some(Source { lib: Some(lib), status, detail, .. }) => {
            let update = match lib.manifest.component(record.key) {
                None => "removedFromLibrary",
                Some(a) => {
                    out["latestVersion"] = json!(a.version);
                    if a.version > record.version { "updateAvailable" } else { "current" }
                }
            };
            if *status == "offline" {
                out["offline"] = json!(detail);
            }
            (update, None)
        }
        Some(source) => (source.status, source.detail.clone()),
    };
    out["status"] = json!(status);
    if let Some(d) = detail {
        out["error"] = json!(d);
    }
}

/// The words of a name or a query, lowercase.
fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Names layers get by themselves say nothing about what a component is.
const DEFAULT_WORDS: &[&str] = &["component", "frame", "group", "rectangle", "layer", "copy"];

fn name_words(name: &str) -> BTreeSet<String> {
    words(name).into_iter().filter(|w| !w.chars().all(|c| c.is_ascii_digit()) && !DEFAULT_WORDS.contains(&w.as_str())).collect()
}

/// What a query is matched against, for one component or set.
struct Candidate {
    /// Its name and folders' words.
    name: String,
    /// Description, property names, values.
    more: String,
    properties: Vec<Value>,
    variants: Vec<Value>,
    description: String,
    folder: Vec<String>,
}

fn candidate(doc: &Document, id: NodeId) -> Option<Candidate> {
    let n = doc.node(id)?;
    let description = match &n.kind {
        NodeKind::Component { description, .. } | NodeKind::ComponentSet { description } => description.clone(),
        _ => return None,
    };
    let (folder, _) = asset_folder(doc, id);
    let properties: Vec<Value> = describe_props(doc, id)["properties"].as_array().cloned().unwrap_or_default();
    let mut more = format!("{description} {}", folder.join(" "));
    for p in &properties {
        for v in std::iter::once(&p["name"]).chain(p["options"].as_array().into_iter().flatten()) {
            more.push(' ');
            more.push_str(v.as_str().unwrap_or_default());
        }
    }
    let variants = match n.kind {
        NodeKind::ComponentSet { .. } => n
            .children
            .iter()
            .filter_map(|c| doc.node(*c))
            .take(MAX_VARIANTS)
            .map(|c| json!({"id": c.id, "name": c.name, "variant": variant_props(&c.name)}))
            .collect(),
        _ => Vec::new(),
    };
    Some(Candidate { name: n.name.to_lowercase(), more: more.to_lowercase(), properties, variants, description, folder })
}

impl Candidate {
    /// How well it matches (lower is better); `None` when it doesn't.
    fn score(&self, query: &str, terms: &BTreeSet<String>, wanted: &[(String, Option<String>)]) -> Option<u8> {
        for (name, value) in wanted {
            let p = self.properties.iter().find(|p| p["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))?;
            if let Some(value) = value
                && let Some(options) = p["options"].as_array()
                && !options.iter().any(|o| o.as_str().is_some_and(|o| o.eq_ignore_ascii_case(value)))
            {
                return None;
            }
        }
        if !terms.iter().all(|t| self.name.contains(t) || self.more.contains(t)) {
            return None;
        }
        Some(if !query.is_empty() && self.name == query {
            0
        } else if terms.iter().all(|t| self.name.contains(t)) {
            1
        } else {
            2
        })
    }

    fn describe(self, out: &mut Value) {
        if !self.description.is_empty() {
            out["description"] = json!(self.description);
        }
        if !self.folder.is_empty() {
            out["folder"] = json!(self.folder);
        }
        if !self.properties.is_empty() {
            out["properties"] = json!(self.properties);
        }
        if !self.variants.is_empty() {
            out["variants"] = json!(self.variants);
        }
    }
}

/// `component.search`: library candidates and local candidates, apart.
pub(crate) fn search(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "component.search";
    let query = string(p, "query").unwrap_or_default().trim().to_lowercase();
    let terms = words(&query);
    let wanted: Vec<(String, Option<String>)> = match get(p, "properties") {
        None => Vec::new(),
        Some(Value::Object(o)) => o.iter().map(|(k, v)| (k.clone(), v.as_str().map(str::to_string))).collect(),
        Some(_) => return Err(bad(cmd, "`properties` must be an object {name: value or null}")),
    };
    let limit = match get(p, "limit") {
        None => LIMIT,
        Some(v) => v.as_u64().filter(|n| (1..=MAX_LIMIT as u64).contains(n)).ok_or_else(|| bad(cmd, "`limit`: 1 to 100"))? as usize,
    };
    let sources = sources(s);
    let page = s.page()?;
    let doc = s.doc()?;
    let only = match string(p, "library") {
        None => None,
        Some(v) if v == "local" => Some(None),
        Some(v) => {
            let link = find_link(doc, &v).ok_or_else(|| bad(cmd, format!("no enabled library `{v}` (library.list shows them)")))?;
            Some(Some(link.id.clone()))
        }
    };

    let mut library: Vec<(u8, String, Value)> = Vec::new();
    for (lid, source) in &sources {
        let Some(lib) = &source.lib else { continue };
        if only.as_ref().is_some_and(|o| o.as_ref() != Some(lid)) {
            continue;
        }
        for asset in lib.manifest.components.iter().filter(|a| a.published) {
            let Some(c) = candidate(&lib.doc, asset.id) else { continue };
            let Some(score) = c.score(&query, &terms, &wanted) else { continue };
            let kind = if asset.set { "componentSet" } else { "component" };
            let mut v =
                json!({"library": {"id": lid, "name": source.name}, "key": asset.id, "name": asset.name, "kind": kind, "version": asset.version});
            let record = doc.libraries.components.iter().find(|r| r.library == *lid && r.key == asset.id && doc.contains(r.root));
            // Variants are placed by their key: the library's ids, not this file's.
            c.describe(&mut v);
            for x in v.get_mut("variants").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(o) = x.as_object_mut()
                    && let Some(key) = o.remove("id")
                {
                    o.insert("key".into(), key);
                }
            }
            if let Some(r) = record {
                let status = if asset.version > r.version { "updateAvailable" } else { "current" };
                v["imported"] = json!({"component": r.root, "version": r.version, "status": status});
            }
            library.push((score, asset.name.to_lowercase(), v));
        }
    }
    // Copies already here whose library can't be read: still reusable.
    let unreadable = |lid: &str| sources.get(lid).is_none_or(|s| s.lib.is_none());
    let store = doc.library_store().and_then(|s| doc.node(s)).map(|n| n.children.clone()).unwrap_or_default();
    for root in store {
        let record = doc.libraries.import_of(root);
        let lid = record.map(|r| r.library.as_str());
        if lid.is_some_and(|l| !unreadable(l)) || only.as_ref().is_some_and(|o| o.as_deref() != lid) {
            continue;
        }
        let Some(c) = candidate(doc, root) else { continue };
        let Some(score) = c.score(&query, &terms, &wanted) else { continue };
        let name = c.name.clone();
        let mut v = of(doc, Some(&sources), root);
        v["component"] = json!(root);
        c.describe(&mut v);
        library.push((score, name, v));
    }

    let mut local: Vec<(u8, bool, String, Value)> = Vec::new();
    if only.as_ref().is_none_or(Option::is_none) {
        for id in local_components(doc) {
            let Some(c) = candidate(doc, id) else { continue };
            let Some(score) = c.score(&query, &terms, &wanted) else { continue };
            let name = c.name.clone();
            let mut v = of(doc, Some(&sources), id);
            let on = doc.page_of(id);
            v["page"] = json!(on.and_then(|p| doc.node(p)).map(|n| json!({"id": n.id, "name": n.name})));
            c.describe(&mut v);
            local.push((score, on != Some(page), name, v));
        }
    }

    library.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    local.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let left = (library.len().saturating_sub(limit), local.len().saturating_sub(limit));
    let libraries: Vec<Value> = sources
        .iter()
        .map(|(id, s)| {
            let mut v = json!({"id": id, "name": s.name, "status": s.status});
            if let Some(lib) = &s.lib {
                v["version"] = json!(lib.manifest.version);
            }
            if let Some(d) = &s.detail {
                v["error"] = json!(d);
            }
            v
        })
        .collect();
    let mut out = json!({
        "activePage": doc.node(page).map(|n| json!({"id": n.id, "name": n.name})),
        "libraries": libraries,
        "library": library.into_iter().take(limit).map(|x| x.2).collect::<Vec<_>>(),
        "local": local.into_iter().take(limit).map(|x| x.3).collect::<Vec<_>>(),
        "next": "Prefer a `library` candidate: library.place {library, component: key, x, y}, or library.import then instance.create (with `imported`, instance.create {component: imported.component}); then instance.setProperties for variants. Reuse a `local` one with instance.create {component: id}. Create a new component only when none fits.",
    });
    if left != (0, 0) {
        out["truncated"] = json!({"library": left.0, "local": left.1, "hint": "narrow the query, or raise `limit`"});
    }
    Ok(out)
}

/// Components already here or offered by an enabled library whose name is close to `name`,
/// library ones first; `except` is the new component itself.
pub(crate) fn similar(doc: &Document, sources: &Sources, name: &str, except: NodeId) -> Vec<Value> {
    let new = name_words(name);
    if new.is_empty() {
        return Vec::new();
    }
    let matches = |other: &str| {
        let other = name_words(other);
        if other == new { Some("sameName") } else { (!other.is_empty() && (other.is_subset(&new) || new.is_subset(&other))).then_some("similarName") }
    };
    let mut out = Vec::new();
    for (lid, source) in sources {
        let Some(lib) = &source.lib else { continue };
        for a in lib.manifest.components.iter().filter(|a| a.published) {
            if let Some(m) = matches(&a.name) {
                out.push(json!({"origin": "library", "library": {"id": lid, "name": source.name}, "key": a.id, "name": a.name, "match": m}));
            }
        }
    }
    for id in local_components(doc) {
        if id != except
            && asset_root(doc, except) != Some(id)
            && let Some(n) = doc.node(id)
            && let Some(m) = matches(&n.name)
        {
            out.push(json!({"origin": "local", "id": id, "name": n.name, "match": m}));
        }
    }
    out.sort_by_key(|v| v["match"] != "sameName");
    out.truncate(MAX_SIMILAR);
    out
}

/// Add `similar` candidates and a warning to the result of making main component `id`. Nothing is
/// blocked: a local component may be meant.
pub(crate) fn warn_similar(s: &mut Session, id: NodeId, out: &mut Value) {
    let sources = sources(s);
    let Ok(doc) = s.doc() else { return };
    let Some(name) = doc.node(id).map(|n| n.name.clone()) else { return };
    let found = similar(doc, &sources, &name, id);
    if found.is_empty() {
        return;
    }
    let list = found
        .iter()
        .map(|v| {
            let origin = v["library"]["name"].as_str().map_or_else(|| "local".to_string(), |l| format!("library \"{l}\""));
            format!("\"{}\" ({origin})", v["name"].as_str().unwrap_or_default())
        })
        .collect::<Vec<_>>()
        .join(", ");
    let warning = format!("similar components exist: {list}. If one fits, undo and place an instance of it instead (component.search).");
    match out["warnings"].as_array_mut() {
        Some(w) => w.push(json!(warning)),
        None => out["warnings"] = json!([warning]),
    }
    out["similar"] = json!(found);
}

#[cfg(test)]
mod tests;
