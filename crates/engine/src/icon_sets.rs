//! Icon sets of a design (RSB-67): main components marked as icons, in this file or published by
//! an enabled library. Importing makes ordinary vector components, so publishing, enabling,
//! placing, updates and offline copies are the component library's (`library.*`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use reissbrett_doc::{Document, Node, NodeId, NodeKind};
use serde_json::{Value, json};

use crate::automation::file_access as fa;
use crate::cmd::CommandSpec;
use crate::library::{find_link, library_source, local_components};
use crate::params::{boolean, get, num, req_string, string};
use crate::{Result, Session, bad, spec};

/// Plugin data of an icon's main component: the set it belongs to.
pub const SET: &str = "reissbrett.iconSet";
/// Its search words, comma-separated.
pub const TAGS: &str = "reissbrett.iconTags";
/// The licence or source its import was given.
const LICENCE: &str = "reissbrett.iconLicence";
/// Which picture it was imported from.
const PICTURE: &str = "reissbrett.iconPicture";
/// Plugin data of the frame an import puts a set's icons in.
const HOLDER: &str = "reissbrett.iconHolder";

/// Most icons one import takes, the largest file, and all of them together.
const MAX_ICONS: usize = 500;
const MAX_SVG: u64 = 256 * 1024;
const MAX_TOTAL: u64 = 16 * 1024 * 1024;
/// The holder's icons per row and the space between them.
const COLUMNS: usize = 10;
const GAP: f64 = 16.0;

/// One picture to import, or why it can't be read.
struct Picture {
    name: String,
    tags: Vec<String>,
    bytes: std::result::Result<Vec<u8>, String>,
}

/// A name for a set or an icon: no control characters or `/`, at most 64 characters.
fn clean(name: &str) -> Option<String> {
    let name: String = name.chars().map(|c| if c == '/' || c.is_control() { ' ' } else { c }).take(64).collect();
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

fn tags_of(p: Option<&Value>) -> Vec<String> {
    p.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter_map(clean).map(|t| t.replace(',', " ")).collect()
}

/// FNV-1a of the trimmed file: tells a second copy of a picture, nothing more.
fn picture_key(bytes: &[u8]) -> String {
    let h = bytes.trim_ascii().iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}-{}", bytes.trim_ascii().len())
}

/// What the importer leaves out of a picture, when the file has any of it.
fn removed(bytes: &[u8]) -> Option<&'static str> {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    let found = ["<script", "<foreignobject", " onload=", " onclick=", "href=\"http", "href='http", "href=\"file:", "url(http", "@import"]
        .iter()
        .any(|p| text.contains(p));
    found.then_some("scripts, event handlers and references to other files or the web were left out")
}

fn is_svg(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
}

