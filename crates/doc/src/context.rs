//! Context entries: Markdown notes that travel with the document (design principles, tone, a hint
//! on one frame). An entry lives only in the rail (document-wide), sits free on a page's canvas, or
//! is bound to a layer and follows it. Entries are stored in the file; the layer tree knows nothing
//! about them, so a bound card is outside any layout flow.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use crate::{Document, NodeId};

/// The version of the `context` block in `document.json`: `{"version": 2, "entries": [...]}`.
/// A reader reads the entries it understands of a newer block (see [`read_entries`]). Version 2
/// added [`ContextEntry::links`]; a version 1 block is the same without it.
pub const CONTEXT_VERSION: u32 = 2;

/// Most layers one entry is linked to (its [`ContextPlacement::Layer`] target and its `links`).
pub const MAX_CONTEXT_LINKS: usize = 32;

/// Most entries one document keeps.
pub const MAX_CONTEXT_ENTRIES: usize = 1000;
/// Longest title, in characters.
pub const MAX_CONTEXT_TITLE: usize = 200;
/// Longest Markdown text, in bytes.
pub const MAX_CONTEXT_MARKDOWN: usize = 64 * 1024;
/// The size of a card that states none, and the smallest and largest it can be given: `[width,
/// height]` in screen points (a card does not scale with the zoom).
pub const CONTEXT_CARD_SIZE: [f64; 2] = [440.0, 198.0];
pub const CONTEXT_CARD_MIN: [f64; 2] = [240.0, 160.0];
pub const CONTEXT_CARD_MAX: [f64; 2] = [1200.0, 1000.0];

/// `size` within [`CONTEXT_CARD_MIN`] and [`CONTEXT_CARD_MAX`].
pub fn clamp_card_size([w, h]: [f64; 2]) -> [f64; 2] {
    [w.clamp(CONTEXT_CARD_MIN[0], CONTEXT_CARD_MAX[0]), h.clamp(CONTEXT_CARD_MIN[1], CONTEXT_CARD_MAX[1])]
}

/// A size that can't be read is no size (the entry is kept and its card has the default one).
fn lenient_size<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f64; 2]>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// Links that can't be read are no links (the entry is kept, with its first one).
fn lenient_links<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<NodeId>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// Where an entry is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ContextPlacement {
    /// Only in the rail: context for the whole document.
    Rail,
    /// A card on a page, at page coordinates.
    Canvas { page: NodeId, x: f64, y: f64 },
    /// A card that follows a layer; `x`/`y` is the offset in the layer's own space.
    Layer { target: NodeId, x: f64, y: f64 },
}

impl ContextPlacement {
    /// `rail`, `canvas` or `layer`.
    pub fn kind(&self) -> &'static str {
        match self {
            ContextPlacement::Rail => "rail",
            ContextPlacement::Canvas { .. } => "canvas",
            ContextPlacement::Layer { .. } => "layer",
        }
    }
}

/// One Markdown note of the document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextEntry {
    /// Stable for the life of the entry: placing, binding, releasing and renaming keep it.
    pub id: u64,
    /// Optional; without one the entry shows as [`Document::context_name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The text, stored as Markdown.
    #[serde(default)]
    pub markdown: String,
    pub placement: ContextPlacement,
    /// Further layers the card is linked to, beside the target of its [`ContextPlacement::Layer`]
    /// (which it follows). Empty for any other placement.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_links")]
    pub links: Vec<NodeId>,
    /// The card's `[width, height]` once it was resized (see [`Self::card_size`]). It belongs to
    /// the entry, so placing, linking and returning to the rail keep it.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_size")]
    pub size: Option<[f64; 2]>,
    /// Set once when the entry is made. Ids are reused after a delete, so a publication knows an
    /// entry again by id and stamp (entries from before 0.22.0 have none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
}

impl ContextEntry {
    /// The card's `[width, height]`: its own, else [`CONTEXT_CARD_SIZE`].
    pub fn card_size(&self) -> [f64; 2] {
        clamp_card_size(self.size.unwrap_or(CONTEXT_CARD_SIZE))
    }

    /// The layers the entry is linked to, the one the card follows first. Some may be deleted.
    pub fn targets(&self) -> impl Iterator<Item = NodeId> + '_ {
        let first = match self.placement {
            ContextPlacement::Layer { target, .. } => Some(target),
            _ => None,
        };
        first.into_iter().chain(self.links.iter().copied().filter(move |_| first.is_some()))
    }
}

/// Where an entry is now, once its page or layer is looked up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextSite {
    /// In the rail only.
    Rail,
    /// A free card on `page` at `(x, y)`.
    Canvas { page: NodeId, x: f64, y: f64 },
    /// A card bound to `target` (on `page`), shown at page coordinates `(x, y)`.
    Layer { target: NodeId, page: NodeId, x: f64, y: f64 },
}

