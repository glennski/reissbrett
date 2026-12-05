//! The font files a document embeds (RSB-113), in a `.figcraft` archive: `fonts/index.json` and one
//! `fonts/<hash>` member per file (`<hash>` is the SHA-256 of the file, like an image's).
//!
//! The part is optional: a file that embeds nothing has neither member, so it is written as before
//! and an older reader never sees a change. A reader that does not know the part ignores it (and a
//! file it saves has lost the fonts). `index.json` is versioned: `{"version": 1, "fonts": [{hash,
//! families, name?}]}`; a bare list opens too, and of a newer block the entries that are understood
//! are read. A member that is damaged, too large or whose content is not its name is left out and
//! reported; the rest of the file opens.

use std::sync::Arc;

use craft_figcraft_format::NativeArchive;
use reissbrett_doc::{EMBEDDED_FONTS_VERSION, EmbeddedFont, EmbeddedFonts, MAX_EMBEDDED_FONT_BYTES, MAX_EMBEDDED_FONTS};
use serde_json::{Value, json};

use crate::{FormatError, Unpacked, clip, content_hash, io_err};

/// The index member.
pub(crate) const INDEX: &str = "fonts/index.json";
const PREFIX: &str = "fonts/";
/// The most the index may unpack to.
const MAX_INDEX_BYTES: u64 = 1024 * 1024;
const MAX_FAMILIES_PER_FILE: usize = 32;
const MAX_NAME_CHARS: usize = 200;

/// The archive member of the font file with `hash`.
pub(crate) fn member(hash: &str) -> String {
    format!("{PREFIX}{hash}")
}

/// A content hash as this format names a font member: 64 lower-case hex digits.
fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The bytes of `fonts/index.json` for `fonts` (`None`: nothing is embedded, nothing is written).
pub(crate) fn index_bytes(fonts: &EmbeddedFonts) -> Result<Option<Vec<u8>>, FormatError> {
    if fonts.is_empty() {
        return Ok(None);
    }
    let list: Vec<Value> = fonts
        .iter()
        .map(|f| {
            let mut entry = json!({"hash": f.hash, "families": f.families});
            if !f.name.is_empty() {
                entry["name"] = json!(f.name);
            }
            entry
        })
        .collect();
    let block = json!({"version": EMBEDDED_FONTS_VERSION, "fonts": list});
    serde_json::to_vec(&block).map(Some).map_err(io_err)
}

/// Whether `fonts` can be written: every member name is a valid hash of its bytes.
pub(crate) fn check(fonts: &EmbeddedFonts) -> Result<(), FormatError> {
    for f in fonts.iter() {
        if !is_valid_hash(&f.hash) || content_hash(f.bytes.as_slice()) != f.hash {
            return Err(FormatError::Io(format!("embedded font {}: its hash does not match its bytes", f.hash)));
        }
    }
    Ok(())
}

/// An error as a clause of an issue (without the "not a valid FigCraft file" prefix).
fn why(e: FormatError) -> String {
    match e {
        FormatError::Corrupt(m) | FormatError::Io(m) => m,
        other => other.to_string(),
    }
}

fn entries_of(index: Value) -> Vec<Value> {
    match index {
        Value::Array(list) => list,
        Value::Object(mut o) => match o.remove("fonts") {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The embedded fonts of an archive (none when it has no `fonts/index.json`), what could not be
/// read named in `issues`.
pub(crate) fn read(z: &mut impl NativeArchive, unpacked: &mut Unpacked, issues: &mut Vec<String>) -> EmbeddedFonts {
    let mut out = EmbeddedFonts::default();
    if !z.contains(INDEX) {
        return out;
    }
    let index = match unpacked
        .read(z, INDEX, MAX_INDEX_BYTES)
        .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| FormatError::Corrupt(e.to_string())))
    {
        Ok(v) => v,
        Err(e) => {
            issues.push(format!("the embedded fonts were skipped: {}", why(e)));
            return out;
        }
    };
    for entry in entries_of(index).into_iter().take(MAX_EMBEDDED_FONTS) {
        let Some(hash) = entry.get("hash").and_then(Value::as_str).map(str::to_string) else { continue };
        if !is_valid_hash(&hash) {
            issues.push("an embedded font with an invalid name was left out".to_string());
            continue;
        }
        let families: Vec<String> = entry
            .get("families")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(|f| clip(f.trim(), MAX_NAME_CHARS))
                    .filter(|f| !f.is_empty())
                    .take(MAX_FAMILIES_PER_FILE)
                    .collect()
            })
            .unwrap_or_default();
        let name = entry.get("name").and_then(Value::as_str).map(|f| clip(f, MAX_NAME_CHARS)).unwrap_or_default();
        let member = member(&hash);
        let label = families.first().cloned().unwrap_or_else(|| hash.clone());
        if !z.contains(&member) {
            issues.push(format!("the embedded font {label} is listed but not in the file"));
            continue;
        }
        let bytes = match unpacked.read(z, &member, MAX_EMBEDDED_FONT_BYTES) {
            Ok(b) => b,
            Err(e) => {
                issues.push(format!("the embedded font {label} was left out: {}", why(e)));
                continue;
            }
        };
        if content_hash(&bytes) != hash {
            issues.push(format!("the embedded font {label} was left out: its content is not what the file says"));
            continue;
        }
        let font = EmbeddedFont { hash, families, name, bytes: Arc::new(bytes) };
        if let Err(why) = out.insert(font) {
            issues.push(format!("the embedded font {label} was left out: {why}"));
        }
    }
    out
}
