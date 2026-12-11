//! The agent build-up: when an AI agent adds layers to a file, the canvas can show them being drawn
//! one after the other, from the outside in, as if the agent drew them, although the layers are in
//! the document already. This module is the choreography as plain data and a clock, like
//! [`crate::swarm`]: it draws nothing and knows no UI types.
//!
//! It is a purely visual, local layer. The change is in the document when it is recorded: the
//! command's result, the undo history, saving, exports and live sessions never wait for it. What
//! the preview owns is "the document the canvas shows": the current document with the layers that
//! are not drawn yet made invisible (opacity 0, so the layout around them stays as it is). Nothing
//! in here can change the document, so the worst a bug does is show some layers a little late.
//!
//! Rules:
//! - One *build* for each top-level layer (a child of the page: mostly a screen) that got new
//!   layers. Its elements are the new layers inside it, the top-level layer first, then its
//!   children, then theirs: by depth, and within a depth in the order of the layer tree. Builds go
//!   one after the other in the order they came; a later change to the same top-level layer joins
//!   its build. A change to layers that were there before is no element: it flashes its place.
//! - An element's area is drawn in over [`DRAW`] seconds, then the layer shows, and the area fades
//!   over [`FADE`] seconds. Elements start [`BASE_PER`] seconds apart, so a few areas are drawing at
//!   once; a build of many elements is faster, so that none takes longer than [`SCREEN_CAP`].
//! - A new text shows with its first token and then types on, token by token (a token is about a
//!   syllable), over at most [`TYPE_MAX`] seconds; in a build that is sped up it types faster.
//! - Elements outside the visible part of the page build up as well: the preview does not know
//!   who is looking.
//! - Anything the preview did not make (the user's own edit, an undo, another file or page in front,
//!   the setting turned off) ends it: the canvas shows the current document from the next frame on.
//!   An edit of the user therefore always wins, and the preview never shows a version that is not
//!   on the way to the current one.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use reissbrett_doc::{Document, NodeId};
use reissbrett_geom::Rect;

use crate::activity::ActorKey;

/// An element's area is drawn in over this long (seconds), and then fades over [`FADE`].
pub const DRAW: f64 = 0.30;
pub const FADE: f64 = 0.35;
/// The time between the starts of two elements of a build, at its slowest (seconds). Gentle for a
/// screen of some dozens of elements, which then builds in a few seconds.
pub const BASE_PER: f64 = 0.14;
/// The shortest time between two starts: a build of thousands of layers is not faster than this.
pub const MIN_PER: f64 = 0.01;
/// How long one token of a text takes to type, and the most a whole text takes (seconds), at the
/// slowest pace ([`BASE_PER`]); faster builds type in proportion.
pub const TOKEN: f64 = 0.07;
pub const TYPE_MAX: f64 = 1.5;
/// The longest a build is meant to take (seconds), unless the setting says otherwise
/// (`pref.agentPreviewSeconds`, see [`Preview::set_cap`]). A build with more elements than this
/// allows at [`BASE_PER`] runs faster, down to [`MIN_PER`].
pub const SCREEN_CAP: f64 = 90.0;
/// Most elements one build keeps: a change that made more layers shows at once.
pub const MAX_ELEMENTS: usize = 4000;
/// Most layers one command may have changed for it to be cut into elements.
const MAX_CHANGED: usize = 20_000;
/// Most fading areas kept.
const MAX_FADING: usize = 64;
/// Most areas one change flashes; more are merged into one area per page.
pub const MAX_MARKS: usize = 24;
/// Changes this close (page units) to an area join it.
const GAP: f64 = 8.0;

/// What an attached agent's command did, besides the two versions: when (seconds on the activity
/// clock), to which file and page in front, who, and the cursor regions its places went into
/// (see [`crate::activity::Activity::note`]).
#[derive(Clone, Debug)]
pub struct Change {
    pub now: f64,
    pub uid: u64,
    pub page: NodeId,
    pub actor: ActorKey,
    pub regions: Vec<u64>,
}

/// What the canvas knows at a frame.
pub struct Frame<'a> {
    /// The file and page in front, and the document of that file now.
    pub uid: u64,
    pub page: NodeId,
    pub current: &'a Arc<Document>,
}

