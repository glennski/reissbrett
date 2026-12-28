//! The font manager in the browser (RSB-114): what the Fonts and Missing fonts windows read and the
//! `font.*` commands the page registers. It answers with the shapes the desktop's
//! [`super::manager`] does ([`super::listing`]), so the windows, the CLI-style commands and the
//! page's automation interface say the same things in both. The decisions are in [`super::web`];
//! this module lists, parses parameters and builds results.
//!
//! Differences from the desktop, all said in the commands' docs: a font is downloaded into the
//! browser's storage and not into a folder, a font the user adds is uploaded (`name` and `data`,
//! not a path) and kept in the browser, and `font.remove` deletes both kinds. `font.forget` does
//! not exist here: there is no file of the user's to stop using.

use std::collections::BTreeSet;

use reissbrett_text::fontfile::{EmbeddingRights, embedding_rights};
use serde_json::{Value, json};

use super::Download;
use super::listing::{FileInfo, Found, Info, Installed, Origin, found_json, info_json, installed_json, rights_json};
use super::web::{Kind, MAX_UPLOAD_BYTES, Record, Requested, global, index};
use crate::cmd::CommandSpec;
use crate::params::{req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// The name of the source `family` can be downloaded from (`Google Fonts`, `Noto`), if any.
pub fn source(family: &str) -> Option<String> {
    let index = index();
    index.family(family.trim()).and_then(|f| index.source_of(f)).map(|s| s.name.clone())
}

/// The families the font store has that aren't installed and have `query` in their name (any
/// case), sorted by name, each once.
pub fn downloadable(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let named: std::collections::BTreeMap<String, &str> =
        index().families().iter().map(|f| (f.family.to_lowercase(), f.family.as_str())).filter(|(k, _)| k.contains(&q)).collect();
    named.into_values().filter(|f| !reissbrett_text::has_family(f)).map(str::to_string).collect()
}

/// Whether the user turned downloading fonts on (the browser keeps the choice).
pub fn downloads_allowed() -> bool {
    global().downloads_allowed()
}

/// Turn downloading fonts on, from the user's own click in a window, never from a command.
pub fn allow_downloads() -> std::result::Result<(), String> {
    global().allow_downloads();
    Ok(())
}

/// Turn downloading fonts off again, from the user's own click in Preferences, never from a command.
pub fn disallow_downloads() -> std::result::Result<(), String> {
    global().disallow_downloads();
    Ok(())
}

/// This page's downloads: (family, state).
pub fn downloads() -> Vec<(String, Download)> {
    global().downloads()
}

fn mine<'a>(records: &'a [Record], family: &str) -> Vec<&'a Record> {
    records.iter().filter(|r| r.families.iter().any(|f| f.eq_ignore_ascii_case(family))).collect()
}

/// The installed families with `query` in their name (any case), sorted by name, each with where
/// it comes from: built in, downloaded here, uploaded here, or a font of this computer the browser
/// named (Local Font Access).
pub fn installed(query: &str) -> Vec<Installed> {
    let q = query.trim().to_lowercase();
    let records = global().records();
    let index = index();
    reissbrett_text::family_origins()
        .into_iter()
        .filter(|(family, _)| family.to_lowercase().contains(&q))
        .map(|(family, files)| {
            let kept = mine(&records, &family);
            let mut origins = BTreeSet::new();
            if files.built_in {
                origins.insert(Origin::BuiltIn);
            }
            for r in &kept {
                origins.insert(if r.kind == Kind::Downloaded { Origin::Store } else { Origin::Upload });
            }
            if files.session && kept.is_empty() {
                origins.insert(Origin::Session);
            }
            if files.document {
                origins.insert(Origin::Document);
            }
            if origins.is_empty() {
                origins.insert(Origin::System);
            }
            let from_store = kept.iter().any(|r| r.kind == Kind::Downloaded).then(|| index.family(&family)).flatten();
            Installed {
                store_source: from_store.and_then(|f| index.source_of(f)).map(|s| s.name.clone()),
                license: from_store.map(|f| f.license.clone()),
                origins: origins.into_iter().collect(),
                user_paths: Vec::new(),
                family,
            }
        })
        .collect()
}

/// The font store's families with `query` in their name (any case), sorted by name, at most
/// `limit` of them, and how many match in all. No request: it reads the bundled index.
pub fn search(query: &str, limit: usize) -> (usize, Vec<Found>) {
    let q = query.trim().to_lowercase();
    let index = index();
    let mut hits: Vec<&craft_font_store::Family> = index.families().iter().filter(|f| f.family.to_lowercase().contains(&q)).collect();
    hits.sort_by_key(|f| (f.family.to_lowercase(), f.source.clone()));
    let total = hits.len();
    let found = hits
        .into_iter()
        .take(limit)
        .map(|f| Found {
            family: f.family.clone(),
            source: index.source_of(f).map(|s| s.name.clone()).unwrap_or_default(),
            categories: f.categories.clone(),
            license: f.license.clone(),
            files: f.files.len(),
            bytes: f.size(),
            installed: reissbrett_text::has_family(&f.family),
        })
        .collect();
    (total, found)
}

