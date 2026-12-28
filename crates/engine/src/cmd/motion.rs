//! Motion: clips of keyframed layer properties (RSB-120).
//!
//! A clip has a duration in milliseconds and tracks; a track animates one property of one layer
//! between keyframes, each with a value and the easing of the segment that starts at it. Motion is
//! a read-only overlay: the layers keep their own values, and [`document_at`] builds a copy of the
//! document as it looks at a time (for a preview and for a still frame of an export). Nothing here
//! writes an animated value into a layer.
//!
//! Every change is one undo step; the clips sync in a live session as keyed entries
//! (`reissbrett_collab::Entry::Motion`). A track of a layer that was deleted is kept, inert, and
//! listed with `state: "orphaned"` so that undoing the delete brings the animation back
//! (`motion.prune` removes them). `motion.export` writes a clip as JSON, CSS or animated SVG
//! ([`export`]) or as GIF or video ([`render`]); the image and file exports do not animate: [`loss`] lists what they leave out, and
//! their results carry it as `motionLoss`.

mod export;
mod render;

pub use render::{RenderedExport, is_rendered_export};

use std::collections::BTreeMap;

use reissbrett_color::Paint;
use reissbrett_doc::{
    DEFAULT_MOTION_MS, Document, MAX_MOTION_CLIPS, MAX_MOTION_KEYFRAMES, MAX_MOTION_MS, MAX_MOTION_NAME, MAX_MOTION_TRACKS, MotionClip, MotionProp,
    MotionTrack, MotionTrackState, MotionValue, NodeId,
};
use reissbrett_geom::Easing;
use serde_json::{Map, Value, json};

use super::{CommandSpec, ok};
use crate::params::{boolean, color_of, f64_of, fraction_of, get, id, num};
use crate::{Result, Session, bad, spec};

/// What an easing parameter takes, for the messages of a refused one.
const EASING_HELP: &str = "an easing is linear, ease-in, ease-out, ease-in-out, cubic-bezier(x1, y1, x2, y2) (x1 and x2 from 0 to 1), steps(n) or \
steps(n, start|end), as text, or {kind: \"cubicBezier\", x1, y1, x2, y2} / {kind: \"step\", steps, jumpStart?} / [x1, y1, x2, y2]";

/// The properties a track can animate, for messages.
fn property_names() -> String {
    MotionProp::ALL.iter().map(|p| p.path()).collect::<Vec<_>>().join(", ")
}

/// A value as a command reports it: a number, or a colour as `#RRGGBB[AA]`.
pub fn value_json(v: &MotionValue) -> Value {
    match v {
        MotionValue::Number(n) if n.is_finite() => json!(n),
        MotionValue::Number(_) => Value::Null,
        MotionValue::Color(c) => json!(c.to_css_hex()),
    }
}

/// A layer's own value of `prop`, the base a clip overlays; `None` when the layer has none (a font
/// size on a rectangle, a fill colour on a layer without a solid fill).
pub fn base_value(doc: &Document, node: NodeId, prop: MotionProp) -> Option<MotionValue> {
    let n = doc.node(node)?;
    let number = MotionValue::Number;
    Some(match prop {
        MotionProp::X => number(doc.frame_relative(node).as_coeffs()[4]),
        MotionProp::Y => number(doc.frame_relative(node).as_coeffs()[5]),
        MotionProp::Width => number(n.width),
        MotionProp::Height => number(n.height),
        MotionProp::Rotation => number(reissbrett_geom::round_to(reissbrett_geom::rotation_degrees(n.transform), 3)),
        MotionProp::Opacity => number(f64::from(n.opacity)),
        MotionProp::CornerRadius => number(n.corners.radii[0]),
        MotionProp::Fill => MotionValue::Color(n.fills.iter().find_map(Paint::solid_color)?),
        MotionProp::FontSize => number(n.kind.text()?.style_at(0).font_size),
    })
}

/// One track's value at a time, next to the layer's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub node: NodeId,
    pub property: String,
    pub state: MotionTrackState,
    /// What the clip says at that time (`None`: the track has no keyframes).
    pub value: Option<MotionValue>,
    /// What the layer holds itself.
    pub base: Option<MotionValue>,
}

/// Every track of `clip` at `t` ms (wrapped or held as the clip says).
pub fn rows(doc: &Document, clip: &MotionClip, t: f64) -> Vec<Row> {
    let local = clip.local_time(t);
    clip.tracks
        .iter()
        .map(|tr| Row {
            node: tr.node,
            property: tr.property.clone(),
            state: doc.motion_track_state(tr),
            value: tr.sample(local),
            base: tr.prop().and_then(|p| base_value(doc, tr.node, p)),
        })
        .collect()
}

