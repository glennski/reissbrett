//! `motion.export`: a motion clip as versioned JSON, CSS keyframes or animated SVG (RSB-23); GIF and
//! video are in [`super::render`].
//!
//! JSON holds the tracks as they are (`docs/schemas/motion-1.schema.json`). CSS and SVG are
//! derived from the document as it looks at a time ([`super::document_at`]), so they show what the
//! timeline shows, including what auto layout and constraints make of an animated size. Each
//! animated value is written with the easing of its keyframes where the value follows it (checked
//! at points in between), else in steps of 1/60 s. Nothing here changes the document.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::rc::Rc;

use base64::Engine as _;
use reissbrett_color::{Color, ColorProfile, Oklch, Paint};
use reissbrett_doc::{
    Document, EffectKind, ExportFormat, ExportSetting, MotionClip, MotionProp, MotionTrack, MotionTrackState, MotionValue, NodeId, NodeKind,
};
use reissbrett_geom::{Affine, Easing, Point, Rect};
use serde_json::{Value, json};

use super::render::{RenderedExport, format_of};
use super::{base_value, clip_param, document_at};
use crate::cmd::file::{drawn_layers, export_area, export_setting};
use crate::params::{get, req_targets, string};
use crate::{EngineError, Result, Session, bad};

const CMD: &str = "motion.export";
/// Names the JSON file; [`JSON_VERSION`] goes up when a reader would misread a newer one.
const JSON_FORMAT: &str = "reissbrett.motion";
const JSON_VERSION: u32 = 1;
/// The step, in ms, of a stretch no one curve describes.
const STEP_MS: f64 = 1000.0 / 60.0;
/// The most such steps over a whole clip.
const MAX_SAMPLES: f64 = 600.0;
/// Where between two keys a value is checked against a curve (chosen to miss the jumps of
/// `steps()`).
const CHECKS: [f64; 5] = [0.1337, 0.2861, 0.5173, 0.7129, 0.9091];
/// Stands for a number in [`Sample::shape`].
const NUM: char = '\u{1}';

pub(super) fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = string(p, "path");
    let format = match format_of(p).as_deref() {
        Some(f @ ("json" | "css" | "svg")) => f.to_string(),
        Some("gif" | "mp4" | "webm") => return RenderedExport::prepare(s, p)?.run(&mut |_, _| true),
        _ => return Err(bad(CMD, "`format`: json|css|svg|gif|mp4|webm (or a `path` with that extension)")),
    };
    // Options of the formats drawn frame by frame.
    if let Some(key) = ["fps", "quality", "loop", "scale"].iter().find(|k| get(p, k).is_some_and(|v| !v.is_null())) {
        return Err(bad(CMD, format!("`{key}` is for gif, mp4 and webm, not {format}")));
    }
    let doc = s.doc()?;
    let clip = pick_clip(doc, p)?;
    let named = match get(p, "ids") {
        Some(Value::Array(a)) if a.is_empty() => None,
        Some(_) => Some(req_targets(CMD, s, p)?),
        None => None,
    };

    let mut warnings = Vec::new();
    // SVG draws a picture, so it needs layers: the named ones, else a page's.
    let ids = match (&named, format.as_str()) {
        (Some(ids), _) => Some(ids.clone()),
        (None, "svg") => {
            let pages: Vec<NodeId> = live_tracks(doc, &clip).filter_map(|t| doc.page_of(t.node)).collect();
            let current = s.page()?;
            let page = if pages.contains(&current) { current } else { pages.first().copied().unwrap_or(current) };
            Some(doc.node(page).map(|p| p.children.clone()).unwrap_or_default())
        }
        _ => None,
    };
    let scope: Option<BTreeSet<NodeId>> = ids.as_ref().map(|ids| ids.iter().flat_map(|i| doc.subtree(*i)).collect());
    let tracks = usable_tracks(doc, &clip, scope.as_ref(), &mut warnings)?;

    let (text, layers) = match format.as_str() {
        "json" => to_json(doc, &clip, &tracks, &mut warnings)?,
        "css" => to_css(doc, &clip, &tracks, named.as_deref(), &mut warnings)?,
        _ => {
            let mut setting = export_setting(CMD, ExportSetting::default(), p)?;
            setting.format = ExportFormat::Svg;
            to_svg(doc, &clip, &tracks, &ids.unwrap_or_default(), &setting, &mut warnings)?
        }
    };
    warnings.dedup();
    let mut out = json!({
        "format": format,
        "clip": {"id": clip.id, "name": clip.name, "duration": clip.duration, "loop": clip.looping},
        "layers": layers,
        "warnings": warnings,
        "bytes": text.len(),
    });
    match path {
        Some(path) => {
            crate::file_access::write(&path, text.as_bytes())?;
            out["path"] = json!(path);
        }
        None => out["data"] = json!(base64::engine::general_purpose::STANDARD.encode(text.as_bytes())),
    }
    Ok(out)
}

/// The clip `clip` names, else the file's only one.
pub(super) fn pick_clip(doc: &Document, p: &Value) -> Result<MotionClip> {
    let cid = match clip_param(CMD, doc, p)? {
        Some(c) => c,
        None => match doc.motion.as_slice() {
            [c] => c.id,
            [] => return Err(bad(CMD, "the file has no motion clip: there is no animation to export")),
            _ => return Err(bad(CMD, "`clip` (a clip id or name) is required: the file has several clips (motion.list lists them)")),
        },
    };
    doc.motion_clip(cid).cloned().ok_or_else(|| bad(CMD, "no clip"))
}

