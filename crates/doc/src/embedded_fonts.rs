//! Font files embedded in a document (RSB-113): an optional convenience for passing a file on, never
//! the default. The files live beside `document.json` in the native archive (`fonts/index.json` and
//! `fonts/<hash>`, see the format crate), not inside it, so a reader that doesn't know them ignores
//! them and the document structure is untouched. They are the document's own source of a family the
//! machine lacks: they are used from memory, with no download and no consent.

use std::sync::Arc;

use crate::Document;

/// The version of the `fonts/index.json` block. A reader reads the entries it understands of a
/// newer block.
pub const EMBEDDED_FONTS_VERSION: u32 = 1;
/// Most font files one document embeds.
pub const MAX_EMBEDDED_FONTS: usize = 64;
/// Largest font file that is embedded, in bytes.
pub const MAX_EMBEDDED_FONT_BYTES: u64 = 64 * 1024 * 1024;
/// Most bytes of font files one document embeds together.
pub const MAX_EMBEDDED_FONTS_TOTAL: u64 = 128 * 1024 * 1024;

/// One embedded font file: a font file with the families its faces belong to.
#[derive(Clone)]
pub struct EmbeddedFont {
    /// The content hash of `bytes` (what names it in the archive).
    pub hash: String,
    /// The families the file's faces belong to, as the font spells them.
    pub families: Vec<String>,
    /// What to call the file in a list: the face it was embedded for, e.g. "Roboto Bold" (for
    /// display; may be empty).
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
}

impl std::fmt::Debug for EmbeddedFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EmbeddedFont({} {:?}, {} bytes)", self.hash, self.families, self.bytes.len())
    }
}

impl PartialEq for EmbeddedFont {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.families == other.families && self.name == other.name
    }
}

impl EmbeddedFont {
    /// Whether the file has faces of `family` (any case).
    pub fn has_family(&self, family: &str) -> bool {
        let want = family.trim();
        self.families.iter().any(|f| f.trim().eq_ignore_ascii_case(want))
    }
}

/// The font files a document embeds, in the order they were embedded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbeddedFonts {
    fonts: Vec<EmbeddedFont>,
}

impl EmbeddedFonts {
    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, EmbeddedFont> {
        self.fonts.iter()
    }

    /// The bytes of all the files together: what embedding adds to the saved file, before the
    /// archive's own compression.
    pub fn total_bytes(&self) -> u64 {
        self.fonts.iter().map(|f| f.bytes.len() as u64).sum()
    }

    pub fn get(&self, hash: &str) -> Option<&EmbeddedFont> {
        self.fonts.iter().find(|f| f.hash == hash)
    }

    /// The files that have faces of `family` (any case).
    pub fn for_family<'a>(&'a self, family: &'a str) -> impl Iterator<Item = &'a EmbeddedFont> + 'a {
        self.fonts.iter().filter(move |f| f.has_family(family))
    }

    /// Whether some embedded file has faces of `family` (any case).
    pub fn has_family(&self, family: &str) -> bool {
        self.for_family(family).next().is_some()
    }

    /// The embedded families, sorted by name, each once (the first spelling counts).
    pub fn families(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.fonts.iter().flat_map(|f| f.families.iter()) {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
                out.push(name.clone());
            }
        }
        out.sort_by_key(|f| f.to_lowercase());
        out
    }

    /// Embed `font`. `Ok(false)`: a file with this hash is embedded already (nothing changes).
    /// An error says which limit it would pass.
    pub fn insert(&mut self, font: EmbeddedFont) -> Result<bool, String> {
        if self.get(&font.hash).is_some() {
            return Ok(false);
        }
        let size = font.bytes.len() as u64;
        if size > MAX_EMBEDDED_FONT_BYTES {
            return Err(format!("the font file is {} MB, more than the {} MB one embedded file may take", mb(size), mb(MAX_EMBEDDED_FONT_BYTES)));
        }
        if self.fonts.len() >= MAX_EMBEDDED_FONTS {
            return Err(format!("a document embeds at most {MAX_EMBEDDED_FONTS} font files"));
        }
        if self.total_bytes() + size > MAX_EMBEDDED_FONTS_TOTAL {
            return Err(format!("embedded fonts together may take at most {} MB per document", mb(MAX_EMBEDDED_FONTS_TOTAL)));
        }
        self.fonts.push(font);
        Ok(true)
    }

    /// Stop embedding the files that have faces of `family` (any case). A file that also carries
    /// other embedded families stays with them: the family only leaves its list. Returns the bytes
    /// of the files that were dropped.
    pub fn remove_family(&mut self, family: &str) -> u64 {
        let want = family.trim();
        let mut freed = 0u64;
        for f in &mut self.fonts {
            if f.has_family(want) && f.families.iter().any(|x| !x.trim().eq_ignore_ascii_case(want)) {
                f.families.retain(|x| !x.trim().eq_ignore_ascii_case(want));
            }
        }
        self.fonts.retain(|f| {
            let gone = f.has_family(want);
            if gone {
                freed += f.bytes.len() as u64;
            }
            !gone
        });
        freed
    }
}

fn mb(bytes: u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}

impl Document {
    /// What a copy in a format without embedded fonts drops, for the export warnings (`None`: the
    /// document embeds none).
    pub fn embedded_fonts_loss_note(&self) -> Option<String> {
        let n = self.embedded_fonts.len();
        (n > 0).then(|| {
            let bytes = self.embedded_fonts.total_bytes();
            let families = self.embedded_fonts.families().join(", ");
            format!("{n} embedded font file(s) ({families}; {bytes} bytes) were left out: the format cannot carry them, so the family must be installed where the file is opened")
        })
    }
}