/// Colour the first solid fill of `node` (keeping its visibility and blend mode). Inside an
/// instance the fill counts as overridden, so a sync from the main does not reset it; a variable
/// bound to that fill is let go, as it would write its own value back.
fn paint_first_solid(doc: &mut Document, node: NodeId, color: reissbrett_color::Color) {
    let Some(n) = doc.node_mut(node) else { return };
    let Some(i) = n.fills.iter().position(|p| p.solid_color().is_some()) else { return };
    let p = &mut n.fills[i];
    *p = Paint { visible: p.visible, blend: p.blend, ..Paint::solid(color) };
    n.bound.retain(|k, _| super::lists::list_binding(k) != Some((super::lists::BoundList::Fills, i, "color")));
    if n.source.is_some() {
        n.overrides.insert("fills".to_string());
    }
}

/// Let go of the variables bound to what `prop` animates on `node`: the animated value must win
/// over the variable's, which normalising would otherwise write back over it. The copy that
/// [`document_at`] builds is thrown away, so the layer in the document keeps its binding.
fn release_bindings(doc: &mut Document, node: NodeId, prop: MotionProp) {
    let keys: &[&str] = match prop {
        MotionProp::Width => &["width", "w"],
        MotionProp::Height => &["height", "h"],
        MotionProp::Opacity => &["opacity"],
        MotionProp::CornerRadius => &["cornerRadius", "topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"],
        MotionProp::FontSize => &["fontSize"],
        _ => return,
    };
    if let Some(n) = doc.node_mut(node) {
        n.bound.retain(|k, _| !keys.contains(&k.as_str()));
    }
}

/// The document as it looks `t` ms into clip `clip`: a copy in which every live track's value is
/// applied to its layer (sizes, constraints and auto layout follow, as they do when the property
/// is typed). The document itself is not touched, so the layers' own values stay the editable base.
/// Tracks of deleted layers, of properties that don't apply and of newer builds change nothing.
pub fn document_at(doc: &Document, clip: u64, t: f64) -> Result<Document> {
    let cmd = "motion.evaluate";
    let c = doc.motion_clip(clip).ok_or_else(|| bad(cmd, format!("no motion clip {clip}")))?;
    let mut by_node: BTreeMap<NodeId, Vec<(MotionProp, MotionValue)>> = BTreeMap::new();
    for r in rows(doc, c, t) {
        let (Some(prop), Some(value)) = (MotionProp::from_path(&r.property), r.value) else { continue };
        if r.state == MotionTrackState::Live && value.fits(prop) {
            by_node.entry(r.node).or_default().push((prop, value));
        }
    }
    let mut out = doc.clone();
    // A parent first, so what its children's own tracks say wins over the resize it causes.
    let mut order: Vec<NodeId> = by_node.keys().copied().collect();
    order.sort_by_key(|n| doc.ancestors(*n).len());
    for node in order {
        let mut props = Map::new();
        for (prop, value) in by_node.get(&node).into_iter().flatten() {
            release_bindings(&mut out, node, *prop);
            match value {
                MotionValue::Number(n) => {
                    props.insert(prop.path().to_string(), json!(prop.clamp(*n)));
                }
                MotionValue::Color(c) => paint_first_solid(&mut out, node, *c),
            }
        }
        if !props.is_empty() {
            super::props::apply(cmd, &mut out, node, &props)?;
        }
    }
    crate::normalize(&mut out, doc);
    Ok(out)
}

/// The clip a user means: an id, or a name (exact, else ignoring case).
pub fn find_clip(doc: &Document, query: &str) -> Option<u64> {
    let q = query.trim();
    q.parse::<u64>().ok().and_then(|n| doc.motion_clip(n)).or_else(|| doc.motion_clip_named(q)).map(|c| c.id)
}

fn clip_by(cmd: &str, doc: &Document, v: &Value) -> Result<u64> {
    let found = match v {
        Value::Number(n) => n.as_u64().and_then(|n| doc.motion_clip(n)).map(|c| c.id),
        Value::String(s) => find_clip(doc, s),
        _ => None,
    };
    let shown = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    found.ok_or_else(|| bad(cmd, format!("no motion clip {shown} (motion.list lists them)")))
}

/// The clip the optional `clip` param names (an id or a name): `None` when it is absent.
pub fn clip_param(cmd: &str, doc: &Document, p: &Value) -> Result<Option<u64>> {
    get(p, "clip").map(|v| clip_by(cmd, doc, v)).transpose()
}

fn req_clip(cmd: &str, doc: &Document, p: &Value) -> Result<u64> {
    match get(p, "clip") {
        Some(v) => clip_by(cmd, doc, v),
        None => Err(bad(cmd, "`clip` (a clip id or name) is required (motion.list lists them)")),
    }
}