/// One area to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkView {
    pub actor: ActorKey,
    /// Page coordinates.
    pub rect: Rect,
    /// How much of it is drawn in, 0 to 1 (drawn from its top left corner to the opposite one).
    pub grow: f32,
    /// Opacity, 0 to 1.
    pub alpha: f32,
}

/// Where an agent's cursor is drawing right now: one element being drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawing {
    pub actor: ActorKey,
    pub layer: NodeId,
    pub rect: Rect,
    /// When it started (seconds on the activity clock).
    pub since: f64,
}

/// One new layer of a build.
#[derive(Clone, Copy, Debug)]
struct Element {
    id: NodeId,
    /// Its area on the page (`None`: nothing to draw).
    rect: Option<Rect>,
    /// When it starts, in seconds after its build began.
    offset: f64,
    /// The seconds between two starts in its build: how fast its text types.
    per: f64,
}

/// The new layers inside one top-level layer.
#[derive(Clone, Debug)]
struct Build {
    actor: ActorKey,
    root: NodeId,
    elements: Vec<Element>,
    /// The first element that is not shown yet.
    next: usize,
    /// When it began (it is the first of the builds), seconds on the activity clock.
    began: Option<f64>,
}

impl Build {
    /// The seconds between two starts for a build of `n` elements.
    fn per(n: usize, cap: f64) -> f64 {
        (cap / n.max(1) as f64).clamp(MIN_PER, BASE_PER)
    }

    /// Add `fresh` (new layers, in build order) to the build at `now`.
    fn add(&mut self, fresh: Vec<(NodeId, Option<Rect>)>, now: f64, cap: f64) {
        let per = Self::per(self.elements.len() + fresh.len(), cap);
        // A build that ran dry starts the new ones now, not in the past.
        let mut offset = self.elements.last().map_or(0.0, |e| e.offset + per);
        if let Some(began) = self.began {
            offset = offset.max(now - began);
        }
        for (id, rect) in fresh {
            self.elements.push(Element { id, rect, offset, per });
            offset += per;
        }
    }

    fn done(&self) -> bool {
        self.next >= self.elements.len()
    }
}

/// An area that fades after its element was shown (or after a change to a layer that was there).
#[derive(Clone, Debug)]
struct Fade {
    actor: ActorKey,
    page: NodeId,
    rects: Vec<Rect>,
    revealed: f64,
}

/// A text being typed: it shows its first `k` tokens.
#[derive(Clone, Debug)]
struct Typing {
    id: NodeId,
    /// When the first token showed, and the seconds between two tokens.
    start: f64,
    step: f64,
    /// Where each token ends, in characters.
    ends: Vec<usize>,
    k: usize,
}

/// Where each token of `text` ends, in characters (cumulative): about a syllable, a word's end
/// carrying the space after it. A vowel group ends a token, with a consonant after it when that
/// ends the word or when two consonants follow (`Bei-spiel`, `Ti-tel`, `Kar-te`).
pub fn tokens(text: &str) -> Vec<usize> {
    let c: Vec<char> = text.chars().collect();
    let vowel = |ch: char| "aeiouyäöüAEIOUYÄÖÜ".contains(ch);
    let letter = |i: usize| c.get(i).is_some_and(|ch| ch.is_alphabetic());
    let mut ends = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if letter(i) {
            while letter(i) && !vowel(c[i]) {
                i += 1;
            }
            while letter(i) && vowel(c[i]) {
                i += 1;
            }
            let mut j = i;
            while letter(j) && !vowel(c[j]) {
                j += 1;
            }
            // Consonants up to the next vowel (`j`), or up to the end of the word.
            if !letter(j) {
                i = j;
            } else if j - i >= 2 {
                i += 1;
            }
        } else {
            while i < c.len() && !letter(i) && !c[i].is_whitespace() {
                i += 1;
            }
        }
        // Spaces belong to the token before them.
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        // A token always moves on.
        if ends.last().is_none_or(|e| *e < i) {
            ends.push(i);
        } else {
            i += 1;
        }
    }
    ends
}

