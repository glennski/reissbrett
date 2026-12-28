//! Fonts a document names that this machine doesn't have (#752): text layers, their styled
//! ranges, text styles and the string variables bound to a font family. Text in such a family
//! is drawn in a fallback font, so the user is told which ones are missing. Once such a font is
//! there, [`refit`] lets auto-sizing text measure its box in it again.

use std::collections::{BTreeMap, BTreeSet};

use reissbrett_doc::{Document, NodeId, NodeKind, StyleKind, VariableValue, Variables};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::params::{get, req_targets};
use crate::{Result, Session, spec};

/// A family the document names that no installed or built-in font provides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// As the document spells it.
    pub family: String,
    /// Text layers that use it (0: only a text style or a variable names it).
    pub layers: usize,
    /// The font store source it can be downloaded from (`Google Fonts`, `Noto`).
    pub source: Option<String>,
}

/// The families `doc` names that the font database doesn't have, by name. On the desktop the
/// installed fonts are indexed in the background: ask once that's done
/// (`reissbrett_text::installed_fonts_known`), or every installed family counts as missing.
pub fn missing(doc: &Document) -> Vec<Missing> {
    // Lower-case family → (spelling, layers).
    let mut used: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut add = |family: &str, layer: bool| {
        let family = family.trim();
        if family.is_empty() {
            return;
        }
        let e = used.entry(family.to_lowercase()).or_insert_with(|| (family.to_string(), 0));
        e.1 += usize::from(layer);
    };
    for n in doc.nodes() {
        if let NodeKind::Text(t) = &n.kind {
            let mut families: Vec<&str> = t.spans().into_iter().map(|(_, _, st)| st.font_family.as_str()).collect();
            families.push(&t.style.font_family);
            families.sort_by_key(|f| f.trim().to_lowercase());
            families.dedup_by_key(|f| f.trim().to_lowercase());
            for f in families {
                add(f, true);
            }
        }
        if let Some(var) = n.bound.get("fontFamily") {
            for f in string_values(&doc.variables, var) {
                add(&f, false);
            }
        }
    }
    for st in &doc.styles {
        if let StyleKind::Text { style, .. } = &st.kind {
            add(&style.font_family, false);
        }
        if let Some(var) = st.bound.get("fontFamily") {
            for f in string_values(&doc.variables, var) {
                add(&f, false);
            }
        }
    }
    used.into_values()
        // The document's own embedded fonts are not missing (they are used from memory, see
        // `embed::activate`); a family only another document's embedded font provides still is.
        .filter(|(family, _)| {
            !doc.embedded_fonts.has_family(family) && (!reissbrett_text::has_family(family) || embed::provided_by_other_document(doc, family))
        })
        .map(|(family, layers)| Missing { source: source(&family), family, layers })
        .collect()
}

/// A family's download ([`downloads`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download {
    /// Bytes downloaded of all its files.
    Running { done: u64, total: u64 },
    /// Installed and scanned: the next `font.download` of it fits the open document's text.
    Installed,
    /// Why it failed (nothing was installed).
    Failed(String),
}

#[cfg(not(target_arch = "wasm32"))]
pub use download::{
    ALLOW_DOWNLOADS_ENV, allow_downloads, allow_downloads_for_process, disallow_downloads, downloadable, downloads, downloads_allowed, source,
};

/// The browser downloads into its own storage, on request ([`web_manager`]).
#[cfg(target_arch = "wasm32")]
pub use web_manager::{allow_downloads, disallow_downloads, downloadable, downloads, downloads_allowed, source};

/// Every string value of variable `id` in any mode, following aliases (each variable once).
fn string_values(vars: &Variables, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut todo = vec![id.to_string()];
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(var) = vars.get_by_id(&id) else { continue };
        for v in var.values.values() {
            match v {
                VariableValue::String(s) => out.push(s.clone()),
                VariableValue::Alias(a) => todo.push(a.clone()),
                _ => {}
            }
        }
    }
    out
}

/// Auto-sizing text layers measure their boxes again: a box measured while its family was missing
/// (in a fallback font) follows the real face once that's installed or loaded. Only layers under
/// `under` (every layer: `None`) that use one of `families` (any family: `None`). Returns the
/// layers whose size changed.
pub fn refit(doc: &mut Document, under: Option<&[NodeId]>, families: Option<&[String]>) -> Vec<NodeId> {
    let ids = stale_text(doc, under, families);
    apply_refit(doc, &ids);
    ids
}

/// The text layers (under `under`, in `families`) whose box no longer fits their text, read-only.
fn stale_text(doc: &Document, under: Option<&[NodeId]>, families: Option<&[String]>) -> Vec<NodeId> {
    let want: Option<BTreeSet<String>> = families.map(|f| f.iter().map(|x| x.trim().to_lowercase()).collect());
    let scope: Option<BTreeSet<NodeId>> = under.map(|ids| ids.iter().flat_map(|i| doc.subtree(*i)).collect());
    doc.nodes()
        .filter(|n| scope.as_ref().is_none_or(|s| s.contains(&n.id)))
        .filter(|n| {
            let NodeKind::Text(t) = &n.kind else { return false };
            let uses = |w: &BTreeSet<String>| {
                w.contains(&t.style.font_family.trim().to_lowercase())
                    || t.spans().iter().any(|(_, _, st)| w.contains(&st.font_family.trim().to_lowercase()))
            };
            want.as_ref().is_none_or(uses)
                && reissbrett_text::auto_size(n).is_some_and(|(w, h)| (w - n.width).abs() > 1e-6 || (h - n.height).abs() > 1e-6)
        })
        .map(|n| n.id)
        .collect()
}