/// The still frame an export asks for with `motionClip` (an id or a name; without it the file's only
/// clip) at `motionTime` ms (default 0): the document as of then, and the `motion` object the result
/// reports. `None` when neither is given.
pub fn frame_of(cmd: &str, doc: &Document, p: &Value) -> Result<Option<(Document, Value)>> {
    let (clip, time) = (get(p, "motionClip"), get(p, "motionTime"));
    if clip.is_none() && time.is_none() {
        return Ok(None);
    }
    let cid = match clip {
        Some(v) => clip_by(cmd, doc, v)?,
        None => match doc.motion.as_slice() {
            [c] => c.id,
            [] => return Err(bad(cmd, "the file has no motion clip: `motionTime` has nothing to show")),
            _ => return Err(bad(cmd, "`motionTime` needs `motionClip`: the file has several clips (motion.list lists them)")),
        },
    };
    let t = match time {
        None => 0.0,
        Some(v) => f64_of(v).ok_or_else(|| bad(cmd, "`motionTime` must be a number of milliseconds"))?,
    };
    let at = document_at(doc, cid, t)?;
    let c = doc.motion_clip(cid);
    let info = json!({
        "clip": cid,
        "name": c.map(|c| c.name.clone()),
        "time": t,
        "localTime": c.map(|c| c.local_time(t)),
        "still": true,
    });
    Ok(Some((at, info)))
}

/// What a format without motion leaves out: `None` when the document has no clip.
pub fn loss(doc: &Document) -> Option<Value> {
    let note = doc.motion_loss_note()?;
    let clips: Vec<Value> = doc.motion.iter().map(|c| summary(doc, c)).collect();
    Some(json!({"count": doc.motion.len(), "clips": clips, "note": note}))
}

/// Put `motionLoss` (and a one-line `motionWarning`) into an export result when the document has clips.
pub fn add_loss(out: &mut Value, doc: &Document) {
    if let Some(l) = loss(doc) {
        out["motionWarning"] = json!(format!(
            "{} (a still image or file does not animate; motionClip and motionTime export a frame of a clip, motion.export the animation itself)",
            l["note"].as_str().unwrap_or("motion clips are not part of this export")
        ));
        out["motionLoss"] = l;
    }
}

fn keyframe_count(c: &MotionClip) -> usize {
    c.tracks.iter().map(|t| t.keyframes.len()).sum()
}

fn summary(doc: &Document, c: &MotionClip) -> Value {
    let orphaned = c.tracks.iter().filter(|t| doc.motion_track_state(t) == MotionTrackState::Orphaned).count();
    json!({
        "id": c.id,
        "name": c.name,
        "duration": c.duration,
        "loop": c.looping,
        "trackCount": c.tracks.len(),
        "keyframeCount": keyframe_count(c),
        "orphanedTracks": orphaned,
    })
}

fn track_json(doc: &Document, t: &MotionTrack) -> Value {
    let keys: Vec<Value> = t.keyframes.iter().map(|k| json!({"time": k.time, "value": value_json(&k.value), "easing": k.easing.name()})).collect();
    json!({
        "node": t.node,
        "nodeName": doc.node(t.node).map(|n| n.name.clone()),
        "property": t.property,
        "state": doc.motion_track_state(t).id(),
        "keyframes": keys,
    })
}

/// One clip as a command reports it (`full`: with its tracks and keyframes).
pub fn clip_json(doc: &Document, c: &MotionClip, full: bool) -> Value {
    let mut v = summary(doc, c);
    if full {
        v["tracks"] = json!(c.tracks.iter().map(|t| track_json(doc, t)).collect::<Vec<_>>());
    }
    v
}

fn known_prop(cmd: &str, p: &Value) -> Result<MotionProp> {
    let name = crate::params::string(p, "property").ok_or_else(|| bad(cmd, format!("`property` is required ({})", property_names())))?;
    MotionProp::from_path(&name).ok_or_else(|| bad(cmd, format!("`{name}` can't be animated (animatable: {})", property_names())))
}

/// The `property` of an existing track: a known property by its canonical name, else the text as it
/// is (a track of a newer build can still be removed).
fn track_property(cmd: &str, p: &Value) -> Result<String> {
    let name = crate::params::string(p, "property").ok_or_else(|| bad(cmd, format!("`property` is required ({})", property_names())))?;
    Ok(MotionProp::from_path(&name).map_or(name, |m| m.path().to_string()))
}

fn req_node(cmd: &str, doc: &Document, p: &Value) -> Result<NodeId> {
    let n = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    match doc.node(n) {
        Some(node) if !node.is_page() => Ok(n),
        Some(_) => Err(bad(cmd, format!("{n} is a page; animate a layer on it"))),
        None => Err(bad(cmd, format!("no layer {n}"))),
    }
}