/// The tracks of `clip` an export can show (of the layers in `scope`, when given); the others are
/// named in `warnings`. Refused when none is left.
pub(super) fn usable_tracks(
    doc: &Document,
    clip: &MotionClip,
    scope: Option<&BTreeSet<NodeId>>,
    warnings: &mut Vec<String>,
) -> Result<Vec<MotionTrack>> {
    let mut tracks = Vec::new();
    for t in &clip.tracks {
        let who = doc.node(t.node).map_or_else(|| format!("layer {} (deleted)", t.node), |n| n.name.clone());
        let why = match doc.motion_track_state(t) {
            MotionTrackState::Orphaned => Some("its layer was deleted"),
            MotionTrackState::Unsupported => Some("this version doesn't know the property"),
            MotionTrackState::Inapplicable => Some("the layer has no such property"),
            MotionTrackState::Live if t.keyframes.is_empty() => Some("it has no keyframes"),
            MotionTrackState::Live if !t.prop().is_some_and(|p| t.keyframes.iter().all(|k| k.value.fits(p))) => {
                Some("its values don't fit the property")
            }
            MotionTrackState::Live if scope.is_some_and(|s| !s.contains(&t.node)) => Some("the layer is not among the exported ones"),
            MotionTrackState::Live => None,
        };
        match why {
            Some(why) => warnings.push(format!("{who}: its {} track is left out ({why})", t.property)),
            None => tracks.push(t.clone()),
        }
    }
    if tracks.is_empty() {
        let why = if warnings.is_empty() { "it has no tracks".to_string() } else { warnings.join("; ") };
        return Err(bad(CMD, format!("clip \"{}\" has no animation to export: {why}", clip.name)));
    }
    Ok(tracks)
}

fn live_tracks<'a>(doc: &'a Document, clip: &'a MotionClip) -> impl Iterator<Item = &'a MotionTrack> {
    clip.tracks.iter().filter(|t| !t.keyframes.is_empty() && doc.motion_track_state(t) == MotionTrackState::Live)
}

/// The layers `tracks` animate, in track order.
fn animated(tracks: &[MotionTrack]) -> Vec<NodeId> {
    let mut seen = BTreeSet::new();
    tracks.iter().map(|t| t.node).filter(|n| seen.insert(*n)).collect()
}

fn name_of(doc: &Document, id: NodeId) -> String {
    doc.node(id).map_or_else(|| id.to_string(), |n| n.name.clone())
}

// ---------------------------------------------------------------- JSON

fn to_json(doc: &Document, clip: &MotionClip, tracks: &[MotionTrack], warnings: &mut [String]) -> Result<(String, usize)> {
    let srgb = doc.color_profile.conversion_to(ColorProfile::Srgb);
    let value = |v: MotionValue| match v {
        MotionValue::Color(c) => super::value_json(&MotionValue::Color(srgb.apply(c))),
        n => super::value_json(&n),
    };
    let layers: Vec<Value> = animated(tracks)
        .into_iter()
        .map(|node| {
            let tracks: Vec<Value> = tracks
                .iter()
                .filter(|t| t.node == node)
                .map(|t| {
                    let last = t.keyframes.len().saturating_sub(1);
                    let keys: Vec<Value> = t
                        .keyframes
                        .iter()
                        .enumerate()
                        .map(|(i, k)| {
                            let mut v = json!({"time": k.time, "value": value(k.value)});
                            // A key's easing shapes the segment to the next one, so the last has none.
                            if i < last {
                                v["easing"] = json!(k.easing.name());
                            }
                            v
                        })
                        .collect();
                    let prop = t.prop();
                    json!({
                        "property": prop.map_or_else(|| t.property.clone(), |p| p.path().to_string()),
                        "base": prop.and_then(|p| base_value(doc, node, p)).map(value),
                        "keyframes": keys,
                    })
                })
                .collect();
            json!({"node": node, "name": name_of(doc, node), "tracks": tracks})
        })
        .collect();
    let count = layers.len();
    let out = json!({
        "format": JSON_FORMAT,
        "version": JSON_VERSION,
        "clip": {"id": clip.id, "name": clip.name, "duration": clip.duration, "loop": clip.looping},
        "layers": layers,
        "warnings": warnings,
    });
    let mut text = serde_json::to_string_pretty(&out).map_err(|e| EngineError::Other(e.to_string()))?;
    text.push('\n');
    Ok((text, count))
}

// ---------------------------------------------------------------- values over time

/// One value of an animated attribute: its numbers, and the text around them (two values
/// interpolate number by number only when that matches).
#[derive(Clone, Debug, PartialEq)]
struct Sample {
    nums: Vec<f64>,
    shape: String,
}

impl Sample {
    fn of(nums: Vec<f64>) -> Self {
        Sample { nums, shape: String::new() }
    }

    /// An attribute's text: a `#rrggbb` colour as its channels, otherwise its numbers.
    fn parse(text: &str) -> Self {
        if let Some(c) = text.strip_prefix('#').filter(|h| h.len() == 6).and_then(Color::from_hex) {
            let [r, g, b, _] = c.to_rgba8();
            return Sample { nums: vec![f64::from(r), f64::from(g), f64::from(b)], shape: "#".into() };
        }
        fn flush(cur: &mut String, nums: &mut Vec<f64>, shape: &mut String) {
            match cur.parse::<f64>() {
                Ok(n) => {
                    nums.push(n);
                    shape.push(NUM);
                }
                Err(_) => shape.push_str(cur),
            }
            cur.clear();
        }
        let (mut nums, mut shape, mut cur) = (Vec::new(), String::new(), String::new());
        for c in text.chars() {
            match c {
                '-' => {
                    flush(&mut cur, &mut nums, &mut shape);
                    cur.push(c);
                }
                '0'..='9' | '.' => cur.push(c),
                _ => {
                    flush(&mut cur, &mut nums, &mut shape);
                    shape.push(c);
                }
            }
        }
        flush(&mut cur, &mut nums, &mut shape);
        Sample { nums, shape }
    }

    /// The attribute text again.
    fn text(&self) -> String {
        if self.shape == "#" {
            let c = |i: usize| self.nums.get(i).map_or(0, |v| v.round().clamp(0.0, 255.0) as u8);
            return format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2));
        }
        let mut nums = self.nums.iter();
        let mut out = String::new();
        for c in self.shape.chars() {
            if c == NUM {
                out.push_str(&nums.next().map(|v| dec(*v, 3)).unwrap_or_default());
            } else {
                out.push(c);
            }
        }
        out
    }

    fn matches(&self, other: &Sample) -> bool {
        self.shape == other.shape && self.nums.len() == other.nums.len()
    }

    /// `self` a fraction `u` of the way to `other` (of the same shape).
    fn lerp(&self, other: &Sample, u: f64) -> Sample {
        Sample { nums: self.nums.iter().zip(&other.nums).map(|(a, b)| a + (b - a) * u).collect(), shape: self.shape.clone() }
    }

    fn near(&self, other: &Sample, tol: f64) -> bool {
        self.matches(other) && self.nums.iter().zip(&other.nums).all(|(a, b)| (a - b).abs() <= tol)
    }
}

