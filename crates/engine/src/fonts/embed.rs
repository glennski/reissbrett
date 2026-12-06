//! Embedding font files in the document (RSB-113, point 6): `font.embed`, `font.unembed` and
//! `font.embedded`. It is optional and never the default: a convenience for passing a file on,
//! mainly with a custom font, like "Document Fonts" in a layout app. Nothing is embedded unless
//! someone asks, a saved file carries the fonts only while the document has any, and an export to a
//! format with no place for them (`.fig`, Penpot) leaves them out and says so.
//!
//! The licence question is the user's, with one limit the font itself sets: a font whose `fsType`
//! flags forbid embedding it (or allow it only to view and print, which a design file that is opened
//! to be edited is not) is not offered, and the refusal says why. A font built into the app is not
//! offered either: every copy has it.
//!
//! On opening, an embedded font is a source for a family the machine lacks ([`activate`]): it is
//! used from memory, with no download and no consent (it is the document's own data), and never
//! takes the place of an installed font.

use std::collections::BTreeSet;
use std::sync::Arc;

use reissbrett_doc::{Document, EmbeddedFont, EmbeddedFonts, MAX_EMBEDDED_FONT_BYTES};
use reissbrett_text::fontdb::FontBytes;
use reissbrett_text::fontfile::{Embedding, EmbeddingRights, embedding_rights, read_faces};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::params::{get, string};
use crate::{Result, Session, bad, spec};

/// Why a family is not offered for embedding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No font of that name is installed here, so there is no file to embed.
    NotInstalled,
    /// Built into the app: every copy has it.
    BuiltIn,
    /// The licence flags (`fsType`) of one of its files do not allow it.
    Licence(String),
    /// A limit of the document (file size, count).
    Limit(String),
}

impl Refusal {
    /// The reason in words, for `family`.
    pub fn why(&self, family: &str) -> String {
        match self {
            Self::NotInstalled => format!("{family} isn't installed here, so there is no font file to embed"),
            Self::BuiltIn => format!("{family} is built into Reißbrett and every copy has it: embedding it would only make the file larger"),
            Self::Licence(note) => format!("{family}: {note}"),
            Self::Limit(why) => format!("{family}: {why}"),
        }
    }
}

/// What the font's licence flags say about embedding it in a design file: `None` when they allow it.
/// A design file is opened to be edited, so "view and print only" does not allow it.
pub fn licence_refusal(rights: &EmbeddingRights) -> Option<String> {
    let fs = rights.fs_type.map(|v| format!(" (fsType {v})")).unwrap_or_default();
    match rights.embedding {
        Embedding::Restricted => Some(format!("its licence flags{fs} forbid embedding the font in a document")),
        Embedding::PreviewPrint => Some(format!(
            "its licence flags{fs} allow embedding only to view and print, not to edit with it, and a design file is opened to be edited"
        )),
        _ if rights.bitmap_only => Some(format!("its licence flags{fs} allow embedding only bitmaps of the glyphs, which a design file cannot use")),
        _ => None,
    }
}

/// The font files of an installed family, ready to embed.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The family as installed.
    pub family: String,
    pub files: Vec<EmbeddedFont>,
    /// The strictest licence flags of its files (`None`: none could be read).
    pub rights: Option<EmbeddingRights>,
}

impl Plan {
    /// The bytes of all the files.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes.len() as u64).sum()
    }
}

/// The families an open document's faces come from only through an embedded font: nothing installed
/// or built in has them.
fn document_only(family: &str) -> bool {
    let files = reissbrett_text::family_files(family);
    files.document && files.files.is_empty() && !files.built_in && !files.session
}

