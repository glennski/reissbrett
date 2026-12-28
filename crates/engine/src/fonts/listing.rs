//! What the font manager lists (RSB-112), on every target: where a family comes from, one installed
//! family, one family of the font store, and what a font's licence flags say about embedding it.
//! The desktop fills them from the font folders ([`super::manager`]), the browser from what it
//! downloaded and what the user uploaded ([`super::web`]); the Fonts window and the `font.*`
//! commands read the same shapes either way.

use std::path::PathBuf;

use reissbrett_text::fontfile::{Embedding, EmbeddingRights};
use serde_json::{Value, json};

/// Where a family's faces come from, in the order a family is described by (a family with an
/// own copy and a system one counts as own).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// Files the user added (`font.add`), where they are.
    Own,
    /// Files the font store downloaded (Google Fonts, Noto): into the font folder on the desktop,
    /// into the browser's storage in the browser.
    Store,
    /// A font file the user uploaded in the browser, kept in the browser's storage.
    Upload,
    /// The operating system's or the user's font folders.
    System,
    /// Embedded in the app.
    BuiltIn,
    /// Loaded for this session only (`text.loadFont`): there is no file to manage.
    Session,
    /// Only a font file an open document embeds provides it (`font.embed`): no other copy here.
    Document,
}

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Store => "store",
            Self::Upload => "upload",
            Self::System => "system",
            Self::BuiltIn => "built-in",
            Self::Session => "session",
            Self::Document => "in document",
        }
    }

    /// `font.remove` deletes the files from here.
    pub fn removable(self) -> bool {
        matches!(self, Self::Store | Self::Upload)
    }

    /// `font.forget` can take the files from here off the list.
    pub fn forgettable(self) -> bool {
        self == Self::Own
    }
}

/// An installed family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub family: String,
    pub origins: Vec<Origin>,
    /// The font store source it was downloaded from (`Google Fonts`, `Noto`), for a store font.
    pub store_source: Option<String>,
    /// `OFL`, `APACHE2` or `UFL`, for a store font.
    pub license: Option<String>,
    /// The files and folders the user added that hold the family's files (`font.forget` takes one
    /// off); none in the browser.
    pub user_paths: Vec<PathBuf>,
}

impl Installed {
    /// Whether `font.remove` deletes the family's downloaded or uploaded files.
    pub fn removable(&self) -> bool {
        self.origins.iter().any(|o| o.removable())
    }

    /// Whether the family has files the user added, which `font.forget` stops using.
    pub fn forgettable(&self) -> bool {
        !self.user_paths.is_empty()
    }
}

/// A family of the font store's index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub family: String,
    /// `Google Fonts`, `Noto`, or a source the user added.
    pub source: String,
    pub categories: Vec<String>,
    pub license: String,
    pub files: usize,
    /// What downloading all its files takes.
    pub bytes: u64,
    /// A family of this name is installed (from anywhere).
    pub installed: bool,
}

/// A font file of an installed family and what its licence allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    pub name: String,
    pub rights: Option<EmbeddingRights>,
}

/// What the font manager knows about one installed family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub family: String,
    pub origins: Vec<Origin>,
    pub styles: Vec<String>,
    /// The first files of the family, with their licence flags.
    pub files: Vec<FileInfo>,
    /// Whether the family has more files than [`Info::files`] lists.
    pub more_files: bool,
    /// The strictest embedding rights of the files and faces read; `None` when none could be read.
    pub rights: Option<EmbeddingRights>,
    /// `OFL`, `APACHE2` or `UFL`, for a store font.
    pub license: Option<String>,
}

/// What embedding says in words, for a person.
pub fn embedding_note(rights: &EmbeddingRights) -> &'static str {
    match rights.embedding {
        Embedding::Restricted => "The font's licence flags forbid embedding it: a PDF or SVG export that carries its glyphs may break the licence.",
        Embedding::PreviewPrint => "The font's licence allows embedding it to view and print only, not to edit with it.",
        _ if rights.bitmap_only => "The font's licence allows embedding only bitmaps of its glyphs.",
        _ if rights.no_subsetting => "The font's licence allows embedding the whole font only, not a subset of its glyphs.",
        Embedding::Allowed => "The font's licence flags allow embedding it.",
        Embedding::Unflagged => "The font has no licence flags: nothing in the file forbids embedding it.",
    }
}

/// A licence's flags as a command result carries them (`null`: they could not be read).
pub fn rights_json(rights: Option<EmbeddingRights>) -> Value {
    match rights {
        Some(r) => {
            json!({"embedding": r.embedding.name(), "fsType": r.fs_type, "noSubsetting": r.no_subsetting, "bitmapOnly": r.bitmap_only, "note": embedding_note(&r)})
        }
        None => Value::Null,
    }
}

fn names(origins: &[Origin]) -> Vec<&'static str> {
    origins.iter().map(|o| o.name()).collect()
}

/// An installed family as `font.installed` lists it.
pub fn installed_json(f: &Installed) -> Value {
    json!({
        "family": f.family, "sources": names(&f.origins), "removable": f.removable(), "forgettable": f.forgettable(),
        "paths": f.user_paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(), "storeSource": f.store_source, "license": f.license,
    })
}

/// A family of the font store as `font.search` lists it.
pub fn found_json(f: &Found) -> Value {
    json!({"family": f.family, "source": f.source, "categories": f.categories, "license": f.license, "files": f.files, "bytes": f.bytes, "installed": f.installed})
}

/// What `font.info` answers.
pub fn info_json(i: &Info) -> Value {
    let files: Vec<Value> = i.files.iter().map(|f| json!({"file": f.name, "licence": rights_json(f.rights)})).collect();
    json!({
        "family": i.family, "sources": names(&i.origins), "styles": i.styles, "files": files, "moreFiles": i.more_files,
        "embedding": rights_json(i.rights), "license": i.license,
    })
}