/// Describe the installed `family`: where it comes from, its styles, the files kept here and what
/// its licence flags say about embedding it in exports.
pub fn info(family: &str) -> Result<Info> {
    const CMD: &str = "font.info";
    let family = family.trim();
    if !reissbrett_text::has_family(family) {
        return Err(bad(CMD, format!("{family} isn't installed")));
    }
    let listed = installed(family).into_iter().find(|i| i.family.eq_ignore_ascii_case(family));
    let records = global().records();
    let files: Vec<FileInfo> = mine(&records, family).into_iter().map(|r| FileInfo { name: r.file.clone(), rights: r.rights }).collect();
    let mut rights = files.iter().filter_map(|f| f.rights).reduce(EmbeddingRights::strictest);
    if files.is_empty() {
        // A built-in family has no file kept here: its face holds the bytes.
        rights = reissbrett_text::find_face(family, "Regular").and_then(|f| embedding_rights(f.bytes.data(), f.index));
    }
    Ok(Info {
        origins: listed.as_ref().map(|i| i.origins.clone()).unwrap_or_default(),
        styles: reissbrett_text::family_styles(family),
        more_files: false,
        files,
        rights,
        license: listed.and_then(|i| i.license),
        family: family.to_string(),
    })
}

fn state_json(family: &str, state: &Download) -> Value {
    match state {
        Download::Running { done, total } => json!({"family": family, "state": "downloading", "done": done, "total": total}),
        Download::Installed => json!({"family": family, "state": "installed"}),
        Download::Failed(error) => json!({"family": family, "state": "failed", "error": error}),
    }
}

/// `font.download`: queue the family's download (the page fetches it in the background), or report
/// the one under way; a family that is there fits the open document's text to it instead.
fn download(s: &mut Session, p: &Value) -> Result<Value> {
    let family = req_string("font.download", p, "family")?.trim().to_string();
    // Only a request that would fetch needs consent: a family that is here, or on its way, doesn't.
    let here = reissbrett_text::has_family(&family)
        || downloads().iter().any(|(f, st)| f.eq_ignore_ascii_case(&family) && !matches!(st, Download::Failed(_)));
    if !here && index().family(&family).is_some_and(|f| !s.font_consented(&f.source)) {
        return Err(EngineError::Disabled(
            "font.download".into(),
            "downloading fonts is turned off for this document until the user allows it in the app (Text ▸ Missing fonts or Text ▸ Fonts)".into(),
        ));
    }
    match global().request_download(index(), &family)? {
        Requested::Installed => {
            let refitted = crate::fonts::refit_open(s, None, Some(std::slice::from_ref(&family)));
            Ok(json!({"family": family, "state": "installed", "refitted": refitted}))
        }
        Requested::Running { family, done, total } => Ok(json!({"family": family, "state": "downloading", "done": done, "total": total})),
        Requested::Started { family, source, total, files } => Ok(json!({
            "family": family, "source": source, "state": "downloading", "done": 0, "total": total, "files": files,
            "note": "The browser fetches it in the background; call font.downloads for its progress.",
        })),
    }
}

fn downloads_cmd(s: &mut Session, _: &Value) -> Result<Value> {
    let list: Vec<Value> = downloads().iter().map(|(f, st)| state_json(f, st)).collect();
    Ok(json!({"allowed": s.font_downloads_allowed_here(), "downloads": list, "notes": global().notes()}))
}

fn installed_cmd(_: &mut Session, p: &Value) -> Result<Value> {
    let query = string(p, "query").unwrap_or_default();
    let mut list = installed(&query);
    if let Some(from) = string(p, "source") {
        list.retain(|f| f.origins.iter().any(|o| o.name() == from));
    }
    let families: Vec<Value> = list.iter().map(installed_json).collect();
    Ok(json!({"count": families.len(), "indexing": false, "families": families}))
}

fn search_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let query = string(p, "query").unwrap_or_default();
    let limit = crate::params::num(p, "limit").map_or(50, |n| n.clamp(1.0, 500.0) as usize);
    let (total, found) = search(&query, limit);
    let families: Vec<Value> = found.iter().map(found_json).collect();
    Ok(json!({"total": total, "families": families, "downloadsAllowed": s.font_downloads_allowed_here()}))
}

fn info_cmd(_: &mut Session, p: &Value) -> Result<Value> {
    Ok(info_json(&info(&req_string("font.info", p, "family")?)?))
}

/// The bytes of a base64 `data` (a `data:` URL prefix is allowed), refused before it is decoded
/// when it is longer than the largest file taken.
fn decode(data: &str) -> Result<Vec<u8>> {
    use base64::Engine as _;
    let data = data.split_once(',').map_or(data, |(_, d)| d).trim();
    if data.len() as u64 > MAX_UPLOAD_BYTES / 3 * 4 + 8 {
        return Err(bad("font.add", format!("`data` is longer than the {} MB a font file may have", MAX_UPLOAD_BYTES >> 20)));
    }
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| bad("font.add", format!("`data`: {e}")))
}