/// The font files of `family` that would be embedded, or why not. Reads what the font database
/// holds (installed files and fonts loaded for the session), never a path of the caller's.
pub fn plan(family: &str) -> std::result::Result<Plan, Refusal> {
    let family = family.trim();
    if !reissbrett_text::has_family(family) {
        return Err(Refusal::NotInstalled);
    }
    let origin = reissbrett_text::family_files(family);
    if origin.files.is_empty() && origin.built_in && !origin.session && !origin.document {
        return Err(Refusal::BuiltIn);
    }
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    let mut rights: Option<EmbeddingRights> = None;
    for style in reissbrett_text::family_styles(family) {
        let Some(face) = reissbrett_text::find_face(family, &style) else { continue };
        // A face built into the app is every copy's: its file is not embedded.
        if matches!(face.bytes, FontBytes::Static(_)) {
            continue;
        }
        let bytes = face.bytes.data();
        let hash = reissbrett_format::content_hash(bytes);
        if !seen.insert(hash.clone()) {
            continue;
        }
        let faces = read_faces(bytes);
        // Every face of the file counts, so a collection is as strict as its strictest face.
        for f in &faces {
            if let Some(r) = embedding_rights(bytes, f.index) {
                rights = Some(rights.map_or(r, |old| old.strictest(r)));
            }
        }
        let mut families: Vec<String> = Vec::new();
        for f in &faces {
            if !families.contains(&f.family) {
                families.push(f.family.clone());
            }
        }
        if families.is_empty() {
            continue;
        }
        let size = bytes.len() as u64;
        if size > MAX_EMBEDDED_FONT_BYTES {
            return Err(Refusal::Limit(format!(
                "a font file of {} is more than the {} one embedded file may take",
                human(size),
                human(MAX_EMBEDDED_FONT_BYTES)
            )));
        }
        files.push(EmbeddedFont { hash, families, name: format!("{} {}", face.family, face.style), bytes: Arc::new(bytes.to_vec()) });
    }
    if files.is_empty() {
        return Err(if origin.built_in { Refusal::BuiltIn } else { Refusal::NotInstalled });
    }
    if let Some(note) = rights.as_ref().and_then(licence_refusal) {
        return Err(Refusal::Licence(note));
    }
    Ok(Plan { family: family.to_string(), files, rights })
}

/// A size for a person: `1.4 MB`.
pub fn human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} bytes")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// What [`embed`] did for one family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub family: String,
    /// Files newly embedded.
    pub files: usize,
    /// Bytes they add to the document (before the archive's compression).
    pub bytes: u64,
}

/// What [`embed`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub embedded: Vec<Done>,
    /// Families that were embedded already, with every file.
    pub already: Vec<String>,
    /// Families that were not embedded, and why.
    pub refused: Vec<(String, Refusal)>,
}

/// Embed the font files of `families` in `fonts`, a document's embedded fonts. Each family is all
/// or nothing: a family any of whose files is refused leaves the list as it was. Takes the list, not
/// the document, so a call that adds nothing does not copy the document and push an undo step.
pub fn embed(fonts: &mut Arc<EmbeddedFonts>, families: &[String]) -> Outcome {
    let mut out = Outcome::default();
    let mut seen = BTreeSet::new();
    for family in families.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        if !seen.insert(family.to_lowercase()) {
            continue;
        }
        let plan = match plan(family) {
            Ok(p) => p,
            Err(r) => {
                out.refused.push((family.to_string(), r));
                continue;
            }
        };
        let mut next: EmbeddedFonts = (**fonts).clone();
        let mut added = (0usize, 0u64);
        let mut failed = None;
        for file in &plan.files {
            let size = file.bytes.len() as u64;
            match next.insert(file.clone()) {
                Ok(true) => added = (added.0 + 1, added.1 + size),
                Ok(false) => {}
                Err(why) => {
                    failed = Some(why);
                    break;
                }
            }
        }
        match failed {
            Some(why) => out.refused.push((plan.family, Refusal::Limit(why))),
            None if added.0 == 0 => out.already.push(plan.family),
            None => {
                *fonts = Arc::new(next);
                out.embedded.push(Done { family: plan.family, files: added.0, bytes: added.1 });
            }
        }
    }
    out
}

/// Stop embedding `families` in `doc`. Returns what was dropped (family, bytes freed) and the
/// families that were not embedded.
pub fn unembed(doc: &mut Document, families: &[String]) -> (Vec<(String, u64)>, Vec<String>) {
    let mut removed = Vec::new();
    let mut absent = Vec::new();
    for family in families.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        if !doc.embedded_fonts.has_family(family) {
            absent.push(family.to_string());
            continue;
        }
        let freed = Arc::make_mut(&mut doc.embedded_fonts).remove_family(family);
        removed.push((family.to_string(), freed));
    }
    (removed, absent)
}