/// `key` of the params as a time in the clip: whole milliseconds from 0 to `limit`.
fn time_in(cmd: &str, p: &Value, key: &str, limit: u32) -> Result<u32> {
    let t = num(p, key).ok_or_else(|| bad(cmd, format!("`{key}` must be a number of milliseconds")))?;
    if t < 0.0 {
        return Err(bad(cmd, format!("`{key}` can't be before the start of the clip")));
    }
    if t > f64::from(limit) {
        return Err(bad(cmd, format!("`{key}` {t} is past the end of the clip ({limit} ms): lengthen the clip first (motion.clip.duration)")));
    }
    Ok(t.round() as u32)
}

fn easing_of(cmd: &str, v: &Value) -> Result<Easing> {
    let e = match v {
        Value::String(s) => Easing::parse(s),
        Value::Array(a) if a.len() == 4 => {
            let n: Option<Vec<f64>> = a.iter().map(f64_of).collect();
            n.and_then(|n| match n[..] {
                [x1, y1, x2, y2] => Some(Easing::CubicBezier { x1, y1, x2, y2 }),
                _ => None,
            })
            .filter(|e| e.is_valid())
        }
        Value::Object(_) => serde_json::from_value::<Easing>(v.clone()).ok().filter(|e| e.is_valid()),
        _ => None,
    };
    e.ok_or_else(|| bad(cmd, EASING_HELP))
}

/// The `value` param for `prop` of `node`, else the layer's own value of it.
fn value_of(cmd: &str, doc: &Document, node: NodeId, prop: MotionProp, p: &Value) -> Result<MotionValue> {
    let Some(v) = get(p, "value") else {
        return base_value(doc, node, prop).ok_or_else(|| bad(cmd, format!("layer {node} has no {} to start from: give `value`", prop.path())));
    };
    if prop.is_color() {
        return color_of(v).map(MotionValue::Color).ok_or_else(|| bad(cmd, "`value` must be a colour for `fill` (#RRGGBB, rgb(), or {r, g, b, a})"));
    }
    let n = if prop == MotionProp::Opacity { fraction_of(v) } else { f64_of(v) };
    n.map(|n| MotionValue::Number(prop.clamp(n))).ok_or_else(|| bad(cmd, format!("`value` must be a number for `{}`", prop.path())))
}

/// A new track of `prop` on `node` is allowed: the layer is there and the property applies to it.
fn require_live(cmd: &str, doc: &Document, node: NodeId, prop: MotionProp) -> Result<()> {
    match doc.motion_track_state(&MotionTrack::new(node, prop)) {
        MotionTrackState::Live => Ok(()),
        MotionTrackState::Inapplicable => {
            let why = if prop == MotionProp::Fill { "it has no solid fill" } else { "it is not a text layer" };
            Err(bad(cmd, format!("{} doesn't apply to layer {node}: {why}", prop.path())))
        }
        _ => Err(bad(cmd, format!("no layer {node} to animate"))),
    }
}

/// Edit clip `id` through `f`; the document is written (and an undo step made) only when the clip
/// came out different. Returns whether it did.
fn edit_clip(s: &mut Session, cmd: &str, id: u64, f: impl FnOnce(&mut MotionClip) -> Result<()>) -> Result<bool> {
    let mut clip = s.doc()?.motion_clip(id).cloned().ok_or_else(|| bad(cmd, format!("no motion clip {id}")))?;
    f(&mut clip)?;
    if s.doc()?.motion_clip(id) == Some(&clip) {
        return Ok(false);
    }
    if let Some(c) = s.doc_mut()?.motion_clip_mut(id) {
        *c = clip;
    }
    Ok(true)
}

/// A clip name from params: trimmed, not empty, not longer than a name may be, and not another
/// clip's (ignoring case), since clips are also found by name.
fn name_param(cmd: &str, doc: &Document, p: &Value, own: Option<u64>) -> Result<Option<String>> {
    match get(p, "name") {
        None => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                return Err(bad(cmd, "`name` can't be empty"));
            }
            if t.chars().count() > MAX_MOTION_NAME {
                return Err(bad(cmd, format!("`name` is longer than {MAX_MOTION_NAME} characters")));
            }
            if doc.motion.iter().any(|c| Some(c.id) != own && c.name.eq_ignore_ascii_case(t)) {
                return Err(bad(cmd, format!("there is already a clip named “{t}”")));
            }
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(bad(cmd, "`name` must be a string")),
    }
}

