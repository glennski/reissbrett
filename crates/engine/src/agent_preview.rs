//! The agent change preview: while an attached AI agent changes the file, the canvas can first keep
//! showing the earlier state, let the agent's cursor arrive, draw the changed area in the agent's
//! colour, and only then show the change. This module is the choreography as plain data and a
//! clock, like [`crate::swarm`]: it draws nothing and knows no UI types.
//!
//! It is a purely visual, local layer. The change itself is already in the document when a step is
//! recorded: the command's result, the undo history, saving, exports and live sessions never wait
//! for it. What it owns is "the document the canvas shows": the version before the agent's first
//! pending change, then, one step at a time, the version after each. Nothing in here can change the
//! document, so the worst a bug does is show an earlier state for a few seconds.
//!
//! Rules:
//! - One step per agent command (a `batch` is one command, so a batch is one step). A step names
//!   the places it changed (page coordinates; for a delete or a move also the place it left) and
//!   the cursor regions ([`crate::activity::Region::seq`]) they went into.
//! - The first step waits for a cursor of its actor to work on one of its regions
//!   ([`CursorAt`]), but at most [`WAIT_MAX`] seconds. Then the area is drawn in over [`MARK_IN`]
//!   seconds and held for [`MARK_HOLD`], and the step's version becomes the one shown. The area
//!   fades for [`MARK_OUT`] seconds after that (it is no document element). The next step starts
//!   at once.
//! - A step with nothing to draw on the page in front, or only outside the visible part of it, is
//!   shown at once: the view never jumps to it and nothing waits for what nobody sees.
//! - More than [`MAX_STEPS`] steps waiting: all but the first are merged into one (the final
//!   version, the places together). A hold older than [`MAX_LAG`] seconds, or anything the preview
//!   did not make (the user's own edit, an undo, another file or page in front, the setting turned
//!   off), ends it: the canvas shows the current document from the next frame on. An edit of the
//!   user therefore always wins, and the preview never shows a version that is not on the way to
//!   the current one.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use reissbrett_doc::{Document, NodeId};
use reissbrett_geom::Rect;

use crate::activity::ActorKey;

/// Longest a step waits for its cursor to arrive (seconds).
pub const WAIT_MAX: f64 = 2.0;
/// The area draws in over this long, is held this long, and fades this long after the change shows.
pub const MARK_IN: f64 = 0.3;
pub const MARK_HOLD: f64 = 0.25;
pub const MARK_OUT: f64 = 0.45;
/// Most steps waiting before the later ones are merged into one.
pub const MAX_STEPS: usize = 12;
/// Most stages one change that made nested layers is cut into (see `stages`).
pub const MAX_STAGES: usize = 5;
/// A hold this old (seconds since its first waiting step was recorded) is ended: the canvas catches
/// up to the current document.
pub const MAX_LAG: f64 = 6.0;
/// Most areas one step draws; more are merged into one area per page.
pub const MAX_MARKS: usize = 24;
/// Most fading areas kept.
const MAX_FADING: usize = 12;
/// Most layers one command may have changed for its places to be measured: beyond it the step has
/// no place and shows at once.
const MAX_CHANGED: usize = 2048;
/// Changes this close (page units) to an area join it.
const GAP: f64 = 8.0;

/// One agent command's change.
#[derive(Clone, Debug)]
pub struct Step {
    pub actor: ActorKey,
    /// The cursor regions the change went into (see [`crate::activity::Activity::note`]).
    pub regions: Vec<u64>,
    /// Where it changed, each area with the page it is on.
    pub places: Vec<(NodeId, Rect)>,
    /// The document after it.
    pub doc: Arc<Document>,
    /// When it was recorded (seconds on the activity clock).
    pub at: f64,
}

/// A cursor at work on a region, as the canvas has it right now: only cursors that have arrived
/// (the swarm's `Working` ones) are handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorAt {
    pub actor: ActorKey,
    pub region: Option<u64>,
}

/// What an agent command did, besides the two versions: when (seconds on the activity clock), to
/// which file and page in front, who, and the cursor regions its places went into (see
/// [`crate::activity::Activity::note`]).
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
    /// The part of the page in front that is on screen (page coordinates); `None`: all of it.
    pub visible: Option<Rect>,
    /// The cursors that have arrived at a region.
    pub working: &'a [CursorAt],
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

/// The first waiting step's clock.
#[derive(Clone, Copy, Debug)]
struct Head {
    since: f64,
    arrived: Option<f64>,
}

/// An area that fades after its change was shown.
#[derive(Clone, Debug)]
struct Fade {
    actor: ActorKey,
    page: NodeId,
    rects: Vec<Rect>,
    revealed: f64,
}