/// The pictures directly in folder `path`, by name; hidden files (a Mac's `._` ones) are left out.
fn folder_svgs(path: &Path) -> std::result::Result<Vec<PathBuf>, String> {
    let mut found = fa::read_dir(path).map_err(|e| e.to_string())?;
    found.retain(|p| is_svg(p) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
    if found.is_empty() {
        return Err("no .svg files directly in this folder (subfolders aren't read)".into());
    }
    found.sort();
    Ok(found)
}

/// The pictures `icons.import` was given: `icons` (SVG text) and `files` (files and folders, read
/// within the automation read roots).
fn pictures(cmd: &str, p: &Value) -> Result<Vec<Picture>> {
    let shared = tags_of(get(p, "tags"));
    let mut out = Vec::new();
    let mut total = 0;
    let mut add = |name: Option<String>, tags: Vec<String>, bytes: std::result::Result<Vec<u8>, String>| {
        let at = out.len() + 1;
        let bytes = bytes.and_then(|b| {
            total += b.len() as u64;
            match b.len() as u64 {
                n if n > MAX_SVG => Err(format!("larger than {} KB", MAX_SVG / 1024)),
                _ if total > MAX_TOTAL => Err(format!("the import is larger than {} MB together", MAX_TOTAL / 1024 / 1024)),
                _ => Ok(b),
            }
        });
        let mut tags = tags;
        tags.extend(shared.iter().cloned());
        out.push(Picture { name: name.unwrap_or_else(|| format!("icon {at}")), tags, bytes });
    };
    let inline = get(p, "icons").and_then(Value::as_array).cloned().unwrap_or_default();
    let files = get(p, "files").and_then(Value::as_array).cloned().unwrap_or_default();
    let stem = |path: &Path| path.file_stem().and_then(|s| s.to_str()).and_then(clean);
    let too_many = || bad(cmd, format!("at most {MAX_ICONS} icons in one import"));
    if inline.len() + files.len() > MAX_ICONS {
        return Err(too_many());
    }
    for i in &inline {
        let svg = i.get("svg").and_then(Value::as_str).ok_or_else(|| "no `svg` text".to_string());
        add(i.get("name").and_then(Value::as_str).and_then(clean), tags_of(i.get("tags")), svg.map(|s| s.as_bytes().to_vec()));
    }
    let mut paths = Vec::new();
    for f in &files {
        let Some(path) = f.as_str().map(PathBuf::from) else {
            add(None, Vec::new(), Err("`files` holds paths".into()));
            continue;
        };
        match fa::metadata(&path) {
            Ok(m) if m.is_dir() => match folder_svgs(&path) {
                Ok(found) => paths.extend(found),
                Err(error) => add(stem(&path), Vec::new(), Err(error)),
            },
            Ok(_) => paths.push(path),
            Err(error) => add(stem(&path), Vec::new(), Err(error.to_string())),
        }
    }
    // A folder holds any number of files: counted again before any is read.
    if inline.len() + paths.len() > MAX_ICONS {
        return Err(too_many());
    }
    for path in paths {
        let bytes = if is_svg(&path) { fa::read_capped(&path, MAX_SVG).map_err(|e| e.to_string()) } else { Err("not an .svg file".into()) };
        add(stem(&path), Vec::new(), bytes);
    }
    if out.is_empty() {
        return Err(bad(cmd, "give `icons` [{name, svg}] or `files` [path]"));
    }
    Ok(out)
}

/// The icons of `set` made in this file: name → (component, picture).
fn in_set(doc: &Document, set: &str) -> BTreeMap<String, (NodeId, String)> {
    local_components(doc)
        .into_iter()
        .filter_map(|id| doc.node(id))
        .filter(|n| n.plugin_data.get(SET).is_some_and(|s| s == set))
        .map(|n| (n.name.clone(), (n.id, n.plugin_data.get(PICTURE).cloned().unwrap_or_default())))
        .collect()
}

/// Draw `svg` as vector layers in a new frame under `parent`; an error leaves nothing behind.
fn draw(doc: &mut Document, parent: NodeId, svg: &[u8], name: &str) -> std::result::Result<(NodeId, Vec<String>), String> {
    let drawn = reissbrett_svg::import_svg_with_notes(doc, svg, parent, 0.0, 0.0, name).map_err(|e| e.to_string())?;
    if doc.node(drawn.frame).is_none_or(|f| f.children.is_empty()) {
        let _ = doc.remove(drawn.frame);
        return Err("nothing to draw in it".into());
    }
    Ok((drawn.frame, drawn.notes))
}

/// The frame the icons of `set` go into: the one an earlier import made, or a new one right of
/// what is on the page.
fn holder(doc: &mut Document, page: NodeId, set: &str) -> Result<NodeId> {
    let kids = doc.node(page).map(|n| n.children.clone()).unwrap_or_default();
    if let Some(found) = kids.iter().copied().find(|c| doc.node(*c).is_some_and(|n| n.plugin_data.get(HOLDER).is_some_and(|s| s == set))) {
        return Ok(found);
    }
    let right = kids.iter().filter_map(|c| doc.node(*c)).map(|n| n.transform.translation().x + n.width).reduce(f64::max);
    let id = doc.create(page, NodeKind::Frame, &format!("Icons: {set}"), right.map_or(0.0, |x| x + 100.0), 0.0, GAP, GAP)?;
    doc.get_mut(id)?.plugin_data.insert(HOLDER.into(), set.to_string());
    Ok(id)
}

/// Put `id` in the next free cell of `frame`'s grid and grow the frame around it.
fn place_in_grid(doc: &mut Document, frame: NodeId, id: NodeId) -> Result<()> {
    let at = doc.node(frame).map_or(0, |f| f.children.len().saturating_sub(1));
    let cell =
        doc.node(frame).into_iter().flat_map(|f| &f.children).filter_map(|c| doc.node(*c)).map(|n| n.width.max(n.height)).fold(24.0, f64::max) + GAP;
    let (x, y) = (GAP + (at % COLUMNS) as f64 * cell, GAP + (at / COLUMNS) as f64 * cell);
    doc.get_mut(id)?.transform = reissbrett_geom::Affine::translate((x, y));
    let f = doc.get_mut(frame)?;
    f.width = f.width.max(x + cell);
    f.height = f.height.max(y + cell);
    Ok(())
}

/// `icons.import`.
fn import(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.import";
    let set = clean(&req_string(CMD, p, "set")?).ok_or_else(|| bad(CMD, "`set` needs a name"))?;
    let replace = boolean(p, "replace").unwrap_or(false);
    let licence: String = string(p, "licence").unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect();
    let licence = licence.trim();
    let pictures = pictures(CMD, p)?;
    let page = s.page()?;
    let mut have = in_set(s.doc()?, &set);
    let mut drawn_from: BTreeMap<String, String> = have.iter().map(|(name, (_, key))| (key.clone(), name.clone())).collect();
    let (mut imported, mut replaced, mut skipped, mut failed, mut warnings) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let doc = s.doc_mut()?;
    let mut frame = None;
    for pic in pictures {
        let bytes = match pic.bytes {
            Ok(b) => b,
            Err(error) => {
                failed.push(json!({"name": pic.name, "error": error}));
                continue;
            }
        };
        let key = picture_key(&bytes);
        if let Some(same) = drawn_from.get(&key) {
            skipped.push(json!({"name": pic.name, "why": format!("the same picture as `{same}`")}));
            continue;
        }
        let existing = have.get(&pic.name).map(|x| x.0);
        let name = match existing {
            Some(_) if !replace => (2..).map(|k| format!("{}-{k}", pic.name)).find(|n| !have.contains_key(n)).unwrap_or_default(),
            _ => pic.name.clone(),
        };
        let holder = match frame {
            Some(f) => f,
            None => holder(doc, page, &set)?,
        };
        frame = Some(holder);
        let (new, notes) = match draw(doc, holder, &bytes, &name) {
            Ok(x) => x,
            Err(error) => {
                failed.push(json!({"name": pic.name, "error": error}));
                continue;
            }
        };
        for note in removed(&bytes).into_iter().map(str::to_string).chain(notes) {
            warnings.push(json!({"name": name, "warning": note}));
        }
        let id = match existing.filter(|_| replace) {
            // The main stays, so its instances follow the new picture.
            Some(main) => {
                let (w, h, kids) = doc.node(new).map(|n| (n.width, n.height, n.children.clone())).unwrap_or_default();
                doc.remove_children(main)?;
                for (i, c) in kids.into_iter().enumerate() {
                    let t = doc.get(c)?.transform;
                    doc.reparent(c, main, Some(i))?;
                    doc.get_mut(c)?.transform = t;
                }
                doc.remove(new)?;
                let m = doc.get_mut(main)?;
                (m.width, m.height) = (w, h);
                replaced.push(json!({"id": main, "name": name}));
                main
            }
            None => {
                let n = doc.get_mut(new)?;
                n.kind = NodeKind::Component { description: String::new(), props: Default::default(), prop_order: Vec::new() };
                place_in_grid(doc, holder, new)?;
                imported.push(json!({"id": new, "name": name}));
                new
            }
        };
        let n = doc.get_mut(id)?;
        n.plugin_data.insert(SET.into(), set.clone());
        n.plugin_data.insert(PICTURE.into(), key.clone());
        if !pic.tags.is_empty() {
            n.plugin_data.insert(TAGS.into(), pic.tags.join(","));
        }
        if !licence.is_empty() {
            n.plugin_data.insert(LICENCE.into(), licence.to_string());
        }
        drawn_from.insert(key, name.clone());
        have.insert(name, (id, String::new()));
    }
    // A frame made for icons that all failed goes again.
    if let Some(f) = frame.filter(|f| doc.node(*f).is_some_and(|n| n.children.is_empty())) {
        doc.remove(f)?;
        frame = None;
    }
    Ok(json!({"set": set, "frame": frame, "imported": imported, "replaced": replaced, "skipped": skipped, "failed": failed, "warnings": warnings}))
}

/// Whether every word of `query` is in the icon's name, tags or set.
fn matches(query: &str, n: &Node) -> bool {
    let text = format!("{} {} {}", n.name, n.plugin_data.get(TAGS).map_or("", String::as_str), n.plugin_data.get(SET).map_or("", String::as_str));
    let text = text.to_lowercase();
    query.split_whitespace().all(|w| text.contains(w))
}

fn tags_json(n: &Node) -> Value {
    json!(n.plugin_data.get(TAGS).map(|t| t.split(',').collect::<Vec<_>>()).unwrap_or_default())
}

/// `icons.sets`: the icon sets of this file and of the enabled libraries, and their icons.
fn sets(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "icons.sets";
    let query = string(p, "query").unwrap_or_default().to_lowercase();
    let wanted = string(p, "set");
    let limit = num(p, "limit").map_or(200, |n| n.clamp(1.0, 2000.0) as usize);
    let sources = crate::provenance::sources(s);
    let doc = s.doc()?;
    let only = match string(p, "library") {
        None => None,
        Some(v) if v == "local" => Some(None),
        Some(v) => Some(Some(find_link(doc, &v).ok_or_else(|| bad(CMD, format!("no enabled library `{v}` (library.list shows them)")))?.id.clone())),
    };
    // (library id or None for this file, set) → icons; and the icons that match.
    let mut counts: BTreeMap<(Option<String>, String), usize> = BTreeMap::new();
    let mut found: Vec<Value> = Vec::new();
    let mut total = 0;
    let mut add = |lib: Option<String>, n: &Node, mut icon: Value| {
        let Some(set) = n.plugin_data.get(SET) else { return };
        if let Some(licence) = n.plugin_data.get(LICENCE) {
            icon["licence"] = json!(licence);
        }
        if only.as_ref().is_some_and(|o| *o != lib) || wanted.as_ref().is_some_and(|w| w != set) {
            return;
        }
        *counts.entry((lib, set.clone())).or_default() += 1;
        if matches(&query, n) {
            total += 1;
            if found.len() < limit {
                found.push(icon);
            }
        }
    };
    for id in local_components(doc) {
        let Some(n) = doc.node(id) else { continue };
        add(None, n, json!({"set": n.plugin_data.get(SET), "name": n.name, "tags": tags_json(n), "origin": "local", "component": id}));
    }
    let mut readable = BTreeSet::new();
    for (lid, source) in &sources {
        let Some(lib) = source.library() else { continue };
        readable.insert(lid.clone());
        for a in lib.manifest.components.iter().filter(|a| a.published) {
            let Some(n) = lib.doc.node(a.id) else { continue };
            let mut icon = json!({"set": n.plugin_data.get(SET), "name": a.name, "tags": tags_json(n), "origin": "library",
                "library": {"id": lid, "name": source.name()}, "key": a.id, "version": a.version});
            if let Some(r) = doc.libraries.components.iter().find(|r| r.library == *lid && r.key == a.id && doc.contains(r.root)) {
                icon["component"] = json!(r.root);
            }
            add(Some(lid.clone()), n, icon);
        }
    }
    // Copies already here whose library can't be read: still usable.
    for root in doc.library_store().and_then(|s| doc.node(s)).map(|n| n.children.clone()).unwrap_or_default() {
        let Some(n) = doc.node(root) else { continue };
        let Some((lid, key)) = library_source(doc, root) else { continue };
        if readable.contains(lid) {
            continue;
        }
        let link = json!({"id": lid, "name": doc.libraries.link(lid).map(|l| l.name.clone())});
        let icon = json!({"set": n.plugin_data.get(SET), "name": n.name, "tags": tags_json(n), "origin": "library",
            "library": link, "key": key, "component": root});
        add(Some(lid.to_string()), n, icon);
    }
    let sets: Vec<Value> = counts
        .into_iter()
        .map(|((lib, set), icons)| match lib {
            None => json!({"set": set, "origin": "local", "icons": icons}),
            Some(lid) => {
                let source = sources.get(&lid);
                let name = source.map(|s| s.name().to_string()).or_else(|| doc.libraries.link(&lid).map(|l| l.name.clone()));
                json!({"set": set, "origin": "library", "library": {"id": lid, "name": name}, "icons": icons,
                    "status": source.map_or("notEnabled", |s| s.status())})
            }
        })
        .collect();
    Ok(json!({
        "sets": sets,
        "icons": found,
        "total": total,
        "next": "Place a local icon, or a library one that has `component`, with instance.create {component, x?, y?, parent?}; any other library icon with library.place {library: library.id, component: key, x, y}. Both make linked instances: never copy the vectors.",
    }))
}

/// The document and layer an `icons.sets` entry is drawn from (a preview): the file's own, else
/// the library's.
pub fn with_icon<R>(s: &mut Session, icon: &Value, draw: impl FnOnce(&Document, NodeId) -> R) -> Option<R> {
    if let Some(component) = crate::params::id_of(&icon["component"]) {
        return s.doc().ok().map(|doc| draw(doc, component));
    }
    let link = s.doc().ok()?.libraries.link(icon["library"]["id"].as_str()?)?.path.clone();
    // A team library's server is only asked when you added or checked it (#1097).
    if crate::library_server::is_server_link(&link) && !s.library_allowed(&link) {
        return None;
    }
    let lib = s.load_library(&link).ok()?;
    Some(draw(&lib.doc, crate::params::id_of(&icon["key"])?))
}

/// The icon set commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "icons.import",
            "Import SVG icons",
            "{set, icons? [{name?, svg, tags?}], files? [path] (.svg or .svgz files, or folders: the ones directly in them; inside the automation read root), tags? (for all), licence? (licence or source, for all), replace? (default false: a taken name gets -2; true: redraw that main component, its instances follow)}  makes each SVG a main component of vector layers in the icon set `set`, in a frame \"Icons: <set>\" on the current page; a picture the set has already is skipped. Nothing outside the file is loaded or run. Up to 500 icons of 256 KB each. One undo step. Publish with library.publish to use the set in other files → {set, frame, imported [{id, name}], replaced, skipped [{name, why}], failed [{name, error}], warnings [{name, warning}]}",
            true,
            import
        ),
        spec!(
            "icons.sets",
            "Icon sets",
            "{query? (words in an icon's name, tags or set), set?, library? (id, name or \"local\"), limit? (default 200)}  the icon sets of this file and of the enabled libraries (downloaded catalogues: icons.libraries, icons.search) → {sets [{set, origin: local|library, library?, icons, status?}], icons [{set, name, tags, origin, licence?, component?, library?, key?, version?}], total, next}",
            false,
            sets
        ),
    ]
}

#[cfg(test)]
#[path = "icon_sets_tests.rs"]
mod tests;