fn duration_param(cmd: &str, p: &Value) -> Result<Option<u32>> {
    let Some(v) = get(p, "duration") else { return Ok(None) };
    let d = f64_of(v).ok_or_else(|| bad(cmd, "`duration` must be a number of milliseconds"))?;
    if !(1.0..=f64::from(MAX_MOTION_MS)).contains(&d) {
        return Err(bad(cmd, format!("`duration` must be from 1 to {MAX_MOTION_MS} milliseconds")));
    }
    Ok(Some(d.round() as u32))
}

fn clip_create(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.clip.create";
    let doc = s.doc()?;
    if doc.motion.len() >= MAX_MOTION_CLIPS {
        return Err(bad(cmd, format!("a document keeps at most {MAX_MOTION_CLIPS} motion clips")));
    }
    let name = match name_param(cmd, doc, p, None)? {
        Some(n) => n,
        None => (doc.motion.len() + 1..)
            .map(|k| format!("Motion {k}"))
            .find(|n| !doc.motion.iter().any(|c| c.name.eq_ignore_ascii_case(n)))
            .unwrap_or_else(|| "Motion".to_string()),
    };
    let duration = duration_param(cmd, p)?.unwrap_or(DEFAULT_MOTION_MS);
    let looping = boolean(p, "loop").unwrap_or(false);
    let n = s.doc_mut()?.new_motion_id();
    let mut clip = MotionClip::new(n, name, duration);
    clip.looping = looping;
    s.doc_mut()?.motion.push(clip);
    let doc = s.doc()?;
    let c = doc.motion_clip(n).ok_or_else(|| bad(cmd, "clip vanished"))?;
    Ok(json!({"id": n, "clip": clip_json(doc, c, false)}))
}

fn clip_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = req_clip("motion.clip.delete", s.doc()?, p)?;
    s.doc_mut()?.motion.retain(|c| c.id != cid);
    ok()
}

fn clip_rename(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.clip.rename";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let name = name_param(cmd, doc, p, Some(cid))?.ok_or_else(|| bad(cmd, "`name` is required"))?;
    edit_clip(s, cmd, cid, |c| {
        c.name = name;
        Ok(())
    })?;
    ok()
}

fn clip_duration(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.clip.duration";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let duration = duration_param(cmd, p)?.ok_or_else(|| bad(cmd, "`duration` is required"))?;
    let trim = boolean(p, "trim").unwrap_or(false);
    let last = doc.motion_clip(cid).map_or(0, MotionClip::last_key);
    if last > duration && !trim {
        return Err(bad(
            cmd,
            format!("a keyframe sits at {last} ms, past {duration} ms: move it first, or give `trim: true` to delete the keyframes past the end"),
        ));
    }
    let mut dropped = 0usize;
    edit_clip(s, cmd, cid, |c| {
        c.duration = duration;
        let mut emptied: Vec<(NodeId, String)> = Vec::new();
        for t in &mut c.tracks {
            let before = t.keyframes.len();
            t.keyframes.retain(|k| k.time <= duration);
            let lost = before - t.keyframes.len();
            dropped += lost;
            if lost > 0 && t.keyframes.is_empty() {
                emptied.push((t.node, t.property.clone()));
            }
        }
        // A track that lost every keyframe has nothing left to say.
        c.tracks.retain(|t| !emptied.iter().any(|(n, p)| *n == t.node && *p == t.property));
        Ok(())
    })?;
    Ok(json!({"ok": true, "trimmed": dropped}))
}

fn clip_loop(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.clip.loop";
    let cid = req_clip(cmd, s.doc()?, p)?;
    let on = boolean(p, "loop").ok_or_else(|| bad(cmd, "`loop` must be true or false"))?;
    edit_clip(s, cmd, cid, |c| {
        c.looping = on;
        Ok(())
    })?;
    ok()
}

fn track_add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.track.add";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = req_node(cmd, doc, p)?;
    let prop = known_prop(cmd, p)?;
    require_live(cmd, doc, node, prop)?;
    let clip = doc.motion_clip(cid).ok_or_else(|| bad(cmd, "no clip"))?;
    if clip.track(node, prop.path()).is_some() {
        return Err(bad(cmd, format!("{} of layer {node} is already animated in this clip (motion.keyframe.set adds keyframes)", prop.path())));
    }
    if clip.tracks.len() >= MAX_MOTION_TRACKS {
        return Err(bad(cmd, format!("a clip keeps at most {MAX_MOTION_TRACKS} tracks")));
    }
    edit_clip(s, cmd, cid, |c| {
        c.tracks.push(MotionTrack::new(node, prop));
        Ok(())
    })?;
    Ok(json!({"clip": cid, "node": node, "property": prop.path()}))
}