/// The preview of one session.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// Whether a canvas wants it (the UI says so every frame; a headless session never does, so
    /// nothing is kept there).
    on: bool,
    uid: u64,
    page: Option<NodeId>,
    /// The version the canvas shows while steps wait; `None` when none do.
    shown: Option<Arc<Document>>,
    steps: VecDeque<Step>,
    head: Option<Head>,
    fading: Vec<Fade>,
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

/// [`places`] of the changed layers `ids`, leaving out those in `skip` (they are measured on their own).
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

/// One stage of a change that made new layers: the version to show and the areas drawn before it.
type Stage = (Arc<Document>, Vec<(NodeId, Rect)>);

/// A change that made new layers one inside the other, cut into stages by depth: first the
/// outermost new layers (their whole area drawn, then shown without what is in them), then the
/// ones inside them, and so on until the version after the change, which the last stage is.
/// Changes to layers that were there before come with the first stage. `None` when nothing new
/// holds anything new (one stage, as for any other change), or the change is too big to cut up.
/// Deeper than [`MAX_STAGES`] levels share the last stage.
fn stages(before: &Document, after: &Arc<Document>) -> Option<Vec<Stage>> {
    let ids = after.changed_ids(before, MAX_CHANGED)?;
    let fresh: BTreeSet<NodeId> = ids.iter().copied().filter(|i| !before.contains(*i) && after.node(*i).is_some_and(|n| !n.is_page())).collect();
    // How many new layers a new layer is inside.
    let depth = |id: NodeId| {
        let mut d = 0;
        let mut up = after.node(id).and_then(|n| n.parent);
        while let Some(p) = up.filter(|p| fresh.contains(p)) {
            d += 1;
            up = after.node(p).and_then(|n| n.parent);
        }
        d
    };
    let levels: Vec<(NodeId, usize)> = fresh.iter().map(|i| (*i, depth(*i))).collect();
    let last = levels.iter().map(|(_, d)| *d).max().filter(|d| *d > 0)?.min(MAX_STAGES - 1);
    let mut out = Vec::new();
    for k in 0..=last {
        let doc = if k == last {
            after.clone()
        } else {
            // The version without what is more than `k` levels deep: those layers go with what is in them.
            let mut cut = (**after).clone();
            for (id, _) in levels.iter().filter(|(_, d)| *d == k + 1) {
                cut.remove(*id).ok()?;
            }
            Arc::new(cut)
        };
        let mut found: Vec<(NodeId, Rect)> = levels
            .iter()
            .filter(|(_, d)| (*d).min(last) == k)
            .filter_map(|(id, _)| Some((after.page_of(*id)?, after.world_bounds(*id).and_then(tidy)?)))
            .collect();
        if k == 0 {
            found.extend(places_without(before, after, &ids, &fresh));
        }
        out.push((doc, join(found)));
    }
    Some(out)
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

/// The areas of `step` on `page` that are on screen.
fn rects_in(step: &Step, page: NodeId, visible: Option<Rect>) -> Vec<Rect> {
    step.places.iter().filter(|(p, _)| *p == page).map(|(_, r)| *r).filter(|r| visible.is_none_or(|v| touches(v, *r))).collect()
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

    /// End the hold and drop every area: the canvas shows the current document.
    pub fn clear(&mut self) {
        self.shown = None;
        self.steps.clear();
        self.head = None;
        self.fading.clear();
    }

    /// The version before or after `tip`, the newest one the preview knows.
    fn tip(&self) -> Option<&Arc<Document>> {
        self.steps.back().map(|s| &s.doc).or(self.shown.as_ref())
    }

    /// The document the canvas shows for file `uid`, while the preview holds one back; `None`: the
    /// current document.
    pub fn shown(&self, uid: u64) -> Option<&Arc<Document>> {
        self.shown.as_ref().filter(|_| self.uid == uid)
    }

    /// How many changes are waiting to be shown.
    pub fn pending(&self) -> usize {
        self.steps.len()
    }

    /// Whether anything is held back or fading (the canvas keeps asking for frames then).
    pub fn animating(&self) -> bool {
        !self.steps.is_empty() || !self.fading.is_empty()
    }

    /// An attached agent's command took a file from `before` to `after` (see [`Change`]). Nothing
    /// happens when no canvas wants the preview, when the command changed nothing, or when it left
    /// nothing to show on the page in front (and nothing is waiting).
    pub fn push(&mut self, change: Change, before: &Arc<Document>, after: &Arc<Document>) {
        let Change { now, uid, page, actor, regions } = change;
        if !self.on || same(before, after) {
            return;
        }
        // Not the version the preview was on its way to (the user edited in between), or another
        // file or page: start over from this command's own start.
        if self.uid != uid || self.page != Some(page) || self.tip().is_some_and(|t| !same(t, before)) {
            self.clear();
        }
        // A page the earlier version lacks can't be shown from it.
        if !before.contains(page) || !after.contains(page) {
            self.clear();
            return;
        }
        let changed = places(before, after);
        // No cursor to come to (no region) or nothing to draw on this page: nothing to hold back.
        if self.steps.is_empty() && (regions.is_empty() || !changed.iter().any(|(p, _)| *p == page)) {
            return;
        }
        self.uid = uid;
        self.page = Some(page);
        if self.steps.is_empty() {
            self.shown = Some(before.clone());
            self.head = None;
        }
        match stages(before, after) {
            Some(stages) => {
                for (doc, places) in stages {
                    self.steps.push_back(Step { actor, regions: regions.clone(), places, doc, at: now });
                }
            }
            None => self.steps.push_back(Step { actor, regions, places: changed, doc: after.clone(), at: now }),
        }
        self.compact();
    }

    /// Merge the steps after the first into one when there are more than [`MAX_STEPS`].
    fn compact(&mut self) {
        if self.steps.len() <= MAX_STEPS {
            return;
        }
        let mut tail = self.steps.split_off(1).into_iter();
        let Some(mut merged) = tail.next() else { return };
        for s in tail {
            merged.regions.extend(s.regions);
            merged.places.extend(s.places);
            merged.actor = s.actor;
            merged.doc = s.doc;
        }
        merged.regions.sort_unstable();
        merged.regions.dedup();
        merged.places = join(merged.places);
        self.steps.push_back(merged);
    }

    /// Move on to `now`: end the hold when the canvas is not on the way to the current document or
    /// the hold is too old, and else show each step whose area has been drawn.
    pub fn tick(&mut self, now: f64, f: &Frame<'_>) {
        if !self.on || self.uid != f.uid || self.page != Some(f.page) {
            self.clear();
            return;
        }
        if !self.steps.is_empty() {
            let stale = self.steps.front().is_some_and(|s| now - s.at > MAX_LAG);
            let diverged = self.tip().is_some_and(|t| !same(t, f.current));
            let lost = self.shown.as_ref().is_some_and(|d| !d.contains(f.page));
            if stale || diverged || lost {
                self.clear();
                return;
            }
        }
        self.fading.retain(|x| now - x.revealed < MARK_OUT);
        while let Some(step) = self.steps.front() {
            let rects = rects_in(step, f.page, f.visible);
            if rects.is_empty() || step.regions.is_empty() {
                self.reveal(now, f.page, Vec::new());
                continue;
            }
            let here = f.working.iter().any(|c| c.actor == step.actor && c.region.is_some_and(|r| step.regions.contains(&r)));
            let head = self.head.get_or_insert(Head { since: now, arrived: None });
            if head.arrived.is_none() && (here || now - head.since >= WAIT_MAX) {
                head.arrived = Some(now);
            }
            let arrived = head.arrived;
            if arrived.is_some_and(|t0| now - t0 >= MARK_IN + MARK_HOLD) {
                self.reveal(now, f.page, rects);
            } else {
                break;
            }
        }
        if self.steps.is_empty() {
            self.shown = None;
            self.head = None;
        }
    }

    /// Show the first step's version; its `rects` (none: nothing to draw) fade out.
    fn reveal(&mut self, now: f64, page: NodeId, rects: Vec<Rect>) {
        let Some(step) = self.steps.pop_front() else { return };
        self.head = None;
        self.shown = (!self.steps.is_empty()).then_some(step.doc);
        if !rects.is_empty() {
            self.fading.push(Fade { actor: step.actor, page, rects, revealed: now });
            let over = self.fading.len().saturating_sub(MAX_FADING);
            self.fading.drain(..over);
        }
    }

    /// The areas to draw on `page` at `now`: the one being drawn in for the first waiting step, and
    /// the fading ones of the changes just shown.
    pub fn marks(&self, now: f64, page: NodeId) -> Vec<MarkView> {
        let mut out = Vec::new();
        if let (Some(Head { arrived: Some(t0), .. }), Some(step)) = (self.head, self.steps.front()) {
            let grow = ((now - t0) / MARK_IN).clamp(0.0, 1.0) as f32;
            out.extend(rects_in(step, page, None).into_iter().map(|rect| MarkView { actor: step.actor, rect, grow, alpha: 1.0 }));
        }
        for f in self.fading.iter().filter(|f| f.page == page) {
            let alpha = (1.0 - (now - f.revealed) / MARK_OUT).clamp(0.0, 1.0) as f32;
            out.extend(f.rects.iter().map(|rect| MarkView { actor: f.actor, rect: *rect, grow: 1.0, alpha }));
        }
        out
    }
}
