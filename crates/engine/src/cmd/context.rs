//! Context entries: Markdown notes that travel with the document. An entry sits only in the rail
//! (document-wide), as a free card on a page, or bound to a layer so it follows it. A bound entry
//! can be linked to further layers too (`context.bind {add: true}`): the card follows the first.
//! Placing, binding, releasing and returning an entry to the rail keep its id, title and text.
//! Links are references: a duplicated or pasted layer is not linked, a deleted one is listed as
//! `missing` until the delete is undone.
//!
//! `x`/`y` in params and results are page coordinates (a bound card is stored as an offset in its
//! layer's space and reported where it is drawn). A card whose page or layer was deleted reads as
//! `rail` with `detached: true`; its binding returns when the delete is undone.
//!
//! Files using a library also read the entries it published as guidelines: `context.list` reports
//! them apart (`libraryEntries`) and `context.get` reads one by its id `<library id>/<entry id>`.
//! They are read from the library as it is now; this file keeps no copy, so they can't be edited or
//! placed here.
//!
//! The entries sync in a live session like comments do (`reissbrett_collab::Entry::Context`), and
//! each change is one undo step. `.fig` and Penpot exports and the compatibility copy leave them out:
//! [`loss`] lists what that drops (`context.loss`), and `context.export` writes each text as `.md`.

use std::sync::Arc;

use reissbrett_doc::{
    ContextEntry, ContextPlacement, ContextSite, Document, LibraryLink, MAX_CONTEXT_ENTRIES, MAX_CONTEXT_LINKS, MAX_CONTEXT_MARKDOWN,
    MAX_CONTEXT_TITLE, NodeId, PublishedLibrary, context, geom,
};
use serde_json::{Value, json};

use super::{CommandSpec, ok};
use crate::library_server::{NOT_FETCHED, is_server_link};
use crate::params::{get, id, num, opt_id, string};
use crate::{EngineError, Session, bad, spec};

/// Longest preview of the text in a list, in characters.
const PREVIEW_CHARS: usize = 160;
/// Gap between a layer and a card placed beside it.
const BESIDE_GAP: f64 = 16.0;

fn clip(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// The title from params: trimmed, `None` when empty. `null` or an empty string clears it.
fn title_of(cmd: &str, p: &Value) -> crate::Result<Option<Option<String>>> {
    // `get` drops JSON null, so read the key directly: an explicit null clears the title.
    match p.get("title") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(t)) => {
            let t = t.trim();
            if t.chars().count() > MAX_CONTEXT_TITLE {
                return Err(bad(cmd, format!("`title` is longer than {MAX_CONTEXT_TITLE} characters")));
            }
            Ok(Some((!t.is_empty()).then(|| t.to_string())))
        }
        Some(_) => Err(bad(cmd, "`title` must be a string")),
    }
}

fn markdown_of(cmd: &str, p: &Value) -> crate::Result<Option<String>> {
    match get(p, "markdown") {
        None => Ok(None),
        Some(Value::String(t)) => {
            if t.len() > MAX_CONTEXT_MARKDOWN {
                return Err(bad(cmd, format!("`markdown` is longer than {MAX_CONTEXT_MARKDOWN} bytes")));
            }
            // One line ending, so a file edited on Windows and one edited here read the same.
            Ok(Some(t.replace("\r\n", "\n")))
        }
        Some(_) => Err(bad(cmd, "`markdown` must be a string")),
    }
}

fn req_entry(cmd: &str, s: &Session, p: &Value) -> crate::Result<u64> {
    if string(p, "id").is_some_and(|i| i.contains('/')) {
        return Err(bad(cmd, "a library's guidelines are read-only here: edit them in the library file and publish it"));
    }
    // Ids made in a live session sit in their creator's id space, far above small indexes.
    let n = id(p, "id").map(|i| i.0).ok_or_else(|| bad(cmd, "`id` must be a context entry id"))?;
    if s.doc()?.context_entry(n).is_none() {
        return Err(bad(cmd, format!("no context entry {n}")));
    }
    Ok(n)
}