/// Use the fonts `doc` embeds for the families this machine lacks, so its text draws in them and
/// the families are not missing. A file whose families are all here is left alone: an installed
/// font is never replaced by an embedded one. Called when a document is opened.
pub fn activate(doc: &Document) {
    // Decided before anything is loaded: loading one file of a family makes the family known, and
    // its other files (Bold, Italic, ...) would then look unneeded.
    let wanted: Vec<_> = doc.embedded_fonts.iter().filter(|f| f.families.iter().any(|fam| !reissbrett_text::has_family(fam))).collect();
    for f in wanted {
        reissbrett_text::load_document_font_bytes(f.bytes.as_ref().clone());
    }
}

/// The families of `doc` that only its embedded fonts provide on this machine, sorted: the ones the
/// Missing fonts window lists as "in document".
pub fn provided_by_document(doc: &Document) -> Vec<String> {
    doc.embedded_fonts.families().into_iter().filter(|f| document_only(f)).collect()
}

/// Whether `family` is available here only through a document's embedded font, and `doc` does not
/// embed it: a family left loaded by another document is still missing for this one.
pub(crate) fn provided_by_other_document(doc: &Document, family: &str) -> bool {
    document_only(family) && !doc.embedded_fonts.has_family(family)
}

/// The `embeddedFonts` entry of a save or export result: what the file carries (`None`: nothing).
pub fn saved_note(fonts: &EmbeddedFonts) -> Option<Value> {
    (!fonts.is_empty()).then(|| {
        json!({
            "files": fonts.len(),
            "bytes": fonts.total_bytes(),
            "families": fonts.families(),
            "note": "the fonts are saved in the file; it is larger by their size (compressed in the archive)",
        })
    })
}

/// The `embeddedFontsLoss` entry of an export to a format that cannot carry them.
pub fn loss(doc: &Document) -> Value {
    doc.embedded_fonts
        .families()
        .into_iter()
        .map(|family| {
            let bytes: u64 = doc.embedded_fonts.for_family(&family).map(|f| f.bytes.len() as u64).sum();
            json!({"family": family, "bytes": bytes})
        })
        .collect()
}

fn families_param(cmd: &str, p: &Value) -> Result<Vec<String>> {
    let mut out = Vec::new();
    match get(p, "families") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            for v in list {
                out.push(v.as_str().ok_or_else(|| bad(cmd, "`families` is a list of family names"))?.to_string());
            }
        }
        Some(_) => return Err(bad(cmd, "`families` is a list of family names")),
    }
    out.extend(string(p, "family"));
    if out.iter().all(|f| f.trim().is_empty()) {
        return Err(bad(cmd, "name the font families: `families` (a list) or `family`"));
    }
    Ok(out)
}

fn font_embed(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "font.embed";
    let families = families_param(CMD, p)?;
    let mut fonts = s.doc()?.embedded_fonts.clone();
    let out = embed(&mut fonts, &families);
    if !out.embedded.is_empty() {
        s.doc_mut()?.embedded_fonts = fonts;
    }
    let refused: Vec<Value> = out.refused.iter().map(|(f, r)| json!({"family": f, "reason": r.why(f)})).collect();
    if out.embedded.is_empty() && out.already.is_empty() {
        // Nothing was embedded: that is not a success, so it is an error that says why for each.
        let reasons: Vec<String> = out.refused.iter().map(|(f, r)| r.why(f)).collect();
        return Err(bad(CMD, reasons.join("; ")));
    }
    let added: u64 = out.embedded.iter().map(|d| d.bytes).sum();
    let doc = s.doc()?;
    let mut result = json!({
        "embedded": out.embedded.iter().map(|d| json!({"family": d.family, "files": d.files, "bytes": d.bytes})).collect::<Vec<_>>(),
        "alreadyEmbedded": out.already,
        "refused": refused,
        "addedBytes": added,
        "totalBytes": doc.embedded_fonts.total_bytes(),
        "files": doc.embedded_fonts.len(),
        "note": format!(
            "The document is larger by {} once saved (the archive compresses it); the next file.save writes the font files. A .fig or Penpot export leaves them out. font.unembed takes them out again.",
            human(added)
        ),
    });
    if !out.refused.is_empty() {
        result["warning"] = json!(format!("{} of the families were not embedded: see `refused`", out.refused.len()));
    }
    Ok(result)
}