/// How an entry relates to a layer asked about (see [`Document::context_for_node`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextRelation {
    /// Context for the whole document (the entry sits in the rail).
    Document,
    /// Bound to the layer itself.
    Target,
    /// Bound to one of the layer's ancestors.
    Ancestor,
}

impl ContextRelation {
    pub fn id(self) -> &'static str {
        match self {
            ContextRelation::Document => "document",
            ContextRelation::Target => "target",
            ContextRelation::Ancestor => "ancestor",
        }
    }
}

impl Document {
    pub fn context_entry(&self, id: u64) -> Option<&ContextEntry> {
        self.context.iter().find(|e| e.id == id)
    }

    pub fn context_entry_mut(&mut self, id: u64) -> Option<&mut ContextEntry> {
        self.context.iter_mut().find(|e| e.id == id)
    }

    /// The next free entry id outside a live session (one above the highest).
    pub fn next_context_id(&self) -> u64 {
        self.context.iter().map(|e| e.id).max().unwrap_or(0).saturating_add(1)
    }

    /// The number in the name of an entry without a title: the count of entries without one up to
    /// and including it, so untitled entries read "Context 1", "Context 2", ... in list order
    /// whether or not titled entries sit between them. `None` when the entry has a title or does
    /// not exist.
    pub fn context_untitled_number(&self, id: u64) -> Option<usize> {
        let untitled = |e: &ContextEntry| e.title.as_deref().map(str::trim).is_none_or(str::is_empty);
        let i = self.context.iter().position(|e| e.id == id).filter(|i| untitled(&self.context[*i]))?;
        Some(self.context[..=i].iter().filter(|e| untitled(e)).count())
    }

    /// The name an entry shows: its title, else "Context N" with N its running number among the
    /// entries without a title (see [`Self::context_untitled_number`]).
    pub fn context_name(&self, id: u64) -> String {
        let Some(e) = self.context_entry(id) else { return String::new() };
        match (e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()), self.context_untitled_number(id)) {
            (Some(t), _) => t.to_string(),
            (None, n) => format!("Context {}", n.unwrap_or(1)),
        }
    }

    /// The layers of `entry`'s links that exist, each with its page, the one the card follows first.
    pub fn context_links(&self, entry: &ContextEntry) -> Vec<(NodeId, NodeId)> {
        entry.targets().filter_map(|t| self.page_of(t).filter(|page| *page != t).map(|page| (t, page))).collect()
    }

    /// Where `entry` is now. A card on a page that is gone, or bound to layers that are all gone,
    /// falls back to the rail (the entry itself is kept; undoing the delete brings the card back).
    /// With the layer it follows gone, the card keeps its offset to the next linked one.
    pub fn context_site(&self, entry: &ContextEntry) -> ContextSite {
        match &entry.placement {
            ContextPlacement::Rail => ContextSite::Rail,
            ContextPlacement::Canvas { page, x, y } => {
                if self.pages.contains(page) {
                    ContextSite::Canvas { page: *page, x: *x, y: *y }
                } else {
                    ContextSite::Rail
                }
            }
            ContextPlacement::Layer { x, y, .. } => match entry.targets().find_map(|t| Some((t, self.page_of(t).filter(|page| *page != t)?))) {
                Some((target, page)) => {
                    let p = self.world_transform(target) * crate::geom::Point::new(*x, *y);
                    ContextSite::Layer { target, page, x: p.x, y: p.y }
                }
                None => ContextSite::Rail,
            },
        }
    }

    /// Whether the entry is stored as a card but its page or layer no longer exists.
    pub fn context_orphaned(&self, entry: &ContextEntry) -> bool {
        !matches!(entry.placement, ContextPlacement::Rail) && matches!(self.context_site(entry), ContextSite::Rail)
    }

    /// What a copy in a format without context entries drops, for the export warnings (`None`:
    /// the document has none).
    pub fn context_loss_note(&self) -> Option<String> {
        let n = self.context.len();
        (n > 0).then(|| {
            if n == 1 {
                "1 context entry (a Markdown note) was left out".to_string()
            } else {
                format!("{n} context entries (Markdown notes) were left out")
            }
        })
    }

    /// The entries that apply to layer `id`: the document-wide ones (in the rail), then those bound
    /// to the layer, then those bound to its ancestors, nearest first. A card whose page or layer
    /// is gone counts as document-wide.
    pub fn context_for_node(&self, id: NodeId) -> Vec<(&ContextEntry, ContextRelation)> {
        let chain = self.ancestors(id);
        let mut out: Vec<(&ContextEntry, ContextRelation)> = Vec::new();
        for e in &self.context {
            if matches!(self.context_site(e), ContextSite::Rail) {
                out.push((e, ContextRelation::Document));
            }
        }
        // An entry linked to several of these layers is listed once, with its nearest relation.
        let mut listed = std::collections::BTreeSet::new();
        for (t, relation) in std::iter::once((id, ContextRelation::Target)).chain(chain.into_iter().map(|a| (a, ContextRelation::Ancestor))) {
            for e in &self.context {
                if e.targets().any(|x| x == t) && matches!(self.context_site(e), ContextSite::Layer { .. }) && listed.insert(e.id) {
                    out.push((e, relation));
                }
            }
        }
        out
    }
}

