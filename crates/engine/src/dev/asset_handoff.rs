//! Asset handoff: the files a design's images and vectors become in a code project
//! (`file.exportAssets`, the MCP tool `export_assets`). An image is written as the bytes the file
//! holds, never re-encoded; a vector goes through the SVG export and a layer with export settings
//! through those settings. Names come from the content, so the same asset always has the same file
//! and a second export writes nothing. A result says of every file what it is (`source`), so an
//! agent never takes a render for an original.
//!
//! `dev.assets` (the MCP tool `dev_assets`) gives the same files, under the same names, as data:
//! for an agent that reads a design over a connection and keeps its project on its own machine.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use reissbrett_color::{Paint, PaintKind};
use reissbrett_doc::{Document, ExportFormat, ImageData, NodeId};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::cmd::file::{export_file, export_scale};
use crate::devinspect::{Asset, AssetKind, MAX_ASSETS, assets};
use crate::file_access;
use crate::params::{get, req_targets};
use crate::{Result, Session, bad, spec};

/// How much of the content hash names a file: 64 bits, far past a project's assets.
const NAME_HEX: usize = 16;
/// The largest file a repeated export reads back to compare, beyond the images a document holds.
const MAX_COMPARE: u64 = 1 << 31;

/// A file to hand over.
struct File {
    /// `<content hash>.<extension>`.
    name: String,
    hash: String,
    bytes: Arc<Vec<u8>>,
    /// `original`: the file's own bytes. `vector`: written from its shapes. `rendered`: pixels.
    source: &'static str,
    format: String,
    size: Option<(u32, u32)>,
    /// The layers that use it.
    layers: Vec<Value>,
    /// What a layer does to the image that isn't in its bytes.
    adjustments: Vec<Value>,
}

/// The extension encoded image `bytes` go by, from their signature.
fn image_kind(b: &[u8]) -> Option<&'static str> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, ..] => Some("jpg"),
        [b'G', b'I', b'F', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Some("tiff"),
        [b'B', b'M', ..] => Some("bmp"),
        _ => None,
    }
}

/// What paint `p` of a layer changes about its image, beyond the original's bytes.
fn adjustments(p: &Paint) -> Option<Value> {
    let PaintKind::Image(i) = &p.kind else { return None };
    let mut changed = serde_json::Map::new();
    if i.filters != reissbrett_color::ImageFilters::default() {
        changed.insert("filters".into(), serde_json::to_value(i.filters).unwrap_or(Value::Null));
    }
    if let Some(crop) = i.crop {
        changed.insert("crop".into(), json!(crop));
    }
    // The renderer draws whole quarter turns, `rem_euclid(4)` of them (the stored value is unbounded).
    let quarter_turns = i.rotation.rem_euclid(4);
    if quarter_turns != 0 {
        changed.insert("rotation".into(), json!(quarter_turns * 90));
    }
    if p.opacity < 1.0 {
        changed.insert("opacity".into(), json!(p.opacity));
    }
    (!changed.is_empty()).then_some(Value::Object(changed))
}

/// Adds a file, or the layer to the file it is already.
fn add(files: &mut BTreeMap<String, File>, mut file: File) {
    match files.get_mut(&file.name) {
        Some(known) => {
            known.layers.append(&mut file.layers);
            known.adjustments.append(&mut file.adjustments);
        }
        None => {
            files.insert(file.name.clone(), file);
        }
    }
}

/// An image ready for dev handoff: its metadata, encoded bytes, content hash, and file extension.
pub(crate) struct HandedImage<'a> {
    pub(crate) data: &'a ImageData,
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) hash: String,
    pub(crate) ext: &'static str,
}

/// The image `key` of `doc` as a file to hand over: its data, bytes, content hash and extension,
/// or why it can't be handed over.
pub(crate) fn image_file<'a>(doc: &'a Document, key: &str) -> std::result::Result<HandedImage<'a>, &'static str> {
    let data = doc.images.get(key).ok_or("the file doesn't hold this image")?;
    let bytes = data.bytes().filter(|b| !b.is_empty()).ok_or("the file doesn't hold this image")?;
    let ext = image_kind(&bytes).ok_or("not an image format a project can use as it is")?;
    let hash = reissbrett_format::image_hash(&bytes);
    Ok(HandedImage { data, bytes, hash, ext })
}

/// The name a handed-over file goes by, before its extension: the start of its content `hash`.
pub(crate) fn file_stem(hash: &str) -> &str {
    hash.get(..NAME_HEX).unwrap_or(hash)
}