fn req_page(cmd: &str, doc: &Document, page: NodeId) -> crate::Result<NodeId> {
    if doc.pages.contains(&page) { Ok(page) } else { Err(bad(cmd, format!("{page} is not a page"))) }
}

fn req_layer(cmd: &str, doc: &Document, target: NodeId) -> crate::Result<NodeId> {
    match doc.node(target) {
        Some(n) if !n.is_page() => Ok(target),
        Some(_) => Err(bad(cmd, format!("{target} is a page; place the entry on the canvas instead"))),
        None => Err(bad(cmd, format!("no layer {target}"))),
    }
}

/// `x`/`y` from params, else where `fallback` says.
fn point(p: &Value, fallback: (f64, f64)) -> (f64, f64) {
    (num(p, "x").unwrap_or(fallback.0), num(p, "y").unwrap_or(fallback.1))
}

/// Where a card goes when no point is given: the centre of the view on `page`, else the origin.
fn view_centre(s: &Session, page: NodeId) -> (f64, f64) {
    match s.ds() {
        Ok(ds) if ds.page == page => (ds.view.cx, ds.view.cy),
        _ => (0.0, 0.0),
    }
}

/// The page point `(x, y)` as an offset in layer `target`'s space.
fn to_local(doc: &Document, target: NodeId, (x, y): (f64, f64)) -> (f64, f64) {
    let p = doc.world_transform(target).inverse() * geom::Point::new(x, y);
    (p.x, p.y)
}

/// A card's current page point and page, when it is on a canvas.
fn site_point(doc: &Document, e: &ContextEntry) -> Option<(NodeId, f64, f64)> {
    match doc.context_site(e) {
        ContextSite::Rail => None,
        ContextSite::Canvas { page, x, y } | ContextSite::Layer { page, x, y, .. } => Some((page, x, y)),
    }
}

/// The page point beside layer `target`, to its right and level with its top.
fn beside(doc: &Document, target: NodeId) -> (f64, f64) {
    doc.world_bounds(target).map(|b| (b.x1 + BESIDE_GAP, b.y0)).unwrap_or((0.0, 0.0))
}

fn name_of(doc: &Document, id: NodeId) -> Value {
    doc.node(id).map(|n| json!(clip(&n.name, 80))).unwrap_or(Value::Null)
}

/// One entry as a command reports it. `full` carries the whole Markdown text, else a preview.
pub fn entry_json(doc: &Document, e: &ContextEntry, full: bool) -> Value {
    let site = doc.context_site(e);
    let mut v = json!({
        "id": e.id,
        "title": e.title,
        "name": doc.context_name(e.id),
        "placement": match site {
            ContextSite::Rail => "rail",
            ContextSite::Canvas { .. } => "canvas",
            ContextSite::Layer { .. } => "layer",
        },
        "detached": doc.context_orphaned(e),
        "bytes": e.markdown.len(),
    });
    if full {
        v["markdown"] = json!(e.markdown);
    } else {
        v["preview"] = json!(clip(e.markdown.trim(), PREVIEW_CHARS));
    }
    match site {
        ContextSite::Rail => {}
        ContextSite::Canvas { page, x, y } => {
            v["page"] = json!(page);
            v["pageName"] = name_of(doc, page);
            v["x"] = json!(x);
            v["y"] = json!(y);
        }
        ContextSite::Layer { target, page, x, y } => {
            v["page"] = json!(page);
            v["pageName"] = name_of(doc, page);
            v["target"] = json!(target);
            v["targetName"] = name_of(doc, target);
            v["x"] = json!(x);
            v["y"] = json!(y);
        }
    }
    if v.get("x").is_some() {
        let [width, height] = e.card_size();
        v["width"] = json!(width);
        v["height"] = json!(height);
    }
    if e.targets().next().is_some() {
        let (live, missing): (Vec<NodeId>, Vec<NodeId>) = e.targets().partition(|t| doc.page_of(*t).is_some_and(|p| p != *t));
        v["links"] = live.iter().map(|t| json!({"target": t, "targetName": name_of(doc, *t)})).collect();
        if !missing.is_empty() {
            v["missing"] = json!(missing);
        }
    }
    if v.get("target").is_none()
        && let ContextPlacement::Layer { target, .. } = &e.placement
    {
        // The layer is gone: say which one the entry was bound to.
        v["boundTo"] = json!(target);
    }
    v
}