/// A value at a time, and the curve of the stretch that starts there.
#[derive(Clone, Debug)]
struct Key {
    t: f64,
    value: Sample,
    ease: Easing,
}

/// The times of an attribute that `tracks` drive: their keys, and both ends of the clip.
fn key_times<'a>(tracks: impl Iterator<Item = &'a MotionTrack>, duration: f64) -> Vec<f64> {
    let mut times: BTreeSet<u32> = tracks.flat_map(|t| t.keyframes.iter().map(|k| k.time)).filter(|t| f64::from(*t) < duration).collect();
    times.insert(0);
    times.into_iter().map(f64::from).chain([duration]).collect()
}

/// The keys of one attribute between `times`, its value at a time being `at`. A stretch the value
/// follows one of the curves of `tracks` (or a line) over is one key; else it is cut into steps.
fn plan(times: &[f64], tracks: &[MotionTrack], tol: f64, duration: f64, at: &mut dyn FnMut(f64) -> Result<Sample>) -> Result<Vec<Key>> {
    let step = STEP_MS.max(duration / MAX_SAMPLES);
    let mut keys = Vec::new();
    for w in times.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (from, to) = (at(a)?, at(b)?);
        let mut curves: Vec<Easing> = Vec::new();
        for e in tracks.iter().filter_map(|t| t.keyframes.iter().find(|k| f64::from(k.time) == a)).map(|k| k.easing).chain([Easing::Linear]) {
            if !curves.contains(&e) {
                curves.push(e);
            }
        }
        let mut curve = None;
        for e in curves {
            if follows(a, b, &from, &to, e, tol, at)? {
                // A stretch that holds still has no curve to speak of.
                curve = Some(if from.near(&to, tol) { Easing::Linear } else { e });
                break;
            }
        }
        match curve {
            Some(ease) => keys.push(Key { t: a, value: from, ease }),
            None => {
                let n = ((b - a) / step).ceil().max(2.0) as usize;
                keys.push(Key { t: a, value: from, ease: Easing::Linear });
                for i in 1..n {
                    let t = a + (b - a) * i as f64 / n as f64;
                    keys.push(Key { t, value: at(t)?, ease: Easing::Linear });
                }
            }
        }
    }
    keys.push(Key { t: duration, value: at(duration)?, ease: Easing::Linear });
    Ok(keys)
}