fn font_unembed(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "font.unembed";
    let families = families_param(CMD, p)?;
    let (removed, absent) = unembed(s.doc_mut()?, &families);
    if removed.is_empty() {
        return Err(bad(CMD, format!("{} isn't embedded in this document (font.embedded lists what is)", absent.join(", "))));
    }
    Ok(json!({
        "removed": removed.iter().map(|(f, b)| json!({"family": f, "bytes": b})).collect::<Vec<_>>(),
        "notEmbedded": absent,
        "freedBytes": removed.iter().map(|(_, b)| *b).sum::<u64>(),
        "totalBytes": s.doc()?.embedded_fonts.total_bytes(),
    }))
}

fn rights_json(rights: Option<&EmbeddingRights>) -> Value {
    match rights {
        Some(r) => json!({"embedding": r.embedding.name(), "fsType": r.fs_type, "noSubsetting": r.no_subsetting, "bitmapOnly": r.bitmap_only}),
        None => Value::Null,
    }
}

/// What can be said of `family` for the Fonts window: whether the document embeds it, and whether
/// it could be.
fn candidate(doc: &Document, family: &str) -> Value {
    let embedded = doc.embedded_fonts.has_family(family);
    let bytes: u64 = doc.embedded_fonts.for_family(family).map(|f| f.bytes.len() as u64).sum();
    match plan(family) {
        Ok(plan) => json!({
            "family": plan.family, "embedded": embedded, "allowed": true, "files": plan.files.len(), "bytes": plan.bytes(),
            "embeddedBytes": bytes, "licence": rights_json(plan.rights.as_ref()),
        }),
        Err(refusal) => {
            let kind = match refusal {
                Refusal::NotInstalled => "not-installed",
                Refusal::BuiltIn => "built-in",
                Refusal::Licence(_) => "licence",
                Refusal::Limit(_) => "limit",
            };
            json!({"family": family, "embedded": embedded, "allowed": false, "reason": refusal.why(family), "embeddedBytes": bytes, "refusal": kind})
        }
    }
}

fn font_embedded(s: &mut Session, p: &Value) -> Result<Value> {
    let doc = s.doc()?;
    let families: Vec<Value> = doc
        .embedded_fonts
        .families()
        .into_iter()
        .map(|family| {
            let files: Vec<&EmbeddedFont> = doc.embedded_fonts.for_family(&family).collect();
            let bytes: u64 = files.iter().map(|f| f.bytes.len() as u64).sum();
            let source = if document_only(&family) { "in document" } else { "installed" };
            json!({"family": family, "files": files.len(), "bytes": bytes, "source": source})
        })
        .collect();
    let mut out = json!({
        "files": doc.embedded_fonts.len(),
        "totalBytes": doc.embedded_fonts.total_bytes(),
        "families": families,
        "note": "embedding is optional and off by default; font.embed {families} adds a family's files to this document",
    });
    if let Some(family) = string(p, "family") {
        out["candidate"] = candidate(doc, &family);
    }
    Ok(out)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "font.embed",
            "Embed fonts in the document",
            "{families (names) | family (one name)}  optionally saves the font files of installed families in the document, to pass the file on (mainly custom fonts): a machine without the family then uses them, with no download. Never the default; the file grows by their size (the result says by how much). The licence is the user's question, but a font whose OS/2 fsType forbids embedding (or allows it to view and print only) is refused with the reason, and so is one built into the app; the whole call fails when none could be embedded. A .fig or Penpot export leaves embedded fonts out and says so. Undoable → {embedded: [{family, files, bytes}], alreadyEmbedded, refused: [{family, reason}], addedBytes, totalBytes, files, note, warning?}",
            true,
            font_embed
        ),
        spec!(
            "font.unembed",
            "Stop embedding fonts",
            "{families (names) | family (one name)}  takes the font files of these families out of the document again (the installed fonts are untouched). Undoable → {removed: [{family, bytes}], notEmbedded, freedBytes, totalBytes}",
            true,
            font_unembed
        ),
        spec!(
            "font.embedded",
            "Embedded fonts",
            "{family? (also say whether this family could be embedded: `candidate` has allowed, its size, its licence flags or why not)}  the font files this document carries → {files, totalBytes, families: [{family, files, bytes, source (in document: the machine has no other copy | installed)}], candidate?, note}",
            false,
            font_embedded
        ),
    ]
}

#[cfg(test)]
#[path = "embed_tests.rs"]
mod tests;