fn track_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.track.remove";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    let prop = track_property(cmd, p)?;
    if doc.motion_clip(cid).and_then(|c| c.track(node, &prop)).is_none() {
        return Err(bad(cmd, format!("no track of {prop} on layer {node} in this clip")));
    }
    edit_clip(s, cmd, cid, |c| {
        c.tracks.retain(|t| !(t.node == node && t.property == prop));
        Ok(())
    })?;
    ok()
}

fn keyframe_set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.keyframe.set";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = req_node(cmd, doc, p)?;
    let prop = known_prop(cmd, p)?;
    require_live(cmd, doc, node, prop)?;
    let clip = doc.motion_clip(cid).ok_or_else(|| bad(cmd, "no clip"))?;
    let time = time_in(cmd, p, "time", clip.duration)?;
    let value = value_of(cmd, doc, node, prop, p)?;
    let easing = get(p, "easing").map(|v| easing_of(cmd, v)).transpose()?;
    let track = clip.track(node, prop.path());
    if track.is_none() && clip.tracks.len() >= MAX_MOTION_TRACKS {
        return Err(bad(cmd, format!("a clip keeps at most {MAX_MOTION_TRACKS} tracks")));
    }
    if track.is_some_and(|t| t.keyframes.len() >= MAX_MOTION_KEYFRAMES && t.key_at(time).is_none()) {
        return Err(bad(cmd, format!("a track keeps at most {MAX_MOTION_KEYFRAMES} keyframes")));
    }
    edit_clip(s, cmd, cid, |c| {
        if c.track(node, prop.path()).is_none() {
            c.tracks.push(MotionTrack::new(node, prop));
        }
        if let Some(t) = c.track_mut(node, prop.path()) {
            t.set_key(time, value, easing);
        }
        Ok(())
    })?;
    let key = s.doc()?.motion_clip(cid).and_then(|c| c.track(node, prop.path())).and_then(|t| t.key_at(time).copied());
    Ok(json!({
        "clip": cid, "node": node, "property": prop.path(), "time": time,
        "value": key.as_ref().map(|k| value_json(&k.value)),
        "easing": key.as_ref().map(|k| k.easing.name()),
    }))
}

fn keyframe_move(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.keyframe.move";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    let prop = track_property(cmd, p)?;
    let clip = doc.motion_clip(cid).ok_or_else(|| bad(cmd, "no clip"))?;
    let from = time_in(cmd, p, "from", MAX_MOTION_MS)?;
    let to = time_in(cmd, p, "to", clip.duration)?;
    if clip.track(node, &prop).and_then(|t| t.key_at(from)).is_none() {
        return Err(bad(cmd, format!("no keyframe at {from} ms on {prop} of layer {node}")));
    }
    edit_clip(s, cmd, cid, |c| {
        if let Some(t) = c.track_mut(node, &prop) {
            t.move_key(from, to);
        }
        Ok(())
    })?;
    ok()
}

fn keyframe_duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.keyframe.duplicate";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    let prop = track_property(cmd, p)?;
    let clip = doc.motion_clip(cid).ok_or_else(|| bad(cmd, "no clip"))?;
    let from = time_in(cmd, p, "time", MAX_MOTION_MS)?;
    let to = time_in(cmd, p, "to", clip.duration)?;
    let Some(track) = clip.track(node, &prop) else { return Err(bad(cmd, format!("no track of {prop} on layer {node} in this clip"))) };
    let Some(source) = track.key_at(from).copied() else { return Err(bad(cmd, format!("no keyframe at {from} ms on {prop} of layer {node}"))) };
    if to != from && track.keyframes.len() >= MAX_MOTION_KEYFRAMES && track.key_at(to).is_none() {
        return Err(bad(cmd, format!("a track keeps at most {MAX_MOTION_KEYFRAMES} keyframes")));
    }
    edit_clip(s, cmd, cid, |c| {
        if let Some(t) = c.track_mut(node, &prop) {
            t.set_key(to, source.value, Some(source.easing));
        }
        Ok(())
    })?;
    Ok(json!({"clip": cid, "node": node, "property": prop, "time": to, "value": value_json(&source.value), "easing": source.easing.name()}))
}

fn keyframe_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.keyframe.delete";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    let prop = track_property(cmd, p)?;
    let time = time_in(cmd, p, "time", MAX_MOTION_MS)?;
    if doc.motion_clip(cid).and_then(|c| c.track(node, &prop)).and_then(|t| t.key_at(time)).is_none() {
        return Err(bad(cmd, format!("no keyframe at {time} ms on {prop} of layer {node}")));
    }
    edit_clip(s, cmd, cid, |c| {
        if let Some(t) = c.track_mut(node, &prop) {
            t.remove_key(time);
        }
        // The last keyframe takes its track with it.
        c.tracks.retain(|t| !t.keyframes.is_empty());
        Ok(())
    })?;
    ok()
}