/// The library `link` names, as published now. Reading context never contacts a server you haven't
/// added or checked here (#1097).
fn read_library(s: &mut Session, link: &LibraryLink) -> crate::Result<Arc<PublishedLibrary>> {
    if is_server_link(&link.path) && s.libraries.cached(&link.path).is_none() && !s.library_allowed(&link.path) {
        return Err(EngineError::Other(format!("{NOT_FETCHED}: library.check asks it")));
    }
    let lib = s.load_library(&link.path)?;
    if lib.manifest.id != link.id {
        return Err(EngineError::Other(format!("its place now holds another library (\"{}\")", lib.manifest.name)));
    }
    Ok(lib)
}

/// Guideline `e` of library `lib`: where it comes from, under an id no entry of this file has.
fn library_json(lib: &PublishedLibrary, e: &ContextEntry, full: bool) -> Value {
    let m = &lib.manifest;
    let mut v = json!({
        "id": format!("{}/{}", m.id, e.id),
        "contextId": e.id,
        "source": "library",
        "library": {"id": m.id, "name": m.name, "version": m.version},
        "title": e.title,
        "name": lib.doc.context_name(e.id),
        "bytes": e.markdown.len(),
    });
    if full {
        v["markdown"] = json!(e.markdown);
    } else {
        v["preview"] = json!(clip(e.markdown.trim(), PREVIEW_CHARS));
    }
    v
}

/// The guidelines of every library the file uses, and the libraries that couldn't be read.
fn library_entries(s: &mut Session, query: Option<&str>, full: bool) -> crate::Result<(Vec<Value>, Vec<Value>)> {
    let (mut entries, mut unavailable) = (Vec::new(), Vec::new());
    for link in s.doc()?.libraries.enabled.clone() {
        match read_library(s, &link) {
            Ok(lib) => entries.extend(
                lib.doc
                    .context
                    .iter()
                    .filter(|e| query.is_none_or(|q| matches_query(e, &lib.doc.context_name(e.id), q)))
                    .map(|e| library_json(&lib, e, full)),
            ),
            Err(EngineError::Waiting) => return Err(EngineError::Waiting),
            Err(e) => unavailable.push(json!({"library": {"id": link.id, "name": link.name}, "error": e.to_string()})),
        }
    }
    Ok((entries, unavailable))
}

/// `context.get` of a library guideline, id `<library id>/<entry id>`.
fn get_from_library(s: &mut Session, raw: &str, library: &str, entry: &str) -> crate::Result<Value> {
    let cmd = "context.get";
    let none = || bad(cmd, format!("no context entry {raw}"));
    let link = s.doc()?.libraries.link(library).cloned().ok_or_else(none)?;
    let lib = read_library(s, &link)?;
    let e = entry.parse().ok().and_then(|n| lib.doc.context_entry(n)).ok_or_else(none)?;
    Ok(library_json(&lib, e, true))
}

fn matches_query(e: &ContextEntry, name: &str, q: &str) -> bool {
    let q = q.to_lowercase();
    name.to_lowercase().contains(&q) || e.markdown.to_lowercase().contains(&q)
}

/// Put entry `n` there, without further links.
fn put(s: &mut Session, cmd: &str, n: u64, placement: ContextPlacement) -> crate::Result<()> {
    put_linked(s, cmd, n, placement, Vec::new())
}