/// The image paints of layer `id`: their original bytes, or why one can't be handed over.
fn image_files(doc: &Document, id: NodeId, files: &mut BTreeMap<String, File>, skipped: &mut Vec<Value>) {
    let Some(n) = doc.node(id) else { return };
    for p in n.fills.iter().chain(&n.strokes).filter(|p| p.visible) {
        let PaintKind::Image(paint) = &p.kind else { continue };
        let handed = match image_file(doc, &paint.image) {
            Ok(file) => file,
            Err(why) => {
                skipped.push(json!({"id": id, "name": n.name, "image": paint.image, "why": why}));
                continue;
            }
        };
        let name = format!("{}.{}", file_stem(&handed.hash), handed.ext);
        let adjusted = adjustments(p).map(|changes| json!({"id": id, "changes": changes}));
        let file = File {
            name,
            hash: handed.hash,
            bytes: handed.bytes,
            source: "original",
            format: handed.ext.to_string(),
            size: Some((handed.data.width, handed.data.height)),
            layers: vec![json!({"id": id, "name": n.name})],
            adjustments: adjusted.into_iter().collect(),
        };
        add(files, file);
    }
}

/// The files the assets in and under `ids` make, and what can't be handed over.
fn collect(doc: &Document, listed: &[Asset]) -> (BTreeMap<String, File>, Vec<Value>) {
    let mut files = BTreeMap::new();
    let mut skipped = Vec::new();
    for asset in listed {
        // A layer's export settings say how it renders; its images stay available as they are.
        image_files(doc, asset.id, &mut files, &mut skipped);
        if asset.kind == AssetKind::Image {
            continue;
        }
        let name = doc.node(asset.id).map(|n| n.name.clone()).unwrap_or_default();
        for setting in &asset.settings {
            let scale = export_scale(doc, &[asset.id], setting);
            let bytes = match export_file(doc, &[asset.id], setting, scale) {
                Ok((bytes, _)) => bytes,
                Err(e) => {
                    skipped.push(json!({"id": asset.id, "name": name, "why": e.to_string()}));
                    continue;
                }
            };
            let hash = reissbrett_format::image_hash(&bytes);
            let vector = matches!(setting.format, ExportFormat::Svg);
            let file = File {
                name: format!("{}.{}", file_stem(&hash), setting.format.ext()),
                hash,
                bytes: Arc::new(bytes),
                source: if vector { "vector" } else { "rendered" },
                format: setting.format.ext().to_string(),
                size: None,
                layers: vec![json!({"id": asset.id, "name": name})],
                adjustments: vec![],
            };
            add(&mut files, file);
        }
    }
    (files, skipped)
}

/// What the manifest says of a file.
fn entry(file: &File) -> Value {
    let mut entry = json!({
        "file": file.name,
        "hash": file.hash,
        "source": file.source,
        "format": file.format,
        "bytes": file.bytes.len(),
        "layers": file.layers,
    });
    if let Some((w, h)) = file.size {
        entry["width"] = json!(w);
        entry["height"] = json!(h);
    }
    if !file.adjustments.is_empty() {
        entry["adjustments"] = json!(file.adjustments);
    }
    entry
}

/// The media type of a handed-over file, from its format.
fn mime_type(format: &str) -> &'static str {
    match format {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

/// What the files of one `dev.assets` answer weigh at most unless `maxBytes` says otherwise.
const DATA_BYTES: usize = 4 << 20;
/// The most `maxBytes` can ask for.
const MAX_DATA_BYTES: usize = 7 << 20;

fn dev_assets(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.assets";
    let budget = match get(p, "maxBytes") {
        None | Some(Value::Null) => DATA_BYTES,
        Some(v) => v.as_u64().filter(|n| *n >= 1_000).ok_or_else(|| bad(cmd, "maxBytes: a whole number of at least 1000"))? as usize,
    }
    .min(MAX_DATA_BYTES);
    let wanted: Option<Vec<&str>> = match get(p, "files") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) if a.iter().all(Value::is_string) => Some(a.iter().filter_map(Value::as_str).collect()),
        Some(_) => return Err(bad(cmd, "files: a list of file names from the manifest")),
    };
    // The layers are named: what is read never follows the selection.
    if get(p, "ids").is_none() && get(p, "id").is_none() {
        return Err(bad(cmd, "ids: the layers (a screen's id) whose pictures and vectors to read"));
    }
    let ids = req_targets(cmd, s, p)?;
    let doc = s.doc()?;
    let found = assets(doc, &ids);
    let (files, skipped) = collect(doc, &found);
    let (mut listed, mut later, mut too_large) = (Vec::new(), Vec::new(), Vec::new());
    let mut used = 0;
    for file in files.values().filter(|f| wanted.as_ref().is_none_or(|w| w.contains(&f.name.as_str()))) {
        // SVG and XML are text; everything else is base64.
        let text = matches!(file.format.as_str(), "svg" | "xml").then(|| std::str::from_utf8(&file.bytes).ok()).flatten();
        let weight = text.map_or_else(|| file.bytes.len().div_ceil(3) * 4, str::len);
        if weight > budget {
            let why = if weight > MAX_DATA_BYTES {
                "larger than one answer can be: export it from the app, or with export_assets on the machine that holds the file"
            } else {
                "larger than maxBytes: ask for it with a higher maxBytes"
            };
            too_large.push(json!({"file": file.name, "bytes": file.bytes.len(), "why": why}));
        } else if used + weight > budget {
            later.push(json!({"file": file.name, "bytes": file.bytes.len()}));
        } else {
            used += weight;
            let mut e = entry(file);
            e["mimeType"] = json!(mime_type(&file.format));
            match text {
                Some(text) => e["text"] = json!(text),
                None => e["data"] = json!(base64::engine::general_purpose::STANDARD.encode(file.bytes.as_slice())),
            }
            listed.push(e);
        }
    }
    let mut out = json!({"assets": listed, "skipped": skipped});
    let unknown: Vec<&str> = wanted.iter().flatten().filter(|n| !files.contains_key(**n)).copied().collect();
    if !unknown.is_empty() {
        out["unknown"] = json!(unknown);
    }
    if !later.is_empty() {
        out["remaining"] = json!(later);
    }
    if !too_large.is_empty() {
        out["tooLarge"] = json!(too_large);
    }
    if found.len() >= MAX_ASSETS {
        out["truncated"] = json!({"maxAssets": MAX_ASSETS, "hint": "call again with the ids of the parts you need"});
    }
    Ok(out)
}