fn easing_set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.easing.set";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let node = id(p, "node").ok_or_else(|| bad(cmd, "`node` must be a layer id"))?;
    let prop = track_property(cmd, p)?;
    let time = time_in(cmd, p, "time", MAX_MOTION_MS)?;
    let easing = easing_of(cmd, get(p, "easing").ok_or_else(|| bad(cmd, EASING_HELP))?)?;
    if doc.motion_clip(cid).and_then(|c| c.track(node, &prop)).and_then(|t| t.key_at(time)).is_none() {
        return Err(bad(cmd, format!("no keyframe at {time} ms on {prop} of layer {node}")));
    }
    edit_clip(s, cmd, cid, |c| {
        if let Some(k) = c.track_mut(node, &prop).and_then(|t| t.keyframes.iter_mut().find(|k| k.time == time)) {
            k.easing = easing;
        }
        Ok(())
    })?;
    Ok(json!({"ok": true, "easing": easing.name()}))
}

fn evaluate(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.evaluate";
    let doc = s.doc()?;
    let cid = req_clip(cmd, doc, p)?;
    let c = doc.motion_clip(cid).ok_or_else(|| bad(cmd, "no clip"))?;
    let t = match get(p, "time") {
        None => 0.0,
        Some(v) => f64_of(v).ok_or_else(|| bad(cmd, "`time` must be a number of milliseconds"))?,
    };
    let values: Vec<Value> = rows(doc, c, t)
        .into_iter()
        .map(|r| {
            json!({
                "node": r.node,
                "nodeName": doc.node(r.node).map(|n| n.name.clone()),
                "property": r.property,
                "state": r.state.id(),
                "value": r.value.as_ref().map(value_json),
                "base": r.base.as_ref().map(value_json),
            })
        })
        .collect();
    Ok(json!({
        "clip": cid, "name": c.name, "time": t, "localTime": c.local_time(t), "duration": c.duration, "loop": c.looping,
        "values": values,
        "note": "a read-only overlay: the layers keep their own values (`base`)",
    }))
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "motion.list";
    let doc = s.doc()?;
    let full = boolean(p, "full").unwrap_or(false);
    let clips: Vec<Value> = match get(p, "clip") {
        Some(v) => {
            let cid = clip_by(cmd, doc, v)?;
            doc.motion_clip(cid).map(|c| clip_json(doc, c, true)).into_iter().collect()
        }
        None => doc.motion.iter().map(|c| clip_json(doc, c, full)).collect(),
    };
    Ok(json!({"clips": clips, "orphanedTracks": doc.motion_orphans()}))
}