fn put_linked(s: &mut Session, cmd: &str, n: u64, placement: ContextPlacement, links: Vec<NodeId>) -> crate::Result<()> {
    let e = s.doc_mut()?.context_entry_mut(n).ok_or_else(|| bad(cmd, "no context entry"))?;
    // What is already so is no edit (and no undo step).
    if e.placement != placement || e.links != links {
        (e.placement, e.links) = (placement, links);
    }
    Ok(())
}

/// Link entry `n` to `targets`, its card at the page point `at`: it follows the first of them that
/// exists, and keeps the others.
fn put_targets(s: &mut Session, cmd: &str, n: u64, mut targets: Vec<NodeId>, at: (f64, f64)) -> crate::Result<()> {
    let doc = s.doc()?;
    if let Some(i) = targets.iter().position(|t| doc.page_of(*t).is_some_and(|p| p != *t)) {
        targets[..=i].rotate_right(1);
    }
    let Some(&first) = targets.first() else { return Err(bad(cmd, "no layer to link to")) };
    let (x, y) = to_local(doc, first, at);
    put_linked(s, cmd, n, ContextPlacement::Layer { target: first, x, y }, targets.split_off(1))
}

fn reveal(s: &mut Session, n: u64) -> crate::Result<()> {
    let doc = s.doc()?;
    let e = doc.context_entry(n).ok_or_else(|| bad("context.show", format!("no context entry {n}")))?;
    let Some((page, x, y)) = site_point(doc, e) else {
        return Err(bad("context.show", format!("context entry {n} is only in the rail; place it on the canvas first")));
    };
    let ds = s.ds_mut()?;
    if ds.page != page {
        ds.page = page;
        ds.selection.clear();
        ds.text_edit = None;
        ds.zoom_to_fit();
    }
    (ds.view.cx, ds.view.cy) = (x, y);
    Ok(())
}

/// What a copy in a format without context entries (`.fig`, Penpot, the `.figcraft` compatibility
/// copy) drops: one row per entry, with the name, where it sits and the size of its text.
pub fn loss(doc: &Document) -> Vec<Value> {
    doc.context
        .iter()
        .map(|e| {
            let mut v = entry_json(doc, e, false);
            if let Some(o) = v.as_object_mut() {
                o.remove("preview");
            }
            v
        })
        .collect()
}

/// The `.md` file name of an entry: its name made safe, without leading or trailing dots and spaces.
fn md_name(doc: &Document, e: &ContextEntry) -> String {
    let name = crate::cmd::file::safe_file_name(&doc.context_name(e.id));
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let name: String = name.chars().take(100).collect();
    if name.is_empty() { "context".into() } else { name }
}