fn follows(a: f64, b: f64, from: &Sample, to: &Sample, ease: Easing, tol: f64, at: &mut dyn FnMut(f64) -> Result<Sample>) -> Result<bool> {
    if !from.matches(to) {
        return Ok(false);
    }
    for tau in CHECKS {
        if !at(a + (b - a) * tau)?.near(&from.lerp(to, ease.apply(tau)), tol) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the attribute ever differs from `rest`.
fn leaves(keys: &[Key], rest: &Sample, tol: f64) -> bool {
    keys.iter().any(|k| !k.value.near(rest, tol))
}

/// What a layer looks like at a time, as far as the exports read it.
#[derive(Clone)]
struct Look {
    /// The X and Y of the layer's transform, in its parent.
    at: (f64, f64),
    world: Affine,
    size: (f64, f64),
    radius: f64,
    opacity: f64,
    fill: Option<Color>,
    font: Option<f64>,
}

fn look(doc: &Document, id: NodeId) -> Option<Look> {
    let n = doc.node(id)?;
    let c = n.transform.as_coeffs();
    Some(Look {
        at: (c[4], c[5]),
        world: doc.world_transform(id),
        size: (n.width, n.height),
        radius: n.corners.radii[0],
        opacity: f64::from(n.opacity),
        fill: n.fills.iter().find_map(Paint::solid_color),
        font: n.kind.text().map(|t| t.style_at(0).font_size),
    })
}

impl Look {
    fn same(&self, o: &Look) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        self.world.as_coeffs().iter().zip(o.world.as_coeffs()).all(|(a, b)| near(*a, b)) && near(self.size.0, o.size.0) && near(self.size.1, o.size.1)
    }
}

/// The document at times of the clip, its colours in sRGB.
struct Frames {
    /// The clip doesn't loop here, so its end reads as the end and not as the start.
    doc: Document,
    clip: u64,
    /// The layers looked at.
    nodes: Vec<NodeId>,
    cache: HashMap<u64, Rc<HashMap<NodeId, Look>>>,
}

impl Frames {
    fn new(doc: &Document, clip: u64) -> Self {
        let mut doc = doc.clone();
        if let Some(c) = doc.motion_clip_mut(clip) {
            c.looping = false;
        }
        Frames { doc, clip, nodes: Vec::new(), cache: HashMap::new() }
    }

    fn document(&self, t: f64) -> Result<Document> {
        let doc = document_at(&self.doc, self.clip, t)?;
        let converted = match doc.in_srgb() {
            std::borrow::Cow::Owned(d) => Some(d),
            std::borrow::Cow::Borrowed(_) => None,
        };
        Ok(converted.unwrap_or(doc))
    }

    fn at(&mut self, t: f64) -> Result<Rc<HashMap<NodeId, Look>>> {
        if let Some(l) = self.cache.get(&t.to_bits()) {
            return Ok(l.clone());
        }
        let doc = self.document(t)?;
        let looks: Rc<HashMap<NodeId, Look>> = Rc::new(self.nodes.iter().filter_map(|&id| Some((id, look(&doc, id)?))).collect());
        self.cache.insert(t.to_bits(), looks.clone());
        Ok(looks)
    }

    fn look(&mut self, t: f64, id: NodeId) -> Result<Look> {
        self.at(t)?.get(&id).cloned().ok_or(EngineError::NoNode(id))
    }
}

/// The keys of the clip and the points between them: where a change is looked for.
fn check_times(tracks: &[MotionTrack], duration: f64) -> Vec<f64> {
    let times = key_times(tracks.iter(), duration);
    let mut out = Vec::new();
    for w in times.windows(2) {
        out.push(w[0]);
        out.extend(CHECKS.iter().map(|tau| w[0] + (w[1] - w[0]) * tau));
    }
    out.push(duration);
    out
}

/// The rotation a layer's own track turns it by since `t = 0` or its base (degrees, counter-clockwise
/// like the Rotation field).
fn turned(track: Option<&MotionTrack>, t: f64, since: f64) -> f64 {
    track.and_then(|tr| tr.sample(t)).and_then(|v| v.number()).map_or(0.0, |v| v - since)
}

fn dec(v: f64, places: i32) -> String {
    let k = 10f64.powi(places);
    let r = if v.is_finite() { (v * k).round() / k } else { 0.0 };
    if r == 0.0 { "0".into() } else { r.to_string() }
}

// ---------------------------------------------------------------- CSS

/// One CSS property of one layer over time.
struct Channel {
    /// The keyframes' name ends in this.
    suffix: &'static str,
    property: &'static str,
    keys: Vec<Key>,
}

fn css_value(property: &str, v: &Sample) -> String {
    let n = |i: usize| v.nums.get(i).copied().unwrap_or(0.0);
    match property {
        "translate" => format!("{}px {}px", dec(n(0), 3), dec(n(1), 3)),
        "rotate" => format!("{}deg", dec(n(0), 3)),
        "opacity" => dec(n(0), 4),
        // OKLab, the space the timeline mixes colours in, so the browser mixes them the same way.
        "color" | "background-color" => format!("oklab({} {} {} / {})", dec(n(0), 5), dec(n(1), 5), dec(n(2), 5), dec(n(3), 4)),
        _ => format!("{}px", dec(n(0), 3)),
    }
}

fn oklab(c: Color) -> Sample {
    let p = Oklch::from_color(c);
    let h = f64::from(p.h).to_radians();
    Sample::of(vec![f64::from(p.l), f64::from(p.c) * h.cos(), f64::from(p.c) * h.sin(), f64::from(c.a)])
}

/// The page-level layer that holds `id`.
fn top_of(doc: &Document, id: NodeId) -> NodeId {
    doc.ancestors(id).into_iter().filter(|a| doc.node(*a).is_some_and(|n| !n.is_page())).last().unwrap_or(id)
}

/// The class of each layer of `roots` as their HTML code names them, unique over all of them.
fn class_names(doc: &Document, roots: &[NodeId], warnings: &mut Vec<String>) -> HashMap<NodeId, String> {
    let mut used = BTreeSet::new();
    let mut out = HashMap::new();
    for &root in roots {
        let mut own = BTreeSet::new();
        for (id, class) in crate::codegen::classes(doc, root) {
            let mut unique = class.clone();
            let mut k = 2;
            while used.contains(&unique) && !own.contains(&unique) {
                unique = format!("{class}-{k}");
                k += 1;
            }
            if unique != class {
                warnings.push(format!("{}: its class is {unique} here, as another exported frame's code has .{class} too", name_of(doc, id)));
            }
            own.insert(unique.clone());
            out.entry(id).or_insert(unique);
        }
        used.extend(own);
    }
    out
}

fn to_css(
    doc: &Document,
    clip: &MotionClip,
    tracks: &[MotionTrack],
    named: Option<&[NodeId]>,
    warnings: &mut Vec<String>,
) -> Result<(String, usize)> {
    let duration = f64::from(clip.duration.max(1));
    let layers = animated(tracks);
    let roots: Vec<NodeId> = match named {
        Some(ids) => crate::cmd::edit::roots(doc, ids),
        None => {
            let mut seen = BTreeSet::new();
            layers.iter().map(|l| top_of(doc, *l)).filter(|r| seen.insert(*r)).collect()
        }
    };
    let classes = class_names(doc, &roots, warnings);
    let base = doc.in_srgb();
    let mut frames = Frames::new(doc, clip.id);
    frames.nodes = roots.iter().flat_map(|r| doc.subtree(*r)).collect();
    others_move(doc, &mut frames, tracks, &layers, warnings)?;

    let mut used = crate::codegen::Names::default();
    let slug = crate::codegen::class_name(&clip.name, "motion", &mut used);
    let mut spare = crate::codegen::Names::default();
    for c in classes.values() {
        spare.insert(c.clone());
    }
    let mut css = format!(
        "/* Motion clip \"{}\": {} ms, {}. The classes are those of the HTML code of the same layers. */\n",
        clip.name.replace("*/", "* /").replace(['\n', '\r'], " "),
        clip.duration,
        if clip.looping { "loops" } else { "plays once" }
    );
    let mut count = 0;
    for &layer in &layers {
        let Some(n) = doc.node(layer) else { continue };
        let own: Vec<MotionTrack> = tracks.iter().filter(|t| t.node == layer).cloned().collect();
        let track = |prop: MotionProp| own.iter().find(|t| t.prop() == Some(prop));
        let has = |props: &[MotionProp]| own.iter().any(|t| t.prop().is_some_and(|p| props.contains(&p)));
        let rest = look(&base, layer).ok_or(EngineError::NoNode(layer))?;
        let rest_turn = base_value(doc, layer, MotionProp::Rotation).and_then(|v| v.number()).unwrap_or(0.0);
        let vector = matches!(n.kind, NodeKind::Vector { .. });
        let fill_property = if n.kind.text().is_some() { "color" } else { "background-color" };
        let mut channels = Vec::new();

        use MotionProp::{CornerRadius, Fill, FontSize, Height, Opacity, Rotation, Width, X, Y};
        let mut channel = |frames: &mut Frames,
                           suffix: &'static str,
                           property: &'static str,
                           drivers: &[MotionProp],
                           rest: Sample,
                           tol: f64,
                           value: &dyn Fn(&Look) -> Sample|
         -> Result<()> {
            if !has(drivers) {
                return Ok(());
            }
            let driving: Vec<MotionTrack> = own.iter().filter(|t| t.prop().is_some_and(|p| drivers.contains(&p))).cloned().collect();
            let times = key_times(driving.iter(), duration);
            let keys = plan(&times, &driving, tol, duration, &mut |t| Ok(value(&frames.look(t, layer)?)))?;
            if leaves(&keys, &rest, tol) {
                channels.push(Channel { suffix, property, keys });
            }
            Ok(())
        };
        channel(&mut frames, "translate", "translate", &[X, Y, Rotation], Sample::of(vec![0.0, 0.0]), 0.05, &|l| {
            Sample::of(vec![l.at.0 - rest.at.0, l.at.1 - rest.at.1])
        })?;
        channel(&mut frames, "width", "width", &[Width], Sample::of(vec![rest.size.0]), 0.05, &|l| Sample::of(vec![l.size.0]))?;
        channel(&mut frames, "height", "height", &[Height], Sample::of(vec![rest.size.1]), 0.05, &|l| Sample::of(vec![l.size.1]))?;
        channel(&mut frames, "opacity", "opacity", &[Opacity], Sample::of(vec![rest.opacity]), 0.002, &|l| Sample::of(vec![l.opacity]))?;
        if vector && has(&[CornerRadius, Fill]) {
            warnings.push(format!("{}: its corner radius and fill are left out: the HTML code draws it as an image", n.name));
        } else {
            channel(&mut frames, "radius", "border-radius", &[CornerRadius], Sample::of(vec![rest.radius]), 0.05, &|l| Sample::of(vec![l.radius]))?;
            if let Some(c) = rest.fill {
                channel(&mut frames, "fill", fill_property, &[Fill], oklab(c), 0.002, &|l| oklab(l.fill.unwrap_or(c)))?;
            }
        }
        channel(&mut frames, "font", "font-size", &[FontSize], Sample::of(vec![rest.font.unwrap_or(0.0)]), 0.05, &|l| {
            Sample::of(vec![l.font.unwrap_or(0.0)])
        })?;
        // The turn comes from the track: the transform can't tell a full turn from none.
        if let Some(turn) = track(Rotation) {
            let turn = std::slice::from_ref(turn);
            let keys =
                plan(&key_times(turn.iter(), duration), turn, 0.01, duration, &mut |t| Ok(Sample::of(vec![-turned(turn.first(), t, rest_turn)])))?;
            if leaves(&keys, &Sample::of(vec![0.0]), 0.01) {
                channels.push(Channel { suffix: "rotate", property: "rotate", keys });
            }
        }

        for t in &own {
            let shown = match t.prop() {
                Some(X | Y) => channels.iter().any(|c| c.suffix == "translate"),
                Some(Rotation) => channels.iter().any(|c| c.suffix == "rotate"),
                Some(Width) => channels.iter().any(|c| c.suffix == "width"),
                Some(Height) => channels.iter().any(|c| c.suffix == "height"),
                Some(Opacity) => channels.iter().any(|c| c.suffix == "opacity"),
                Some(CornerRadius) => vector || channels.iter().any(|c| c.suffix == "radius"),
                Some(Fill) => vector || channels.iter().any(|c| c.suffix == "fill"),
                Some(FontSize) => channels.iter().any(|c| c.suffix == "font"),
                None => true,
            };
            if !shown {
                warnings.push(format!(
                    "{}: its {} track changes nothing (it holds the layer's own value, or auto layout places the layer)",
                    n.name, t.property
                ));
            }
        }
        if channels.is_empty() {
            continue;
        }
        let class = match classes.get(&layer) {
            Some(c) => c.clone(),
            None => {
                warnings.push(format!("{}: the HTML code doesn't have this layer (it is hidden), so give its element the class", n.name));
                crate::codegen::class_name(&n.name, "layer", &mut spare)
            }
        };
        let _ = writeln!(css, "\n/* {} */", n.name.replace("*/", "* /").replace(['\n', '\r'], " "));
        for c in &channels {
            let _ = writeln!(css, "@keyframes {slug}-{class}-{} {{", c.suffix);
            for (i, k) in c.keys.iter().enumerate() {
                let timing = match k.ease {
                    Easing::Linear => String::new(),
                    e if i + 1 < c.keys.len() => format!(" animation-timing-function: {};", e.name()),
                    _ => String::new(),
                };
                let _ = writeln!(css, "  {}% {{ {}: {};{timing} }}", dec(k.t / duration * 100.0, 4), c.property, css_value(c.property, &k.value));
            }
            css.push_str("}\n");
        }
        let names: Vec<String> = channels.iter().map(|c| format!("{slug}-{class}-{}", c.suffix)).collect();
        let _ = writeln!(css, ".{class} {{\n  animation-name: {};", names.join(", "));
        let _ = writeln!(css, "  animation-duration: {}ms;\n  animation-timing-function: linear;", clip.duration);
        let _ = writeln!(css, "  animation-iteration-count: {};\n  animation-fill-mode: both;", if clip.looping { "infinite" } else { "1" });
        if channels.iter().any(|c| c.suffix == "rotate") {
            // The X and Y of a rotated layer are where its top left corner is.
            css.push_str("  transform-origin: 0 0;\n");
        }
        css.push_str("}\n");
        count += 1;
    }
    if count == 0 {
        return Err(bad(CMD, format!("clip \"{}\" changes nothing CSS can show: {}", clip.name, warnings.join("; "))));
    }
    Ok((css, count))
}

/// CSS animates only the layers that have tracks: say which others the clip moves or resizes.
fn others_move(doc: &Document, frames: &mut Frames, tracks: &[MotionTrack], layers: &[NodeId], warnings: &mut Vec<String>) -> Result<()> {
    let duration = frames.doc.motion_clip(frames.clip).map_or(1.0, |c| f64::from(c.duration.max(1)));
    let start = frames.at(0.0)?;
    let mut others = BTreeSet::new();
    for t in check_times(tracks, duration) {
        for (id, l) in frames.at(t)?.iter() {
            // A layer inside an animated one moves with it.
            let carried = doc.ancestors(*id).iter().any(|a| layers.contains(a));
            if !layers.contains(id) && !carried && start.get(id).is_some_and(|s| !s.same(l)) {
                others.insert(*id);
            }
        }
    }
    if !others.is_empty() {
        let names: Vec<String> = others.iter().take(5).map(|id| name_of(doc, *id)).collect();
        warnings.push(format!(
            "{} other layers move or resize with the clip through auto layout or constraints ({}): only the layers with tracks are written",
            others.len(),
            names.join(", ")
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- SVG

/// The values of `keys` as SMIL takes them: `values`, `keyTimes`, the curves and the repeat.
fn smil_attrs(keys: &[Key], duration: f64, looping: bool, value: &dyn Fn(&Sample) -> String) -> String {
    let step = STEP_MS.max(duration / MAX_SAMPLES);
    // Values of different shapes can't be mixed: the whole animation jumps between samples.
    let discrete = keys.first().is_some_and(|f| keys.iter().any(|k| !k.value.matches(&f.value)));
    let mut out: Vec<(f64, Sample, Option<[f64; 4]>)> = Vec::new();
    if let Some(first) = keys.first() {
        out.push((first.t, first.value.clone(), None));
    }
    for w in keys.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let len = b.t - a.t;
        let moves = a.value != b.value && a.value.matches(&b.value);
        let spline = match a.ease {
            Easing::EaseIn => Some([0.42, 0.0, 1.0, 1.0]),
            Easing::EaseOut => Some([0.0, 0.0, 0.58, 1.0]),
            Easing::EaseInOut => Some([0.42, 0.0, 0.58, 1.0]),
            // SMIL has no overshoot.
            Easing::CubicBezier { x1, y1, x2, y2 } => [y1, y2].iter().all(|y| (0.0..=1.0).contains(y)).then_some([x1, y1, x2, y2]),
            _ => None,
        };
        if !moves {
            out.push((b.t, b.value.clone(), None));
        } else if discrete {
            let n = (len / step).ceil().max(1.0) as usize;
            for i in 1..=n {
                let u = i as f64 / n as f64;
                out.push((a.t + len * u, a.value.lerp(&b.value, a.ease.apply(u)), None));
            }
        } else if let Easing::Step { steps, jump_start } = a.ease {
            // Each step holds a value, then jumps: two keys at one time.
            let n = f64::from(steps.max(1));
            for i in 0..steps.max(1) {
                let v = a.value.lerp(&b.value, f64::from(i + u32::from(jump_start)) / n);
                out.push((a.t + len * f64::from(i) / n, v.clone(), None));
                out.push((a.t + len * f64::from(i + 1) / n, v, None));
            }
            out.push((b.t, b.value.clone(), None));
        } else if let Some(s) = spline {
            out.push((b.t, b.value.clone(), Some(s)));
        } else if a.ease != Easing::Linear {
            for i in 1..=30 {
                let u = f64::from(i) / 30.0;
                out.push((a.t + len * u, a.value.lerp(&b.value, a.ease.apply(u)), None));
            }
        } else {
            out.push((b.t, b.value.clone(), None));
        }
    }
    out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let values: Vec<String> = out.iter().map(|k| value(&k.1)).collect();
    let times: Vec<String> = out.iter().map(|k| dec(k.0 / duration, 6)).collect();
    let mut s = format!(" values=\"{}\" keyTimes=\"{}\"", values.join(";"), times.join(";"));
    if discrete {
        s.push_str(" calcMode=\"discrete\"");
    } else if out.iter().any(|k| k.2.is_some()) {
        let splines: Vec<String> = out.iter().skip(1).map(|k| k.2.unwrap_or([0.0, 0.0, 1.0, 1.0]).map(|v| dec(v, 4)).join(" ")).collect();
        let _ = write!(s, " calcMode=\"spline\" keySplines=\"{}\"", splines.join(";"));
    }
    s + &smil_end(duration, looping)
}

fn smil_end(duration: f64, looping: bool) -> String {
    let end = if looping { "repeatCount=\"indefinite\"" } else { "fill=\"freeze\"" };
    format!(" dur=\"{}ms\" {end}", dec(duration, 3))
}

/// The properties that change how a layer's shapes are drawn.
const SHAPE_PROPS: [MotionProp; 5] = [MotionProp::Width, MotionProp::Height, MotionProp::CornerRadius, MotionProp::Fill, MotionProp::FontSize];

/// The drawing's shapes at a time: `d`, `fill` and `fill-opacity` by layer and index.
type Shapes = BTreeMap<(NodeId, usize), [Option<String>; 3]>;

/// The tracks of `id` for these properties.
fn own(tracks: &[MotionTrack], id: NodeId, props: &[MotionProp]) -> Vec<MotionTrack> {
    tracks.iter().filter(|t| t.node == id && t.prop().is_some_and(|p| props.contains(&p))).cloned().collect()
}

/// The keys of a layer's own tracks for these properties; a layer something else drives takes
/// every track's.
fn drivers(tracks: &[MotionTrack], id: NodeId, props: &[MotionProp]) -> Vec<MotionTrack> {
    let own = own(tracks, id, props);
    if own.is_empty() { tracks.to_vec() } else { own }
}

/// The layers that move and those that fade at any of `checks`, and whether any changes size.
fn differences(frames: &mut Frames, checks: &[f64]) -> Result<(BTreeSet<NodeId>, BTreeSet<NodeId>, bool)> {
    let start = frames.at(0.0)?;
    let (mut moved, mut faded, mut resized) = (BTreeSet::new(), BTreeSet::new(), false);
    for &t in checks {
        for (id, l) in frames.at(t)?.iter() {
            let Some(s) = start.get(id) else { continue };
            if s.world.as_coeffs().iter().zip(l.world.as_coeffs()).any(|(a, b)| (a - b).abs() > 1e-3) {
                moved.insert(*id);
            }
            if (s.opacity - l.opacity).abs() > 1e-4 {
                faded.insert(*id);
            }
            resized |= (s.size.0 - l.size.0).abs() > 1e-3 || (s.size.1 - l.size.1).abs() > 1e-3;
        }
    }
    Ok((moved, faded, resized))
}

/// A layer that moves in the drawing.
struct Mover {
    id: NodeId,
    /// The nearest layer around it that moves too.
    around: Option<NodeId>,
    /// Its centre as the clip starts, in the drawing.
    pivot: Point,
    /// The drawing's place on the page.
    origin: Affine,
    /// -1 when its parent mirrors it, which turns a rotation around.
    sense: f64,
}

impl Mover {
    /// How `of` has changed at `t`, in the drawing.
    fn change(&self, frames: &mut Frames, t: f64, of: NodeId) -> Result<Affine> {
        let (now, was) = (frames.look(t, of)?, frames.look(0.0, of)?);
        if was.world.determinant().abs() < 1e-12 {
            return Ok(Affine::IDENTITY);
        }
        Ok(self.origin * now.world * was.world.inverse() * self.origin.inverse())
    }

    /// The `<animateTransform>`s of its group; empty when it only moves with the layer around it.
    fn markup(&self, frames: &mut Frames, tracks: &[MotionTrack], duration: f64, looping: bool) -> Result<String> {
        let (id, pivot) = (self.id, self.pivot);
        let driving = drivers(tracks, id, &[MotionProp::X, MotionProp::Y, MotionProp::Width, MotionProp::Height, MotionProp::Rotation]);
        let moves = plan(&key_times(driving.iter(), duration), &driving, 0.05, duration, &mut |t| {
            let mut d = self.change(frames, t, id)?;
            if let Some(a) = self.around {
                d = self.change(frames, t, a)?.inverse() * d;
            }
            let v = d * pivot - pivot;
            Ok(Sample::of(vec![v.x, v.y]))
        })?;
        let turn = own(tracks, id, &[MotionProp::Rotation]);
        let at_start = turned(turn.first(), 0.0, 0.0);
        let turns = match turn.first() {
            Some(_) => plan(&key_times(turn.iter(), duration), &turn, 0.01, duration, &mut |t| {
                Ok(Sample::of(vec![-turned(turn.first(), t, at_start) * self.sense]))
            })?,
            None => Vec::new(),
        };
        let xy = |dx: f64, dy: f64| format!("{} {}", dec(dx, 3), dec(dy, 3));
        let element = |kind: &str, sum: &str, attrs: String| format!("<animateTransform attributeName=\"transform\" type=\"{kind}\"{sum}{attrs}/>");
        let mut markup = String::new();
        if leaves(&turns, &Sample::of(vec![0.0]), 0.01) {
            // Turning about the layer's centre, wherever the clip takes that.
            let about = |s: &Sample| xy(pivot.x + s.nums.first().copied().unwrap_or(0.0), pivot.y + s.nums.get(1).copied().unwrap_or(0.0));
            markup.push_str(&element("translate", "", smil_attrs(&moves, duration, looping, &about)));
            let angle = |s: &Sample| dec(s.nums.first().copied().unwrap_or(0.0), 4);
            markup.push_str(&element("rotate", " additive=\"sum\"", smil_attrs(&turns, duration, looping, &angle)));
            let back = xy(-pivot.x, -pivot.y);
            let still = format!(" from=\"{back}\" to=\"{back}\"{}", smil_end(duration, looping));
            markup.push_str(&element("translate", " additive=\"sum\"", still));
        } else if leaves(&moves, &Sample::of(vec![0.0, 0.0]), 0.05) {
            let by = |s: &Sample| xy(s.nums.first().copied().unwrap_or(0.0), s.nums.get(1).copied().unwrap_or(0.0));
            markup.push_str(&element("translate", "", smil_attrs(&moves, duration, looping, &by)));
        }
        Ok(markup)
    }
}

/// The shapes of the drawing at times of the clip.
struct DrawnShapes<'a> {
    cache: HashMap<u64, Rc<Shapes>>,
    draw: &'a dyn Fn(Document) -> Result<Vec<reissbrett_svg::Shape>>,
}

impl DrawnShapes<'_> {
    fn at(&mut self, frames: &Frames, t: f64) -> Result<Rc<Shapes>> {
        if let Some(s) = self.cache.get(&t.to_bits()) {
            return Ok(s.clone());
        }
        let shapes: Rc<Shapes> = Rc::new(
            (self.draw)(frames.document(t)?)?
                .into_iter()
                .map(|s| {
                    // No `fill-opacity` attribute is full opacity.
                    let fill_opacity = s.fill.is_some().then(|| s.fill_opacity.unwrap_or_else(|| "1".into()));
                    ((s.layer, s.index), [Some(s.d), s.fill, fill_opacity])
                })
                .collect(),
        );
        self.cache.insert(t.to_bits(), shapes.clone());
        Ok(shapes)
    }

    /// The `<animate>` of every shape attribute that changes over the clip.
    fn animations(
        &mut self,
        frames: &Frames,
        clip: &MotionClip,
        tracks: &[MotionTrack],
        checks: &[f64],
        warnings: &mut Vec<String>,
    ) -> Result<Vec<((NodeId, usize), String)>> {
        let duration = f64::from(clip.duration.max(1));
        let first = self.at(frames, 0.0)?;
        let count = |s: &Shapes, id: NodeId| s.range((id, 0)..=(id, usize::MAX)).count();
        let mut changing: BTreeSet<((NodeId, usize), usize)> = BTreeSet::new();
        let mut uneven = BTreeSet::new();
        for &t in checks {
            let now = self.at(frames, t)?;
            for (&key, attrs) in first.iter() {
                if count(&now, key.0) != count(&first, key.0) {
                    uneven.insert(key.0);
                } else if let Some(other) = now.get(&key) {
                    changing.extend((0..3).filter(|&i| attrs[i] != other[i]).map(|i| (key, i)));
                }
            }
        }
        for &id in &uneven {
            warnings.push(format!(
                "{}: its drawing changes its number of shapes over the clip, so its shape stays as at the start",
                name_of(&frames.doc, id)
            ));
        }
        let mut out = Vec::new();
        for &(key, attr) in changing.iter().filter(|(key, _)| !uneven.contains(&key.0)) {
            let name = ["d", "fill", "fill-opacity"][attr];
            let driving = drivers(tracks, key.0, &SHAPE_PROPS);
            let rest = first.get(&key).and_then(|a| a[attr].clone()).unwrap_or_default();
            // Half a pixel in outlines, as text layout snaps its baseline: held tighter, a font size
            // track would be written out frame by frame. Colours are whole numbers in the file.
            let tol = [0.5, 1.01, 0.002][attr];
            let keys = plan(&key_times(driving.iter(), duration), &driving, tol, duration, &mut |t| {
                let now = self.at(frames, t)?;
                Ok(Sample::parse(now.get(&key).and_then(|a| a[attr].as_deref()).unwrap_or(&rest)))
            })?;
            let attrs = smil_attrs(&keys, duration, clip.looping, &Sample::text);
            out.push((key, format!("<animate attributeName=\"{name}\"{attrs}/>")));
        }
        Ok(out)
    }
}

/// What the shape tracks of the layers drawn could not do.
fn shape_warnings(
    doc: &Document,
    start_doc: &Document,
    nodes: &[NodeId],
    tracks: &[MotionTrack],
    motion: &reissbrett_svg::Motion,
    warnings: &mut Vec<String>,
) {
    for t in tracks.iter().filter(|t| nodes.contains(&t.node)) {
        let Some(prop) = t.prop().filter(|p| SHAPE_PROPS.contains(p)) else { continue };
        let changes = t.keyframes.iter().any(|k| Some(k.value) != base_value(doc, t.node, prop));
        if changes && !motion.shapes.keys().any(|k| k.0 == t.node) {
            warnings.push(format!(
                "{}: its {} isn't animated in this SVG (it is drawn as an image or as live text, or something else decides it)",
                name_of(doc, t.node),
                t.property
            ));
        }
    }
    for &id in nodes {
        let Some(n) = start_doc.node(id) else { continue };
        if !motion.shapes.iter().any(|(k, m)| k.0 == id && m.contains("\"d\"")) {
            continue;
        }
        if n.fills.iter().any(|p| p.visible && p.solid_color().is_none()) {
            warnings.push(format!("{}: its gradient or image fill keeps the size it has at the start", n.name));
        }
        if n.effects.iter().any(|e| e.visible && matches!(&e.kind, EffectKind::DropShadow(s) if s.spread != 0.0)) {
            warnings.push(format!("{}: its spread shadow keeps the size it has at the start", n.name));
        }
    }
}

fn to_svg(
    doc: &Document,
    clip: &MotionClip,
    tracks: &[MotionTrack],
    ids: &[NodeId],
    setting: &ExportSetting,
    warnings: &mut Vec<String>,
) -> Result<(String, usize)> {
    let duration = f64::from(clip.duration.max(1));
    let nothing = || EngineError::Disabled(CMD.into(), "nothing to export".into());
    if ids.is_empty() {
        return Err(nothing());
    }
    let mut frames = Frames::new(doc, clip.id);
    let start_doc = frames.document(0.0)?;
    let drawn = drawn_layers(&start_doc, ids, setting);
    reissbrett_render::check_export_depth(doc, &drawn).map_err(|e| EngineError::Other(e.to_string()))?;
    // Visible layers, parents before their children.
    let mut nodes = Vec::new();
    let mut stack: Vec<NodeId> = drawn.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        if let Some(n) = start_doc.node(id).filter(|n| n.visible) {
            nodes.push(id);
            stack.extend(n.children.iter().rev());
        }
    }
    let visible: BTreeSet<NodeId> = nodes.iter().copied().collect();
    for &l in &animated(tracks) {
        if !visible.contains(&l) {
            warnings.push(format!("{}: it is hidden, so its animation is left out", name_of(doc, l)));
        }
    }
    frames.nodes = nodes.clone();
    let checks = check_times(tracks, duration);

    // The picture is large enough for every time looked at.
    let mut area: Option<Rect> = None;
    for &t in &checks {
        if let Some(a) = export_area(&frames.document(t)?, ids, setting) {
            area = Some(area.map_or(a, |b| b.union(a)));
        }
    }
    let area = area.ok_or_else(nothing)?;
    let origin = Affine::translate((-area.x0, -area.y0));
    let start = frames.at(0.0)?;
    let (mut moved, mut faded, resized) = differences(&mut frames, &checks)?;
    for &id in &nodes {
        let mask = start_doc.node(id).is_some_and(|n| n.is_mask);
        if mask && (moved.remove(&id) | faded.remove(&id)) {
            warnings.push(format!("{}: it is a mask, so its movement and opacity are left out", name_of(doc, id)));
        }
    }

    let mut motion = reissbrett_svg::Motion::default();
    let mut animated_layers = BTreeSet::new();
    for &id in &nodes {
        let first = start.get(&id).ok_or(EngineError::NoNode(id))?.clone();
        let mut markup = String::new();
        let mut opacity = None;
        if faded.contains(&id) {
            let driving = drivers(tracks, id, &[MotionProp::Opacity]);
            let keys =
                plan(&key_times(driving.iter(), duration), &driving, 0.002, duration, &mut |t| Ok(Sample::of(vec![frames.look(t, id)?.opacity])))?;
            let attrs = smil_attrs(&keys, duration, clip.looping, &|s| dec(s.nums.first().copied().unwrap_or(1.0), 4));
            let _ = write!(markup, "<animate attributeName=\"opacity\"{attrs}/>");
            // Always on the group, which carries the opacity instead of the layer.
            opacity = Some(first.opacity);
        }
        if moved.contains(&id) {
            let pivot = origin * first.world * Point::new(first.size.0 / 2.0, first.size.1 / 2.0);
            // What this layer does beyond the nearest layer around it that moves too.
            let around = start_doc.ancestors(id).into_iter().find(|a| moved.contains(a));
            let parent = start_doc.node(id).and_then(|n| n.parent).map_or(Affine::IDENTITY, |p| start_doc.world_transform(p));
            let layer = Mover { id, around, pivot, origin, sense: parent.determinant().signum() };
            markup.push_str(&layer.markup(&mut frames, tracks, duration, clip.looping)?);
        }
        if !markup.is_empty() {
            motion.groups.insert(id, (opacity.filter(|o| *o < 0.999), markup));
            animated_layers.insert(id);
        }
    }

    // The drawing as the clip starts; a faded layer's opacity is on its group.
    let opaque = |mut d: Document| {
        for id in &faded {
            if let Some(n) = d.node_mut(*id) {
                n.opacity = 1.0;
            }
        }
        d
    };
    let opts = reissbrett_svg::SvgOptions {
        include_ids: setting.svg_id_attribute,
        outline_text: setting.svg_outline_text,
        simplify_stroke: setting.svg_simplify_stroke,
        bounds: Some(area),
    };
    let write = |d: &Document, m: &reissbrett_svg::Motion| {
        reissbrett_svg::try_export_svg_motion(d, &drawn, &opts, m).map_err(|e| EngineError::Other(e.to_string()))
    };

    // Shapes that change: read from the drawing at each time.
    if resized || tracks.iter().any(|t| t.prop().is_some_and(|p| SHAPE_PROPS.contains(&p))) {
        let mut shapes = DrawnShapes { cache: HashMap::new(), draw: &|d| Ok(write(&opaque(d), &reissbrett_svg::Motion::default())?.1) };
        for (key, markup) in shapes.animations(&frames, clip, tracks, &checks, warnings)? {
            motion.shapes.entry(key).or_default().push_str(&markup);
            animated_layers.insert(key.0);
        }
    }
    shape_warnings(doc, &start_doc, &nodes, tracks, &motion, warnings);
    if animated_layers.is_empty() {
        let why = if warnings.is_empty() { "the tracks hold the layers' own values".to_string() } else { warnings.join("; ") };
        return Err(bad(CMD, format!("clip \"{}\" changes nothing in this drawing: {why}", clip.name)));
    }
    let (svg, _) = write(&opaque(start_doc.clone()), &motion)?;
    Ok((svg, animated_layers.len()))
}