/// Text layer `id` of `doc` with the first `keep` characters of its text in `full`.
fn cut(doc: &mut Document, full: &Document, id: NodeId, keep: usize) {
    let (Some(n), Some(f)) = (doc.node_mut(id), full.node(id)) else { return };
    n.kind = f.kind.clone();
    if let Some(t) = n.kind.text_mut() {
        let len = t.characters.chars().count();
        t.replace_range(keep, len, "");
    }
}

/// The preview of one session.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// Whether a canvas wants it (the UI says so every frame; a headless session never does, so
    /// nothing is kept there).
    on: bool,
    uid: u64,
    page: Option<NodeId>,
    /// The newest document the preview was told of (what the canvas is to end up showing).
    latest: Option<Arc<Document>>,
    /// `latest` without the layers that are not drawn yet, while some are not.
    shown: Option<Arc<Document>>,
    builds: VecDeque<Build>,
    fading: Vec<Fade>,
    typing: Vec<Typing>,
    /// The seconds one build may take (0: [`SCREEN_CAP`]).
    cap: f64,
}

/// Whether `a` and `b` hold the same layers (the same version, or one rebuilt without change).
fn same(a: &Arc<Document>, b: &Arc<Document>) -> bool {
    Arc::ptr_eq(a, b) || a.changed_ids(b, 0).is_some_and(|d| d.is_empty())
}

/// A rectangle with finite corners, `x0 <= x1` and `y0 <= y1`.
fn tidy(r: Rect) -> Option<Rect> {
    let r = r.abs();
    [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()).then_some(r)
}

/// Whether `a` and `b` overlap or touch.
fn touches(a: Rect, b: Rect) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}

/// The layer `id` in `a`, else in `b`.
fn find<'a>(a: &'a Document, b: &'a Document, id: NodeId) -> Option<&'a reissbrett_doc::Node> {
    a.node(id).or_else(|| b.node(id))
}

/// Where going from `before` to `after` changed the page: for each innermost layer that was added,
/// removed or changed, its bounds now and, if it was there, before (a deleted layer's old place, a
/// moved one's old and new place). Neighbouring areas are merged, and at most [`MAX_MARKS`] stay
/// per page. Empty when too much changed to measure.
pub fn places(before: &Document, after: &Document) -> Vec<(NodeId, Rect)> {
    let Some(ids) = after.changed_ids(before, MAX_CHANGED) else { return Vec::new() };
    places_without(before, after, &ids, &BTreeSet::new())
}

/// [`places`] of the changed layers `ids`, leaving out those in `skip` (they are elements).
fn places_without(before: &Document, after: &Document, ids: &[NodeId], skip: &BTreeSet<NodeId>) -> Vec<(NodeId, Rect)> {
    // A parent whose child list changed is no place of its own.
    let parents: BTreeSet<NodeId> = ids.iter().filter_map(|i| find(after, before, *i)).filter_map(|n| n.parent).collect();
    let mut found: Vec<(NodeId, Rect)> = Vec::new();
    for id in ids.iter().filter(|i| !parents.contains(*i) && !skip.contains(*i)) {
        let Some(n) = find(after, before, *id).filter(|n| !n.is_page()) else { continue };
        for doc in [after, before] {
            let (Some(page), Some(r)) = (doc.page_of(n.id), doc.world_bounds(n.id).and_then(tidy)) else { continue };
            if !found.iter().any(|(p, f)| *p == page && *f == r) {
                found.push((page, r));
            }
        }
    }
    join(found)
}

/// `places` with neighbouring areas of a page merged (unless that makes one much larger than the
/// two together), and at most [`MAX_MARKS`] left: more are merged into one area per page.
fn join(places: Vec<(NodeId, Rect)>) -> Vec<(NodeId, Rect)> {
    let mut out: Vec<(NodeId, Rect)> = Vec::new();
    for (page, rect) in places {
        let near = rect.inflate(GAP, GAP);
        let host = out.iter_mut().find(|(p, r)| *p == page && touches(near, *r) && r.union(rect).area() <= 4.0 * (r.area() + rect.area()) + 400.0);
        match host {
            Some((_, r)) => *r = r.union(rect),
            None => out.push((page, rect)),
        }
    }
    if out.len() > MAX_MARKS {
        let mut pages: Vec<(NodeId, Rect)> = Vec::new();
        for (page, rect) in out {
            match pages.iter_mut().find(|(p, _)| *p == page) {
                Some((_, r)) => *r = r.union(rect),
                None => pages.push((page, rect)),
            }
        }
        return pages;
    }
    out
}