/// Whether `path` already holds exactly `file`.
fn already_there(path: &std::path::Path, file: &File) -> bool {
    file_access::metadata(path).is_ok_and(|m| m.len() == file.bytes.len() as u64)
        && file_access::read_capped(path, MAX_COMPARE).is_ok_and(|bytes| bytes == *file.bytes)
}

fn export_assets(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "file.exportAssets";
    let dir = match get(p, "dir") {
        None | Some(Value::Null) => None,
        Some(Value::String(d)) if !d.trim().is_empty() => Some(d.clone()),
        Some(_) => return Err(bad(cmd, "dir: a folder")),
    };
    let doc = s.doc()?;
    // Nothing named and nothing selected: the whole page. Anything named must be layers.
    let named = get(p, "ids").is_some() || get(p, "id").is_some();
    let ids = if !named && s.selection().is_empty() { vec![s.page()?] } else { req_targets(cmd, s, p)? };
    let found = assets(doc, &ids);
    let (files, skipped) = collect(doc, &found);
    let mut listed = Vec::with_capacity(files.len());
    let (mut written, mut reused) = (0usize, 0usize);
    for file in files.values() {
        let mut entry = entry(file);
        if let Some(d) = &dir {
            let path = std::path::Path::new(d).join(&file.name);
            if already_there(&path, file) {
                reused += 1;
            } else {
                file_access::create_dir_all(d)?;
                file_access::write(&path, &file.bytes)?;
                written += 1;
            }
            entry["path"] = json!(path.to_string_lossy());
        }
        listed.push(entry);
    }
    let mut out = json!({"assets": listed, "skipped": skipped});
    if found.len() >= MAX_ASSETS {
        out["truncated"] = json!({"maxAssets": MAX_ASSETS, "hint": "call again with the ids of the parts you need"});
    }
    if let Some(d) = &dir {
        out["dir"] = json!(d);
        out["written"] = json!(written);
        out["reused"] = json!(reused);
    }
    Ok(out)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "file.exportAssets",
            "Export assets",
            "{ids? (default the selection, else the page), dir? (write them there; without it they are only listed)}  the images and vectors in and under the layers as files named by their content: images as the file's original bytes, vectors as SVG, layers with export settings by those settings. A file already there isn't written again  → {assets: [{file, hash, source: original|vector|rendered, format, bytes, width?, height?, layers, adjustments?, path?}], skipped: [{id, name, why}], dir?, written?, reused?, truncated?}",
            false,
            export_assets
        ),
        spec!(
            "dev.assets",
            "Read assets",
            "{ids (the layers), files? [names from the manifest, to fetch only those], maxBytes? (default 4 MiB of data, at most 7 MiB), expectRevision?}  the pictures and vectors of those layers as data, under the names file.exportAssets and the generated code use; nothing is written  → {revision, assets: [{file, mimeType, bytes, hash, source, format, width?, height?, layers, adjustments?, data (base64) | text (SVG)}], skipped, unknown?, remaining? [{file, bytes}] (ask again with files), tooLarge? [{file, bytes, why}], truncated?}",
            false,
            |s, p| crate::handoff::at_revision(s, "dev.assets", p, dev_assets)
        ),
    ]
}