fn prune(s: &mut Session, _p: &Value) -> Result<Value> {
    if s.doc()?.motion_orphans() == 0 {
        return Ok(json!({"ok": true, "removed": 0}));
    }
    let removed = s.doc_mut()?.prune_motion_orphans();
    Ok(json!({"ok": true, "removed": removed}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "motion.list",
            "List motion clips",
            "{clip? (an id or name: that clip with its tracks and keyframes), full? (every clip with its tracks and keyframes)}  → {clips: [{id, name, duration (ms), loop, trackCount, keyframeCount, orphanedTracks, tracks?: [{node, nodeName, property, state (live|orphaned|unsupported|inapplicable), keyframes: [{time, value, easing}]}]}], orphanedTracks}",
            false,
            list
        ),
        spec!(
            "motion.evaluate",
            "Evaluate motion at a time",
            "{clip (an id or name), time? (ms, default 0; past the end it holds the last values, or wraps in a looping clip)}  → {values: [{node, nodeName, property, state, value (what the clip says at that time), base (what the layer holds itself)}], localTime, …}: a read-only overlay, nothing is written to the layers. `file.export` with `motionClip` and `motionTime` renders a still frame of it",
            false,
            evaluate
        ),
        spec!(
            "motion.export",
            "Export motion",
            "{format (json|css|svg|gif|mp4|webm; or from the extension of `path`), clip? (an id or name; needed when there are several), ids? (layers to export, with what is inside them; default: json and css every animated layer, svg the top layers of the current page; gif, mp4 and webm take one layer, the frame, default the only animated top-level one), path? (else returns base64 `data`), fps? (gif 1-50, default 25; mp4 and webm 1-60, default 30), quality? (1-100, default 80; gif, mp4, webm), loop? (gif: repeat or play once; default the clip's), scale? (gif, mp4, webm), svgOutlineText?, svgIdAttribute?, svgSimplifyStroke?, contentsOnly?, includeBoundingBox? (svg, as for file.export)}  writes a motion clip: versioned JSON (the tracks as they are, docs/schemas/motion-1.schema.json), CSS @keyframes for the class names of the layers' HTML code, an SVG animated with SMIL, or one frame as an animated GIF, H.264 MP4 or VP9 WebM (desktop and CLI; no sound) → {format, clip, layers (animated) | frame, frames, fps, width, height, warnings (what is left out or approximated), bytes, path | data}. Refused when nothing would animate, or when the frames would be too large. The document is not changed",
            false,
            export::export
        ),
        spec!(
            "motion.clip.create",
            "Add motion clip",
            "{name? (default \"Motion N\"; unique, ignoring case), duration? (ms, 1 to 3600000, default 1000), loop? (default false)}  → {id, clip}",
            true,
            clip_create
        ),
        spec!("motion.clip.rename", "Rename motion clip", "{clip (an id or name), name}", true, clip_rename),
        spec!(
            "motion.clip.delete",
            "Delete motion clip",
            "{clip (an id or name)}  → the clip and its tracks go; one undo step brings them back",
            true,
            clip_delete
        ),
        spec!(
            "motion.clip.duration",
            "Set motion clip duration",
            "{clip (an id or name), duration (ms, 1 to 3600000), trim? (true: delete the keyframes past the new end; else a shorter clip than its last keyframe is refused)}  → {trimmed}",
            true,
            clip_duration
        ),
        spec!(
            "motion.clip.loop",
            "Loop motion clip",
            "{clip (an id or name), loop (true|false)}  → a looping clip starts over when it ends",
            true,
            clip_loop
        ),
        spec!(
            "motion.track.add",
            "Add motion track",
            "{clip (an id or name), node (a layer), property (x|y|width|height|rotation|opacity|cornerRadius|fill|fontSize)}  → an empty track; `motion.keyframe.set` also makes the track when it is missing. fill is the first solid fill, fontSize needs a text layer",
            true,
            track_add
        ),
        spec!(
            "motion.track.remove",
            "Remove motion track",
            "{clip (an id or name), node, property}  → the track with its keyframes (also one of a deleted layer)",
            true,
            track_remove
        ),
        spec!(
            "motion.keyframe.set",
            "Set keyframe",
            "{clip (an id or name), node (a layer), property (x|y|width|height|rotation|opacity|cornerRadius|fill|fontSize), time (ms, from 0 to the clip's duration), value? (a number, or a colour for fill; default: what the layer holds now; opacity 0 to 1, clamped to what the property allows), easing? (of the segment that starts here: linear|ease-in|ease-out|ease-in-out|cubic-bezier(x1, y1, x2, y2)|steps(n[, start|end]) or {kind, …} or [x1, y1, x2, y2]; kept when the keyframe exists, else linear)}  → {value, easing}: makes the track when it is missing; a keyframe at that time is replaced. The layer's own value is not changed",
            true,
            keyframe_set
        ),
        spec!(
            "motion.keyframe.move",
            "Move keyframe",
            "{clip (an id or name), node, property, from (ms), to (ms, within the clip; a keyframe there is replaced)}",
            true,
            keyframe_move
        ),
        spec!(
            "motion.keyframe.duplicate",
            "Duplicate keyframe",
            "{clip (an id or name), node, property, time (ms: the keyframe to copy), to (ms, within the clip; a keyframe there is replaced)}  → {time, value, easing}: the copy has the value and the easing of the original",
            true,
            keyframe_duplicate
        ),
        spec!(
            "motion.keyframe.delete",
            "Delete keyframe",
            "{clip (an id or name), node, property, time (ms)}  → the last keyframe of a track takes the track with it",
            true,
            keyframe_delete
        ),
        spec!(
            "motion.easing.set",
            "Set keyframe easing",
            "{clip (an id or name), node, property, time (ms: the keyframe), easing (linear|ease-in|ease-out|ease-in-out|cubic-bezier(x1, y1, x2, y2) (x1 and x2 from 0 to 1)|steps(n[, start|end]) or {kind, …} or [x1, y1, x2, y2])}  → {easing}: the easing shapes the segment from this keyframe to the next",
            true,
            easing_set
        ),
        spec!(
            "motion.prune",
            "Remove orphaned motion tracks",
            "{}  → {removed}: deletes the tracks whose layer was deleted (they are kept until then, so undoing the delete brings the animation back)",
            true,
            prune
        ),
        spec!(
            "motion.loss",
            "List motion a copy would drop",
            "{}  → {count, clips, note} or {count: 0}: the motion clips that SVG, PDF, Android Vector Drawable, PNG, JPG, WebP, `.fig` and Penpot exports and a `.figcraft` compatibility copy (`file.saveCopy {compat: true}`) leave out; those results carry the same list as `motionLoss`",
            false,
            |s, _| {
                let doc = s.doc()?;
                Ok(loss(doc).unwrap_or_else(|| json!({"count": 0})))
            }
        ),
    ]
}