/// `font.add`: take an uploaded font file (`name`, `data`): it joins this page's fonts at once and is
/// kept in the browser for the next visit (written in the background).
fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "font.add";
    if string(p, "path").is_some() && string(p, "data").is_none() {
        return Err(bad(CMD, "the browser has no file paths: pass `name` (the file's name) and `data` (the file, base64)"));
    }
    let name = req_string(CMD, p, "name")?;
    let bytes = decode(&req_string(CMD, p, "data")?)?;
    let up = global().add_upload(&name, bytes)?;
    let refitted = crate::fonts::refit_open(s, None, Some(&up.families));
    let state = if up.unchanged { "unchanged" } else { "added" };
    let file = json!({"file": up.file, "state": state, "families": up.families, "licence": rights_json(up.rights)});
    let saving = !up.unchanged;
    Ok(json!({"families": up.families, "files": [file], "refitted": refitted, "saving": saving}))
}

/// `font.remove`: the fonts this browser keeps for a family go from the page and from the storage.
fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let r = global().remove(&req_string("font.remove", p, "family")?)?;
    let refitted = crate::fonts::refit_open(s, None, Some(&r.families));
    let note = "The fonts are deleted from this browser's storage and undo does not bring them back; font.download fetches a store font again (with downloads turned on), an uploaded font has to be uploaded again.";
    Ok(json!({"removed": r.families, "files": r.files, "refitted": refitted, "undoable": false, "note": note}))
}

/// The browser's font commands: the ones the desktop has under the same ids, with the browser's
/// meaning.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "font.download",
            "Download font",
            "{family}  downloads a missing font family from the font store (Google Fonts, Noto: files fetched through jsDelivr or GitHub, each checked against the font index's size and sha256) and keeps it in this browser's storage for the next visit; refused unless the user allowed downloads from that source for this file, which only they can, in the dialog the page shows before the first download (font.consents lists the permissions, kept in this browser). The browser fetches in the background: call again, or font.downloads, for the progress; once it is installed, the call fits the open document's text to it (text.refit) → {family, state: downloading|installed, done?, total?, refitted?}",
            true,
            download
        ),
        spec!(
            "font.downloads",
            "Font downloads",
            "{}  this page's font downloads, whether downloading fonts is turned on, and the notes about fonts the browser could not keep (its storage is full) → {allowed, downloads: [{family, state: downloading|installed|failed, done?, total?, error?}], notes: [text]}",
            false,
            downloads_cmd
        ),
        spec!(
            "font.installed",
            "Installed fonts",
            "{query? (in the name), source? (store|upload|system|built-in|session)}  the font families this page can use and where each comes from: `store` ones were downloaded and `upload` ones uploaded here (both kept in the browser, font.remove deletes them), `built-in` ones are in the app, `system` ones are fonts of this computer the browser named → {count, indexing, families: [{family, sources, removable, forgettable, paths, storeSource?, license?}]}",
            false,
            installed_cmd
        ),
        spec!(
            "font.search",
            "Search font store",
            "{query? (in the name), limit? (default 50, at most 500)}  the font store's families (Google Fonts, Noto), from the index built into the app: no request → {total, families: [{family, source, categories, license, files, bytes, installed}], downloadsAllowed}; font.download fetches one",
            false,
            search_cmd
        ),
        spec!(
            "font.info",
            "Font info",
            "{family}  an installed family's origin, styles and the files kept here, and what its licence flags (OS/2 fsType) allow about embedding it in PDF and SVG exports → {family, sources, styles, files: [{file, licence}], moreFiles, embedding: {embedding: allowed|preview-print|restricted|unflagged, fsType, noSubsetting, bitmapOnly, note}, license?}",
            false,
            info_cmd
        ),
        spec!(
            "font.add",
            "Add font file",
            "{name, data (base64)}  takes a font file the user uploads (.ttf, .otf or .woff2; the browser has no file paths): its families join this page's fonts at once, and the file is kept in this browser's storage and loaded at the next start, on this browser only. A file of another type, one that is no font, or one over 64 MB is refused; a full storage is said in font.downloads `notes` and the font works until the page reloads. The licence flags are reported in each file's `licence` → {families, files: [{file, state: added|unchanged, families, licence}], refitted: [ids], saving}",
            true,
            add
        ),
        spec!(
            "font.remove",
            "Remove font",
            "{family}  deletes the fonts this browser keeps for a family (downloaded or uploaded) from the page and the browser's storage, and text in it falls back to another font. Not undoable (the result says so). Built-in fonts and fonts of this computer are refused → {removed: [families], files, refitted: [ids], undoable: false, note}",
            false,
            remove
        ),
    ]
}

#[cfg(test)]
#[path = "web_manager_tests.rs"]
mod tests;