/// The top-level layer (a child of its page) that `id` is in, or `id` itself.
fn top_of(doc: &Document, id: NodeId) -> Option<NodeId> {
    let mut cur = id;
    for _ in 0..10_000 {
        let parent = doc.node(cur)?.parent?;
        if doc.node(parent)?.is_page() {
            return Some(cur);
        }
        cur = parent;
    }
    None
}

/// The new layers of `fresh` inside `root` in build order: by depth, and within a depth in the
/// order of the layer tree.
fn in_build_order(doc: &Document, root: NodeId, fresh: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let mut out: Vec<(usize, NodeId)> = Vec::new();
    let mut stack: Vec<(usize, NodeId)> = vec![(0, root)];
    while let Some((depth, id)) = stack.pop() {
        if fresh.contains(&id) {
            out.push((depth, id));
        }
        if let Some(n) = doc.node(id) {
            stack.extend(n.children.iter().rev().map(|c| (depth + 1, *c)));
        }
    }
    // Stable: layers of one depth stay in tree order.
    out.sort_by_key(|(d, _)| *d);
    out.into_iter().map(|(_, id)| id).collect()
}

impl Preview {
    /// Say whether a canvas wants the preview (the setting is on, agent cursors are shown, motion
    /// is not reduced). Off ends everything: the canvas shows the current document at once.
    pub fn set_enabled(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.clear();
        }
    }

    /// Set the seconds one screen of a build may take (the setting; later builds use it).
    pub fn set_cap(&mut self, seconds: f64) {
        self.cap = if seconds.is_finite() && seconds > 0.0 { seconds } else { SCREEN_CAP };
    }

    fn cap(&self) -> f64 {
        if self.cap > 0.0 { self.cap } else { SCREEN_CAP }
    }

    /// End the build-up and drop every area: the canvas shows the current document.
    pub fn clear(&mut self) {
        self.latest = None;
        self.shown = None;
        self.builds.clear();
        self.fading.clear();
        self.typing.clear();
    }

    /// The document the canvas shows for file `uid`, while layers are not drawn yet; `None`: the
    /// current document.
    pub fn shown(&self, uid: u64) -> Option<&Arc<Document>> {
        self.shown.as_ref().filter(|_| self.uid == uid)
    }

    /// How many layers are not shown yet.
    pub fn pending(&self) -> usize {
        self.builds.iter().map(|b| b.elements.len() - b.next).sum()
    }

    /// Whether anything is held back or fading (the canvas keeps asking for frames then).
    pub fn animating(&self) -> bool {
        !self.builds.is_empty() || !self.fading.is_empty() || !self.typing.is_empty()
    }

    /// Whether `actor` has a build under way.
    pub fn building(&self, actor: ActorKey) -> bool {
        self.builds.iter().any(|b| b.actor == actor)
    }

    /// An attached agent's command took a file from `before` to `after` (see [`Change`]). Nothing
    /// happens when no canvas wants the preview, when the command changed nothing or made no
    /// layers, or when it changed too much to cut up.
    pub fn push(&mut self, change: Change, before: &Arc<Document>, after: &Arc<Document>) {
        let Change { now, uid, page, actor, .. } = change;
        if !self.on || same(before, after) {
            return;
        }
        // Not the version the preview was on its way to (the user edited in between), or another
        // file or page: start over from this command's own start.
        if self.uid != uid || self.page != Some(page) || self.latest.as_ref().is_some_and(|l| !same(l, before)) {
            self.clear();
        }
        if !before.contains(page) || !after.contains(page) {
            self.clear();
            return;
        }
        let Some(ids) = after.changed_ids(before, MAX_CHANGED) else { return };
        let fresh: BTreeSet<NodeId> = ids
            .iter()
            .copied()
            .filter(|i| !before.contains(*i) && after.node(*i).is_some_and(|n| !n.is_page()) && after.page_of(*i) == Some(page))
            .collect();
        // What was there before only flashes where it changed.
        let flashed = join(places_without(before, after, &ids, &fresh).into_iter().filter(|(p, _)| *p == page).collect());
        if !flashed.is_empty() {
            self.fading.push(Fade { actor, page, rects: flashed.into_iter().map(|(_, r)| r).collect(), revealed: now });
            let over = self.fading.len().saturating_sub(MAX_FADING);
            self.fading.drain(..over);
        }
        // The new layers, by the top-level layer they are in, in the page's order.
        let mut by_root: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for id in &fresh {
            if let Some(root) = top_of(after, *id) {
                by_root.entry(root).or_default().insert(*id);
            }
        }
        let order: Vec<NodeId> = after.node(page).map(|p| p.children.clone()).unwrap_or_default();
        let mut roots: Vec<NodeId> = by_root.keys().copied().collect();
        roots.sort_by_key(|r| order.iter().position(|c| c == r).unwrap_or(usize::MAX));
        let held = self.latest.is_some();
        let cap = self.cap();
        self.uid = uid;
        self.page = Some(page);
        for root in roots {
            let ids = in_build_order(after, root, &by_root[&root]);
            if ids.is_empty() || ids.len() > MAX_ELEMENTS {
                continue;
            }
            let fresh: Vec<(NodeId, Option<Rect>)> = ids.into_iter().map(|id| (id, after.world_bounds(id).and_then(tidy))).collect();
            match self.builds.iter_mut().find(|b| b.root == root && b.actor == actor) {
                Some(b) => b.add(fresh, now, cap),
                None => {
                    let mut b = Build { actor, root, elements: Vec::new(), next: 0, began: None };
                    b.add(fresh, now, cap);
                    self.builds.push_back(b);
                }
            }
        }
        if self.builds.is_empty() && self.typing.is_empty() && !held {
            return;
        }
        self.latest = Some(after.clone());
        self.rebuild();
    }

    /// `latest` with every layer that is not shown yet made invisible.
    fn rebuild(&mut self) {
        let Some(latest) = self.latest.clone() else { return };
        let hidden: Vec<NodeId> = self.builds.iter().flat_map(|b| b.elements[b.next..].iter().map(|e| e.id)).collect();
        if hidden.is_empty() && self.typing.is_empty() {
            self.shown = None;
            return;
        }
        let mut doc = (*latest).clone();
        for id in hidden {
            if let Some(n) = doc.node_mut(id) {
                n.opacity = 0.0;
            }
        }
        for t in &self.typing {
            cut(&mut doc, &latest, t.id, t.ends[t.k - 1]);
        }
        self.shown = Some(Arc::new(doc));
    }

    /// Move on to `now`: end the build-up when the canvas is not on the way to the current
    /// document, else show each element whose area has been drawn.
    pub fn tick(&mut self, now: f64, f: &Frame<'_>) {
        if !self.on || self.uid != f.uid || self.page != Some(f.page) {
            self.clear();
            return;
        }
        if self.latest.as_ref().is_some_and(|l| !same(l, f.current)) || self.shown.as_ref().is_some_and(|d| !d.contains(f.page)) {
            self.clear();
            return;
        }
        self.fading.retain(|x| now - x.revealed < FADE);
        let mut shown_now: Vec<(NodeId, f64, f64)> = Vec::new();
        while let Some(build) = self.builds.front_mut() {
            let began = *build.began.get_or_insert(now);
            while let Some(e) = build.elements.get(build.next) {
                let at = began + e.offset + DRAW;
                if at > now {
                    break;
                }
                shown_now.push((e.id, at, e.per));
                if let Some(rect) = e.rect {
                    self.fading.push(Fade { actor: build.actor, page: f.page, rects: vec![rect], revealed: at });
                }
                build.next += 1;
            }
            if !build.done() {
                break;
            }
            self.builds.pop_front();
        }
        let over = self.fading.len().saturating_sub(MAX_FADING);
        self.fading.drain(..over);
        // A text that showed starts typing; the typing ones go on.
        let Some(latest) = self.latest.clone() else { return };
        let mut cuts: Vec<(NodeId, usize)> = Vec::new();
        for (id, at, per) in &shown_now {
            let ends = latest.node(*id).and_then(|n| n.kind.text()).map(|t| tokens(&t.characters)).unwrap_or_default();
            if ends.len() > 1 {
                let total = (TYPE_MAX * per / BASE_PER).min(TOKEN * ends.len() as f64 * per / BASE_PER);
                let step = total / ends.len() as f64;
                cuts.push((*id, ends[0]));
                self.typing.push(Typing { id: *id, start: *at, step, ends, k: 1 });
            }
        }
        for t in &mut self.typing {
            let k = if t.step > 0.0 { (((now - t.start) / t.step).floor() as usize + 1).min(t.ends.len()) } else { t.ends.len() };
            if k > t.k {
                t.k = k;
                cuts.push((t.id, t.ends[k - 1]));
            }
        }
        // The full text shows again at the last token (the layer is as in `latest`).
        let finished: Vec<NodeId> = self.typing.iter().filter(|t| t.k >= t.ends.len()).map(|t| t.id).collect();
        self.typing.retain(|t| t.k < t.ends.len());
        if self.builds.is_empty() && self.typing.is_empty() {
            self.shown = None;
            self.latest = None;
        } else if !shown_now.is_empty() || !cuts.is_empty() {
            self.restore(&shown_now.iter().map(|(id, ..)| *id).collect::<Vec<_>>(), &cuts, &finished);
        }
    }

    /// Show the layers `ids` in the document the canvas shows (their opacity as in `latest`), cut
    /// the texts in `cuts` to the characters given and give the `finished` their full text.
    fn restore(&mut self, ids: &[NodeId], cuts: &[(NodeId, usize)], finished: &[NodeId]) {
        let (Some(latest), Some(shown)) = (self.latest.as_ref(), self.shown.as_ref()) else { return };
        let mut doc = (**shown).clone();
        for id in ids {
            if let (Some(n), Some(o)) = (doc.node_mut(*id), latest.node(*id).map(|o| o.opacity)) {
                n.opacity = o;
            }
        }
        for id in finished {
            if let (Some(n), Some(full)) = (doc.node_mut(*id), latest.node(*id).map(|o| o.kind.clone())) {
                n.kind = full;
            }
        }
        for (id, keep) in cuts.iter().filter(|(id, _)| !finished.contains(id)) {
            cut(&mut doc, latest, *id, *keep);
        }
        self.shown = Some(Arc::new(doc));
    }

    /// The elements being drawn in at `now`, for the cursors to go to.
    pub fn drawing(&self, now: f64) -> Vec<Drawing> {
        let Some(build) = self.builds.front() else { return Vec::new() };
        let Some(began) = build.began else { return Vec::new() };
        build
            .elements
            .iter()
            .skip(build.next)
            .take_while(|e| began + e.offset <= now)
            .filter_map(|e| Some(Drawing { actor: build.actor, layer: e.id, rect: e.rect?, since: began + e.offset }))
            .collect()
    }

    /// The areas to draw on `page` at `now`: the ones being drawn in and the fading ones of the
    /// elements just shown.
    pub fn marks(&self, now: f64, page: NodeId) -> Vec<MarkView> {
        let mut out = Vec::new();
        if self.page == Some(page) {
            for d in self.drawing(now) {
                let grow = ((now - d.since) / DRAW).clamp(0.0, 1.0) as f32;
                out.push(MarkView { actor: d.actor, rect: d.rect, grow, alpha: 1.0 });
            }
        }
        for f in self.fading.iter().filter(|f| f.page == page && now - f.revealed < FADE) {
            let alpha = (1.0 - (now - f.revealed) / FADE).clamp(0.0, 1.0) as f32;
            out.extend(f.rects.iter().map(|rect| MarkView { actor: f.actor, rect: *rect, grow: 1.0, alpha }));
        }
        out
    }
}