/// Fit the boxes of `ids` to their text again.
fn apply_refit(doc: &mut Document, ids: &[NodeId]) {
    if !ids.is_empty() {
        let before = doc.clone();
        doc.mark_dirty(ids.iter().copied());
        crate::normalize(doc, &before);
    }
}

/// [`refit`] in the open document, if there is one. It looks first and takes the document for
/// writing only when a box is stale: writing copies the document the file was saved from, and a
/// document that differs from it counts as changed, so a font that fits every box must not mark
/// the document as having unsaved changes.
pub(crate) fn refit_open(s: &mut Session, under: Option<&[NodeId]>, families: Option<&[String]>) -> Vec<NodeId> {
    let Ok(doc) = s.doc() else { return Vec::new() };
    let ids = stale_text(doc, under, families);
    if ids.is_empty() {
        return ids;
    }
    if let Ok(doc) = s.doc_mut() {
        apply_refit(doc, &ids);
    }
    ids
}

/// `text.refit`: the layers `ids` names (an `ids` that isn't a list of layers is refused), else the
/// whole document.
fn refit_text(s: &mut Session, p: &Value) -> Result<Value> {
    let under = match get(p, "ids") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_targets("text.refit", s, p)?),
    };
    s.doc()?;
    Ok(json!({"refitted": refit_open(s, under.as_deref(), None)}))
}

/// `font.manager`: the Fonts window.
fn font_manager(s: &mut Session, p: &Value) -> Result<Value> {
    let tab = crate::params::string(p, "tab").unwrap_or_else(|| "installed".into());
    if !["installed", "store", "add"].contains(&tab.as_str()) {
        return Err(crate::bad("font.manager", "`tab` is installed, store or add"));
    }
    s.request_ui("dialog.fonts", json!({"tab": tab}));
    Ok(json!({"tab": tab}))
}

fn missing_fonts(s: &mut Session, _: &Value) -> Result<Value> {
    let families: Vec<Value> = missing(s.doc()?).into_iter().map(|m| json!({"family": m.family, "layers": m.layers, "source": m.source})).collect();
    // What the document's embedded fonts provide is not missing: it is listed apart, as "in document".
    let in_document = embed::provided_by_document(s.doc()?);
    s.request_ui("dialog.missingFonts", json!({}));
    Ok(json!({"families": families, "inDocument": in_document}))
}

/// The font commands: `text.missingFonts`, `text.refit`, and on the desktop [`download`]'s.
pub fn specs() -> Vec<CommandSpec> {
    #[allow(unused_mut)]
    let mut list = vec![
        spec!(
            "text.missingFonts",
            "Missing fonts",
            "{}  fonts the open document names that aren't installed (text layers, styled ranges, text styles, font family variables); the app shows them → {families: [{family, layers, source (the font store source font.download gets it from, or null)}], inDocument: [family] (the document's embedded fonts provide these: not missing, `font.embedded` says more)}",
            false,
            missing_fonts
        ),
        spec!(
            "text.refit",
            "Fit text to fonts",
            "{ids? (these layers and the text in them; default: the whole document)}  auto-sizing text measures its box again, e.g. a box measured in a fallback font while its family was missing → {refitted: [ids whose size changed]}",
            true,
            refit_text
        ),
        spec!(
            "font.manager",
            "Fonts",
            "{tab? (installed|store|add)}  opens the Fonts window: the installed families and where they come from, the font store to search and download from, and adding the user's own font files (on the desktop where they are, in the browser by uploading them). The same is done by font.installed, font.search, font.info, font.download, font.add and font.remove",
            false,
            font_manager
        ),
    ];
    list.extend(replace::specs());
    list.extend(embed::specs());
    list.extend(consent::specs());
    #[cfg(not(target_arch = "wasm32"))]
    {
        list.extend(download::specs());
        list.extend(manager::specs());
    }
    #[cfg(target_arch = "wasm32")]
    list.extend(web_manager::specs());
    list
}

pub mod consent;
pub mod embed;
pub mod listing;
pub mod replace;
pub use embed::activate as activate_embedded;
pub use replace::{missing_hint, missing_note};
// The browser's font logic builds on every target so it is tested natively; only the browser
// registers its commands and uses it.
pub mod web;
pub mod web_manager;

#[cfg(not(target_arch = "wasm32"))]
pub mod download;
#[cfg(not(target_arch = "wasm32"))]
pub mod manager;

#[cfg(test)]
mod replace_tests;
#[cfg(test)]
mod tests;