/// Write the entries as the versioned block (`document.json`, key `context`).
pub(crate) fn write_entries<S: Serializer>(entries: &[ContextEntry], s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Block<'a> {
        version: u32,
        entries: &'a [ContextEntry],
    }
    Block { version: CONTEXT_VERSION, entries }.serialize(s)
}

/// Read the `context` key of a `document.json`, leniently: a bare list (no version) or a block, and
/// of each entry what is understood. An entry that can't be read at all is dropped, one with a
/// placement this build doesn't know (a newer kind) is kept in the rail with its id, title and
/// text, so opening and saving a newer file never loses what can still be shown.
pub(crate) fn read_entries<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<ContextEntry>, D::Error> {
    let v = Value::deserialize(d)?;
    let list = match v {
        Value::Array(a) => a,
        Value::Object(mut o) => match o.remove("entries") {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    Ok(list.into_iter().filter_map(entry_of).take(MAX_CONTEXT_ENTRIES).collect())
}

/// One entry from its JSON, `None` when it has no usable id.
fn entry_of(mut v: Value) -> Option<ContextEntry> {
    if let Ok(e) = serde_json::from_value::<ContextEntry>(v.clone()) {
        return Some(e);
    }
    let o = v.as_object_mut()?;
    o.insert("placement".into(), json!({"kind": "rail"}));
    serde_json::from_value(v).ok()
}

impl Document {
    /// A copy of the document without its context entries (for a file or export that has none).
    pub fn without_context(&self) -> Document {
        let mut d = self.clone();
        d.context.clear();
        d
    }

    /// Structural problems of the context entries, for [`Document::validate`].
    pub(crate) fn context_issues(&self) -> Vec<String> {
        let mut issues = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for e in &self.context {
            if !seen.insert(e.id) {
                issues.push(format!("context entry {} is listed twice", e.id));
            }
            if e.markdown.len() > MAX_CONTEXT_MARKDOWN {
                issues.push(format!("context entry {} is longer than {MAX_CONTEXT_MARKDOWN} bytes", e.id));
            }
            let linked: std::collections::BTreeSet<NodeId> = e.targets().collect();
            if linked.len() != e.targets().count() || linked.len() > MAX_CONTEXT_LINKS || (linked.is_empty() && !e.links.is_empty()) {
                issues.push(format!("context entry {} has repeated, stray or more than {MAX_CONTEXT_LINKS} links", e.id));
            }
            if e.title.as_ref().is_some_and(|t| t.chars().count() > MAX_CONTEXT_TITLE) {
                issues.push(format!("context entry {} has a title longer than {MAX_CONTEXT_TITLE} characters", e.id));
            }
        }
        if self.context.len() > MAX_CONTEXT_ENTRIES {
            issues.push(format!("more than {MAX_CONTEXT_ENTRIES} context entries"));
        }
        issues
    }

    /// Repair what [`context_issues`](Self::context_issues) reports: repeats of an id are dropped
    /// (the first stays), too long texts and titles are cut, entries beyond the limit are dropped.
    pub(crate) fn repair_context(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        self.context.retain(|e| seen.insert(e.id));
        self.context.truncate(MAX_CONTEXT_ENTRIES);
        for e in &mut self.context {
            let mut linked: std::collections::BTreeSet<NodeId> = e.targets().take(1).collect();
            let keep = !linked.is_empty();
            e.links.retain(|l| keep && linked.len() < MAX_CONTEXT_LINKS && linked.insert(*l));
            if e.markdown.len() > MAX_CONTEXT_MARKDOWN {
                let mut cut = MAX_CONTEXT_MARKDOWN;
                while !e.markdown.is_char_boundary(cut) {
                    cut -= 1;
                }
                e.markdown.truncate(cut);
            }
            if let Some(t) = &mut e.title
                && t.chars().count() > MAX_CONTEXT_TITLE
            {
                *t = t.chars().take(MAX_CONTEXT_TITLE).collect();
            }
        }
    }
}