fn export(s: &mut Session, p: &Value) -> crate::Result<Value> {
    let cmd = "context.export";
    let doc = s.doc()?;
    let dir = string(p, "dir");
    let wanted: Option<Vec<u64>> = match get(p, "ids") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => Some(a.iter().filter_map(|v| crate::params::id_of(v).map(|i| i.0)).collect()),
        Some(_) => return Err(bad(cmd, "`ids` must be a list of entry ids")),
    };
    if let Some(w) = &wanted
        && let Some(n) = w.iter().find(|n| doc.context_entry(**n).is_none())
    {
        return Err(bad(cmd, format!("no context entry {n}")));
    }
    let mut taken = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for e in doc.context.iter().filter(|e| wanted.as_ref().is_none_or(|w| w.contains(&e.id))) {
        let base = md_name(doc, e);
        // Two entries with one name get a number, so none overwrites another.
        let mut file = format!("{base}.md");
        let mut n = 2;
        while !taken.insert(file.to_lowercase()) {
            file = format!("{base} {n}.md");
            n += 1;
        }
        let mut f = json!({"id": e.id, "name": doc.context_name(e.id), "file": file, "bytes": e.markdown.len()});
        match &dir {
            Some(d) => {
                crate::file_access::create_dir_all(d)?;
                let path = std::path::Path::new(d).join(&file).to_string_lossy().to_string();
                crate::file_access::write(&path, e.markdown.as_bytes())?;
                f["path"] = json!(path);
            }
            None => f["markdown"] = json!(e.markdown),
        }
        files.push(f);
    }
    Ok(json!({"files": files}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "context.loss",
            "List context a copy would drop",
            "{}  → {count, entries: [{id, name, placement, …}], formats}: the context entries that a `.fig` or Penpot export and a `.figcraft` compatibility copy (`file.saveCopy {compat: true}`) leave out; those exports report the same list as `contextLoss`. `context.export` writes the texts as `.md` files",
            false,
            |s, _| {
                let entries = loss(s.doc()?);
                Ok(json!({"count": entries.len(), "entries": entries, "formats": ["fig", "penpot", "figcraft-compat"]}))
            }
        ),
        spec!(
            "context.export",
            "Export context as Markdown",
            "{dir? (a folder to write the files into; else each text comes back as `markdown`), ids? (entries; default all)}  → {files: [{id, name, file, bytes, path | markdown}]}: every text as `<name>.md` (a repeated name gets a number); the text is written as stored, one file per entry",
            false,
            export
        ),
        spec!(
            "context.add",
            "Add context entry",
            "{title? (optional; without one it shows as \"Context N\"), markdown? (the text), target? (a layer id: bind the entry to it), page?, x?, y? (a free card on the page; page defaults to the current one, the point to the view's centre), width?, height? (the card's size, as `context.resize` keeps it); with neither target nor page/x/y the entry stays in the rail}  → {id, entry}",
            true,
            |s, p| {
                let cmd = "context.add";
                if s.doc()?.context.len() >= MAX_CONTEXT_ENTRIES {
                    return Err(bad(cmd, format!("a document keeps at most {MAX_CONTEXT_ENTRIES} context entries")));
                }
                let title = title_of(cmd, p)?.flatten();
                let markdown = markdown_of(cmd, p)?.unwrap_or_default();
                let target = opt_id(cmd, p, "target")?;
                let page = opt_id(cmd, p, "page")?;
                let free = page.is_some() || get(p, "x").is_some() || get(p, "y").is_some();
                if target.is_some() && page.is_some() {
                    return Err(bad(cmd, "give `target` (bind to a layer) or `page` (a free card), not both"));
                }
                let placement = if let Some(t) = target {
                    let doc = s.doc()?;
                    let t = req_layer(cmd, doc, t)?;
                    let (x, y) = point(p, beside(doc, t));
                    let (lx, ly) = to_local(doc, t, (x, y));
                    ContextPlacement::Layer { target: t, x: lx, y: ly }
                } else if free {
                    let page = req_page(cmd, s.doc()?, page.unwrap_or(s.page()?))?;
                    let (x, y) = point(p, view_centre(s, page));
                    ContextPlacement::Canvas { page, x, y }
                } else {
                    ContextPlacement::Rail
                };
                let now = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
                let uid = s.ds()?.uid;
                let n = s.doc_mut()?.new_context_id();
                let stamp = reissbrett_format::image_hash(format!("{now}|{uid}|{n}|{markdown}").as_bytes()).get(..16).map(str::to_string);
                let size = (num(p, "width").is_some() || num(p, "height").is_some()).then(|| {
                    let [w, h] = context::CONTEXT_CARD_SIZE;
                    context::clamp_card_size([num(p, "width").unwrap_or(w), num(p, "height").unwrap_or(h)])
                });
                s.doc_mut()?.context.push(ContextEntry { id: n, title, markdown, placement, links: Vec::new(), size, stamp });
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "entry vanished"))?;
                Ok(json!({"id": n, "entry": entry_json(doc, e, true)}))
            }
        ),
        spec!("context.edit", "Edit context entry", "{id, title? (null or empty: remove it), markdown? (replace the text)}", true, |s, p| {
            let cmd = "context.edit";
            let n = req_entry(cmd, s, p)?;
            let title = title_of(cmd, p)?;
            let markdown = markdown_of(cmd, p)?;
            if title.is_none() && markdown.is_none() {
                return Err(bad(cmd, "give `title` or `markdown`"));
            }
            if let Some(e) = s.doc_mut()?.context_entry_mut(n) {
                // Unchanged values are no edit (and no undo step).
                if let Some(t) = title
                    && e.title != t
                {
                    e.title = t;
                }
                if let Some(m) = markdown
                    && e.markdown != m
                {
                    e.markdown = m;
                }
            }
            ok()
        }),
        spec!("context.remove", "Delete context entry", "{id}", true, |s, p| {
            let n = req_entry("context.remove", s, p)?;
            s.doc_mut()?.context.retain(|e| e.id != n);
            ok()
        }),
        spec!(
            "context.place",
            "Place context entry on canvas",
            "{id, page? (default: the entry's page, else the current one), x?, y? (page coordinates; default: where the card is, else the view's centre)}  → also frees a bound card from its layer",
            true,
            |s, p| {
                let cmd = "context.place";
                let n = req_entry(cmd, s, p)?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "no entry"))?;
                let here = site_point(doc, e);
                let page = req_page(cmd, doc, opt_id(cmd, p, "page")?.or(here.map(|h| h.0)).unwrap_or(s.page()?))?;
                // Keep the card where it is on the same page, else take the view's centre.
                let fallback = match here {
                    Some((hp, x, y)) if hp == page => (x, y),
                    _ => view_centre(s, page),
                };
                let (x, y) = point(p, fallback);
                put(s, cmd, n, ContextPlacement::Canvas { page, x, y })?;
                ok()
            }
        ),
        spec!(
            "context.bind",
            "Link context entry to layer",
            "{id, target (a layer: frame, component, auto layout…), add? (keep the links it has and link this layer too; it must be on the card's page), replace? (a linked layer id: link `target` in its place), x?, y? (page coordinates; default: where the card is on the target's page, else beside the layer)}  → without add or replace the entry is linked to `target` alone",
            true,
            |s, p| {
                let cmd = "context.bind";
                let n = req_entry(cmd, s, p)?;
                let doc = s.doc()?;
                let target = req_layer(cmd, doc, id(p, "target").ok_or_else(|| bad(cmd, "`target` must be a layer id"))?)?;
                let replace = opt_id(cmd, p, "replace")?;
                let add = crate::params::boolean(p, "add").unwrap_or(false);
                if add && replace.is_some() {
                    return Err(bad(cmd, "give `add` or `replace`, not both"));
                }
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "no entry"))?;
                let here = site_point(doc, e);
                let mut targets: Vec<NodeId> = e.targets().collect();
                if let Some(old) = replace {
                    let Some(i) = targets.iter().position(|t| *t == old) else {
                        return Err(bad(cmd, format!("context entry {n} is not linked to {old}")));
                    };
                    if targets.len() > 1 && here.is_some_and(|h| doc.page_of(target) != Some(h.0)) {
                        return Err(bad(cmd, format!("layer {target} is on another page than the card")));
                    }
                    if old != target && targets.contains(&target) {
                        targets.remove(i);
                    } else {
                        targets[i] = target;
                    }
                } else if add && !targets.is_empty() {
                    if targets.contains(&target) {
                        return ok();
                    }
                    if here.is_some_and(|h| doc.page_of(target) != Some(h.0)) {
                        return Err(bad(cmd, format!("layer {target} is on another page than the card")));
                    }
                    if targets.len() >= MAX_CONTEXT_LINKS {
                        return Err(bad(cmd, format!("an entry is linked to at most {MAX_CONTEXT_LINKS} layers")));
                    }
                    targets.push(target);
                } else {
                    targets = vec![target];
                }
                let fallback = match here {
                    Some((page, x, y)) if doc.page_of(targets[0]) == Some(page) || doc.page_of(target) == Some(page) => (x, y),
                    _ => beside(doc, target),
                };
                put_targets(s, cmd, n, targets, point(p, fallback))?;
                ok()
            }
        ),
        spec!(
            "context.unbind",
            "Unlink context entry from layer",
            "{id, target? (one linked layer to unlink; default all)}  → the card stays where it is: linked to the layers that remain, else free on the page",
            true,
            |s, p| {
                let cmd = "context.unbind";
                let n = req_entry(cmd, s, p)?;
                let one = opt_id(cmd, p, "target")?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "no entry"))?;
                if !matches!(e.placement, ContextPlacement::Layer { .. }) {
                    return Err(bad(cmd, format!("context entry {n} is not linked to a layer")));
                }
                let mut rest: Vec<NodeId> = e.targets().collect();
                if let Some(t) = one {
                    let Some(i) = rest.iter().position(|x| *x == t) else {
                        return Err(bad(cmd, format!("context entry {n} is not linked to {t}")));
                    };
                    rest.remove(i);
                }
                let Some((page, x, y)) = site_point(doc, e) else {
                    return Err(bad(cmd, format!("context entry {n}'s layer is gone; use context.toRail")));
                };
                if one.is_none() || rest.is_empty() {
                    put(s, cmd, n, ContextPlacement::Canvas { page, x, y })?;
                } else {
                    put_targets(s, cmd, n, rest, (x, y))?;
                }
                ok()
            }
        ),
        spec!("context.toRail", "Move context entry to rail", "{id}  → document-wide again; title, text and id stay", true, |s, p| {
            let n = req_entry("context.toRail", s, p)?;
            put(s, "context.toRail", n, ContextPlacement::Rail)?;
            ok()
        }),
        spec!(
            "context.move",
            "Move context card",
            "{id, x, y (page coordinates; a bound card keeps following its layer from there)}",
            true,
            |s, p| {
                let cmd = "context.move";
                let n = req_entry(cmd, s, p)?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "no entry"))?;
                let pt = (num(p, "x"), num(p, "y"));
                let (Some(x), Some(y)) = pt else { return Err(bad(cmd, "`x` and `y` must be numbers")) };
                match doc.context_site(e) {
                    ContextSite::Canvas { page, .. } => put(s, cmd, n, ContextPlacement::Canvas { page, x, y })?,
                    ContextSite::Layer { .. } => {
                        let targets = e.targets().collect();
                        put_targets(s, cmd, n, targets, (x, y))?;
                    }
                    ContextSite::Rail => return Err(bad(cmd, format!("context entry {n} is only in the rail; place it on the canvas first"))),
                }
                ok()
            }
        ),
        spec!(
            "context.resize",
            "Resize context card",
            "{id, width?, height? (screen points, at least one; kept within 240×160 and 1200×1000)}  → the card's size, saved with the entry (default 440×198)",
            true,
            |s, p| {
                let cmd = "context.resize";
                let n = req_entry(cmd, s, p)?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad(cmd, "no entry"))?;
                if site_point(doc, e).is_none() {
                    return Err(bad(cmd, format!("context entry {n} is only in the rail; place it on the canvas first")));
                }
                let (width, height) = (num(p, "width"), num(p, "height"));
                if width.is_none() && height.is_none() {
                    return Err(bad(cmd, "give `width` or `height` as a number"));
                }
                let [w, h] = e.card_size();
                let size = context::clamp_card_size([width.unwrap_or(w), height.unwrap_or(h)]);
                // The size it already has is no edit (and no undo step).
                if size != [w, h]
                    && let Some(e) = s.doc_mut()?.context_entry_mut(n)
                {
                    e.size = Some(size);
                }
                ok()
            }
        ),
        spec!(
            "context.show",
            "Show context card on canvas",
            "{id}  → switches to the card's page and centres it; the entry stays editable in the list",
            false,
            |s, p| {
                let n = req_entry("context.show", s, p)?;
                reveal(s, n)?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad("context.show", "no entry"))?;
                Ok(entry_json(doc, e, true))
            }
        ),
        spec!(
            "context.get",
            "Read context entry",
            "{id}  → the entry with its whole Markdown text and where it sits; a library guideline's id is `<library id>/<entry id>` (from context.list)",
            false,
            |s, p| {
                if let Some(raw) = string(p, "id")
                    && let Some((library, entry)) = raw.split_once('/')
                {
                    return get_from_library(s, &raw, library, entry);
                }
                let n = req_entry("context.get", s, p)?;
                let doc = s.doc()?;
                let e = doc.context_entry(n).ok_or_else(|| bad("context.get", "no entry"))?;
                Ok(entry_json(doc, e, true))
            }
        ),
        spec!(
            "context.list",
            "List context entries",
            "{placement? (rail|canvas|layer), page? (a page id: its cards, free and bound), node? (a layer id: the document-wide entries plus those bound to it and to its ancestors, each with a `relation`: document|target|ancestor), query? (search the name and text), full? (include the whole text instead of a preview)}  → {entries, libraryEntries? (the guidelines published by the libraries this file uses, for the whole document: {id, contextId, source: \"library\", library: {id, name, version}, name, …}; with `node` their relation is \"library\"; left out with `placement` or `page`), unavailable? (libraries that couldn't be read: {library, error})}",
            false,
            |s, p| {
                let cmd = "context.list";
                let doc = s.doc()?;
                let full = crate::params::boolean(p, "full").unwrap_or(false);
                let query = string(p, "query").map(|q| q.trim().to_string()).filter(|q| !q.is_empty());
                let placement = string(p, "placement");
                if let Some(pl) = &placement
                    && !matches!(pl.as_str(), "rail" | "canvas" | "layer")
                {
                    return Err(bad(cmd, "`placement` must be rail, canvas or layer"));
                }
                let page = opt_id(cmd, p, "page")?;
                if let Some(pg) = page {
                    req_page(cmd, doc, pg)?;
                }
                let node = opt_id(cmd, p, "node")?;
                if let Some(nd) = node
                    && doc.node(nd).is_none()
                {
                    return Err(bad(cmd, format!("no layer {nd}")));
                }
                let rows: Vec<(&ContextEntry, Option<&'static str>)> = match node {
                    Some(nd) => doc.context_for_node(nd).into_iter().map(|(e, r)| (e, Some(r.id()))).collect(),
                    None => doc.context.iter().map(|e| (e, None)).collect(),
                };
                let entries: Vec<Value> = rows
                    .into_iter()
                    .filter(|(e, _)| {
                        let site = doc.context_site(e);
                        let kind = match site {
                            ContextSite::Rail => "rail",
                            ContextSite::Canvas { .. } => "canvas",
                            ContextSite::Layer { .. } => "layer",
                        };
                        let on_page = site_point(doc, e).map(|h| h.0);
                        placement.as_deref().is_none_or(|pl| pl == kind)
                            && page.is_none_or(|pg| on_page == Some(pg))
                            && query.as_deref().is_none_or(|q| matches_query(e, &doc.context_name(e.id), q))
                    })
                    .map(|(e, rel)| {
                        let mut v = entry_json(doc, e, full);
                        if let Some(r) = rel {
                            v["relation"] = json!(r);
                        }
                        v
                    })
                    .collect();
                let mut out = json!({"entries": entries});
                if placement.is_none() && page.is_none() {
                    let (mut theirs, unavailable) = library_entries(s, query.as_deref(), full)?;
                    if node.is_some() {
                        theirs.iter_mut().for_each(|v| v["relation"] = json!("library"));
                    }
                    if !theirs.is_empty() {
                        out["libraryEntries"] = json!(theirs);
                    }
                    if !unavailable.is_empty() {
                        out["unavailable"] = json!(unavailable);
                    }
                }
                Ok(out)
            }
        ),
    ]
}
