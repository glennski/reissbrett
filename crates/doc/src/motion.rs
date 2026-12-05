//! Motion: clips of keyframed properties that animate layers over time.
//!
//! A [`MotionClip`] has a duration (milliseconds) and tracks. A [`MotionTrack`] animates one property of one
//! layer ([`MotionProp`]) between [`Keyframe`]s: a time, a value and the [`Easing`] of the segment
//! that starts there. Motion is a read-only overlay: evaluating a clip at a time yields the values
//! a layer shows at that time ([`MotionClip::evaluate`]) and never writes them into the layer, whose own
//! properties stay the editable base (the engine builds "the document as of time t" from them).
//!
//! The clips are stored in the file as a versioned block (`{"version": 1, "clips": [...]}`), like the
//! context entries. A track whose layer was deleted stays in the clip, inert and reported as
//! orphaned, so undoing the delete brings the animation back ([`MotionTrackState`]).

use reissbrett_color::Color;
use reissbrett_geom::Easing;
use reissbrett_geom::ease::lerp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use crate::{Document, NodeId};

/// The version of the `motion` block in `document.json`: `{"version": 1, "clips": [...]}`. A reader
/// reads the clips and tracks it understands of a newer block (see [`read_clips`]).
pub const MOTION_VERSION: u32 = 1;

/// Most clips one document keeps.
pub const MAX_MOTION_CLIPS: usize = 64;
/// Most tracks one clip keeps.
pub const MAX_MOTION_TRACKS: usize = 512;
/// Most keyframes one track keeps.
pub const MAX_MOTION_KEYFRAMES: usize = 1000;
/// Longest clip name, in characters.
pub const MAX_MOTION_NAME: usize = 200;
/// Longest clip, in milliseconds (one hour).
pub const MAX_MOTION_MS: u32 = 3_600_000;
/// The duration of a new clip, in milliseconds.
pub const DEFAULT_MOTION_MS: u32 = 1000;

/// A property a track can animate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MotionProp {
    /// Left edge, in the frame the layer is in (like the X field).
    X,
    /// Top edge, in the frame the layer is in (like the Y field).
    Y,
    Width,
    Height,
    /// Degrees, turning about the layer's centre.
    Rotation,
    /// `0..=1`.
    Opacity,
    /// One radius for all four corners.
    CornerRadius,
    /// The colour of the first solid fill.
    Fill,
    /// The size of the text's characters (all of them).
    FontSize,
}

impl MotionProp {
    pub const ALL: [MotionProp; 9] = [
        MotionProp::X,
        MotionProp::Y,
        MotionProp::Width,
        MotionProp::Height,
        MotionProp::Rotation,
        MotionProp::Opacity,
        MotionProp::CornerRadius,
        MotionProp::Fill,
        MotionProp::FontSize,
    ];

    /// The name the property goes by in files and commands.
    pub fn path(self) -> &'static str {
        match self {
            MotionProp::X => "x",
            MotionProp::Y => "y",
            MotionProp::Width => "width",
            MotionProp::Height => "height",
            MotionProp::Rotation => "rotation",
            MotionProp::Opacity => "opacity",
            MotionProp::CornerRadius => "cornerRadius",
            MotionProp::Fill => "fill",
            MotionProp::FontSize => "fontSize",
        }
    }

    /// The property named `path` (case-insensitive; `w`, `h`, `radius` and `size` are short names).
    pub fn from_path(path: &str) -> Option<MotionProp> {
        let p = path.trim();
        Self::ALL.into_iter().find(|m| m.path().eq_ignore_ascii_case(p)).or_else(|| match p.to_ascii_lowercase().as_str() {
            "w" => Some(MotionProp::Width),
            "h" => Some(MotionProp::Height),
            "radius" => Some(MotionProp::CornerRadius),
            "size" => Some(MotionProp::FontSize),
            _ => None,
        })
    }

    /// Whether the values of this property are colours (the others are numbers).
    pub fn is_color(self) -> bool {
        self == MotionProp::Fill
    }

    /// A number brought into what the property allows (opacity `0..=1`, sizes and radii not
    /// negative, the font size `1..=5000`); NaN reads as 0.
    pub fn clamp(self, v: f64) -> f64 {
        let v = if v.is_finite() { v } else { 0.0 };
        match self {
            MotionProp::Opacity => v.clamp(0.0, 1.0),
            MotionProp::Width | MotionProp::Height | MotionProp::CornerRadius => v.max(0.0),
            MotionProp::FontSize => v.clamp(1.0, 5000.0),
            MotionProp::X | MotionProp::Y | MotionProp::Rotation | MotionProp::Fill => v,
        }
    }
}

/// The value of a property at a keyframe: a number, or (for the fill) a colour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MotionValue {
    Number(f64),
    Color(Color),
}

impl MotionValue {
    pub fn number(&self) -> Option<f64> {
        match self {
            MotionValue::Number(n) => Some(*n),
            MotionValue::Color(_) => None,
        }
    }

    pub fn color(&self) -> Option<Color> {
        match self {
            MotionValue::Color(c) => Some(*c),
            MotionValue::Number(_) => None,
        }
    }

    /// Whether this value is one `prop` takes (a colour for the fill, a finite number otherwise).
    pub fn fits(&self, prop: MotionProp) -> bool {
        match self {
            MotionValue::Number(n) => !prop.is_color() && n.is_finite(),
            MotionValue::Color(_) => prop.is_color(),
        }
    }

    /// The value a fraction `t` of the way to `other`: numbers on a line, colours in OKLab. Values of
    /// two kinds don't mix: this one is held.
    pub fn mix(&self, other: &MotionValue, t: f64) -> MotionValue {
        match (self, other) {
            (MotionValue::Number(a), MotionValue::Number(b)) => MotionValue::Number(lerp(*a, *b, t)),
            (MotionValue::Color(a), MotionValue::Color(b)) => MotionValue::Color(a.lerp_oklab(*b, t as f32)),
            _ => *self,
        }
    }
}

/// One keyframe: the value at `time` and the easing of the segment that starts here.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Milliseconds from the start of the clip.
    pub time: u32,
    pub value: MotionValue,
    /// How the progress to the next keyframe is shaped (unused on the last keyframe).
    #[serde(default, skip_serializing_if = "is_linear")]
    pub easing: Easing,
}

fn is_linear(e: &Easing) -> bool {
    *e == Easing::Linear
}

/// What a track is doing now, given the layer it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionTrackState {
    /// The layer exists and the property applies to it.
    Live,
    /// The layer is gone (or is a page): the track is kept but inert.
    Orphaned,
    /// The property is one this build doesn't know (a newer file): kept as it is, inert.
    Unsupported,
    /// The layer exists but the property doesn't apply to it (a font size on a rectangle, a fill
    /// colour on a layer without a solid fill).
    Inapplicable,
}

impl MotionTrackState {
    pub fn id(self) -> &'static str {
        match self {
            MotionTrackState::Live => "live",
            MotionTrackState::Orphaned => "orphaned",
            MotionTrackState::Unsupported => "unsupported",
            MotionTrackState::Inapplicable => "inapplicable",
        }
    }
}

/// The animation of one property of one layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionTrack {
    /// The animated layer.
    pub node: NodeId,
    /// A [`MotionProp`] by its [`path`](MotionProp::path); kept as text so a property of a newer
    /// build survives opening and saving here.
    pub property: String,
    /// In time order, one per time.
    pub keyframes: Vec<Keyframe>,
}

impl MotionTrack {
    pub fn new(node: NodeId, prop: MotionProp) -> Self {
        Self { node, property: prop.path().to_string(), keyframes: Vec::new() }
    }

    /// The property, `None` when this build doesn't know it.
    pub fn prop(&self) -> Option<MotionProp> {
        MotionProp::from_path(&self.property)
    }

    pub fn key_at(&self, time: u32) -> Option<&Keyframe> {
        self.keyframes.iter().find(|k| k.time == time)
    }

    /// Put a keyframe at `time` (replacing the one there, keeping the order). `easing` `None` keeps the
    /// easing of the keyframe it replaces, else linear. Returns whether anything changed.
    pub fn set_key(&mut self, time: u32, value: MotionValue, easing: Option<Easing>) -> bool {
        match self.keyframes.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => {
                let easing = easing.unwrap_or(self.keyframes[i].easing);
                let new = Keyframe { time, value, easing };
                let changed = self.keyframes[i] != new;
                self.keyframes[i] = new;
                changed
            }
            Err(i) => {
                self.keyframes.insert(i, Keyframe { time, value, easing: easing.unwrap_or_default() });
                true
            }
        }
    }

    /// Remove the keyframe at `time`; whether there was one.
    pub fn remove_key(&mut self, time: u32) -> bool {
        match self.keyframes.binary_search_by_key(&time, |k| k.time) {
            Ok(i) => {
                self.keyframes.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// Move the keyframe at `from` to `to`; a keyframe already at `to` is replaced. `false` when
    /// there is none at `from` (or `from == to`).
    pub fn move_key(&mut self, from: u32, to: u32) -> bool {
        if from == to {
            return false;
        }
        let Ok(i) = self.keyframes.binary_search_by_key(&from, |k| k.time) else { return false };
        let mut k = self.keyframes.remove(i);
        k.time = to;
        match self.keyframes.binary_search_by_key(&to, |x| x.time) {
            Ok(j) => self.keyframes[j] = k,
            Err(j) => self.keyframes.insert(j, k),
        }
        true
    }

    /// The value at `t` ms: the first keyframe's before it, the last one's after it, in between the
    /// eased mix of the two keyframes around `t`. `None` for a track without keyframes.
    pub fn sample(&self, t: f64) -> Option<MotionValue> {
        let first = self.keyframes.first()?;
        let last = self.keyframes.last()?;
        if t.is_nan() || t <= f64::from(first.time) {
            return Some(first.value);
        }
        if t >= f64::from(last.time) {
            return Some(last.value);
        }
        // `first.time < t < last.time`: the segment is the last keyframe at or before `t`.
        let i = self.keyframes.partition_point(|k| f64::from(k.time) <= t).saturating_sub(1);
        let (a, b) = (self.keyframes.get(i)?, self.keyframes.get(i + 1)?);
        let span = f64::from(b.time) - f64::from(a.time);
        let progress = if span > 0.0 { (t - f64::from(a.time)) / span } else { 1.0 };
        Some(a.value.mix(&b.value, a.easing.apply(progress)))
    }
}

/// One track's value at a time (see [`MotionClip::evaluate`]).
#[derive(Clone, Debug, PartialEq)]
pub struct MotionSample {
    pub node: NodeId,
    pub property: String,
    pub value: MotionValue,
}

/// A named animation: tracks over a duration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionClip {
    /// Stable for the life of the clip: renaming and editing keep it.
    pub id: u64,
    pub name: String,
    /// Milliseconds, `1..=`[`MAX_MOTION_MS`].
    pub duration: u32,
    /// Starts over when it ends (for a preview and a still taken past the end).
    #[serde(default, rename = "loop", skip_serializing_if = "std::ops::Not::not")]
    pub looping: bool,
    #[serde(default)]
    pub tracks: Vec<MotionTrack>,
}

impl MotionClip {
    pub fn new(id: u64, name: impl Into<String>, duration: u32) -> Self {
        Self { id, name: name.into(), duration: duration.clamp(1, MAX_MOTION_MS), looping: false, tracks: Vec::new() }
    }

    pub fn track(&self, node: NodeId, prop: &str) -> Option<&MotionTrack> {
        self.tracks.iter().find(|t| t.node == node && t.property == prop)
    }

    pub fn track_mut(&mut self, node: NodeId, prop: &str) -> Option<&mut MotionTrack> {
        self.tracks.iter_mut().find(|t| t.node == node && t.property == prop)
    }

    /// The time of the last keyframe of any track (0 without keyframes).
    pub fn last_key(&self) -> u32 {
        self.tracks.iter().filter_map(|t| t.keyframes.last()).map(|k| k.time).max().unwrap_or(0)
    }

    /// The time within the clip that `t` ms stands for: wrapped when it loops, else held at the
    /// start and the end. NaN reads as the start.
    pub fn local_time(&self, t: f64) -> f64 {
        let d = f64::from(self.duration.max(1));
        if !t.is_finite() {
            return 0.0;
        }
        if self.looping { t.rem_euclid(d) } else { t.clamp(0.0, d) }
    }

    /// Every track's value at `t` ms (tracks without keyframes give none).
    pub fn evaluate(&self, t: f64) -> Vec<MotionSample> {
        let t = self.local_time(t);
        self.tracks.iter().filter_map(|tr| Some(MotionSample { node: tr.node, property: tr.property.clone(), value: tr.sample(t)? })).collect()
    }
}

impl Document {
    pub fn motion_clip(&self, id: u64) -> Option<&MotionClip> {
        self.motion.iter().find(|c| c.id == id)
    }

    pub fn motion_clip_mut(&mut self, id: u64) -> Option<&mut MotionClip> {
        self.motion.iter_mut().find(|c| c.id == id)
    }

    /// The clip named `name` (exactly, else ignoring case), for commands that take either.
    pub fn motion_clip_named(&self, name: &str) -> Option<&MotionClip> {
        self.motion.iter().find(|c| c.name == name).or_else(|| self.motion.iter().find(|c| c.name.eq_ignore_ascii_case(name)))
    }

    /// The next free clip id outside a live session (one above the highest).
    pub fn next_motion_id(&self) -> u64 {
        self.motion.iter().map(|c| c.id).max().unwrap_or(0).saturating_add(1)
    }

    /// What `track` does in this document.
    pub fn motion_track_state(&self, track: &MotionTrack) -> MotionTrackState {
        let Some(n) = self.node(track.node).filter(|n| !n.is_page()) else { return MotionTrackState::Orphaned };
        let Some(prop) = track.prop() else { return MotionTrackState::Unsupported };
        let applies = match prop {
            MotionProp::Fill => n.fills.iter().any(|p| p.solid_color().is_some()),
            MotionProp::FontSize => n.kind.text().is_some(),
            _ => true,
        };
        if applies { MotionTrackState::Live } else { MotionTrackState::Inapplicable }
    }

    /// How many tracks of all clips name a layer that is gone.
    pub fn motion_orphans(&self) -> usize {
        self.motion.iter().flat_map(|c| &c.tracks).filter(|t| self.motion_track_state(t) == MotionTrackState::Orphaned).count()
    }

    /// Remove the tracks whose layer is gone; how many went.
    pub fn prune_motion_orphans(&mut self) -> usize {
        let gone: Vec<(usize, NodeId, String)> = self
            .motion
            .iter()
            .enumerate()
            .flat_map(|(i, c)| {
                c.tracks.iter().filter(|t| self.motion_track_state(t) == MotionTrackState::Orphaned).map(move |t| (i, t.node, t.property.clone()))
            })
            .collect();
        for (i, node, prop) in &gone {
            if let Some(c) = self.motion.get_mut(*i) {
                c.tracks.retain(|t| !(t.node == *node && t.property == *prop));
            }
        }
        gone.len()
    }

    /// What a copy in a format without motion drops, for the export warnings (`None`: the document
    /// has none).
    pub fn motion_loss_note(&self) -> Option<String> {
        let n = self.motion.len();
        (n > 0).then(|| {
            if n == 1 {
                "1 motion clip (keyframe animation) was left out; the file holds the layers as they are at rest".to_string()
            } else {
                format!("{n} motion clips (keyframe animation) were left out; the file holds the layers as they are at rest")
            }
        })
    }

    /// A copy of the document without its motion clips (for a file or export that has none).
    pub fn without_motion(&self) -> Document {
        let mut d = self.clone();
        d.motion.clear();
        d
    }

    /// Structural problems of the motion clips, for [`Document::validate`].
    pub(crate) fn motion_issues(&self) -> Vec<String> {
        let mut issues = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.motion {
            if !seen.insert(c.id) {
                issues.push(format!("motion clip {} is listed twice", c.id));
            }
            if c.duration == 0 || c.duration > MAX_MOTION_MS {
                issues.push(format!("motion clip {} has a duration outside 1..={MAX_MOTION_MS} ms", c.id));
            }
            if c.name.chars().count() > MAX_MOTION_NAME {
                issues.push(format!("motion clip {} has a name longer than {MAX_MOTION_NAME} characters", c.id));
            }
            if c.tracks.len() > MAX_MOTION_TRACKS {
                issues.push(format!("motion clip {} has more than {MAX_MOTION_TRACKS} tracks", c.id));
            }
            let mut tracks = std::collections::BTreeSet::new();
            for t in &c.tracks {
                if !tracks.insert((t.node, t.property.as_str())) {
                    issues.push(format!("motion clip {} animates {} of layer {} twice", c.id, t.property, t.node));
                }
                if t.keyframes.len() > MAX_MOTION_KEYFRAMES {
                    issues.push(format!("motion clip {}: {} of layer {} has more than {MAX_MOTION_KEYFRAMES} keyframes", c.id, t.property, t.node));
                }
                if t.keyframes.windows(2).any(|w| w[0].time >= w[1].time) {
                    issues.push(format!("motion clip {}: the keyframes of {} of layer {} are not in time order", c.id, t.property, t.node));
                }
            }
        }
        if self.motion.len() > MAX_MOTION_CLIPS {
            issues.push(format!("more than {MAX_MOTION_CLIPS} motion clips"));
        }
        issues
    }

    /// Repair what [`motion_issues`](Self::motion_issues) reports: repeats of an id, of a track or of a
    /// keyframe time are dropped (the first stays), keyframes are put in time order, durations and
    /// names are brought into range, lists beyond the limits are cut.
    pub(crate) fn repair_motion(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        self.motion.retain(|c| seen.insert(c.id));
        self.motion.truncate(MAX_MOTION_CLIPS);
        for c in &mut self.motion {
            c.duration = c.duration.clamp(1, MAX_MOTION_MS);
            if c.name.chars().count() > MAX_MOTION_NAME {
                c.name = c.name.chars().take(MAX_MOTION_NAME).collect();
            }
            let mut tracks = std::collections::BTreeSet::new();
            c.tracks.retain(|t| tracks.insert((t.node, t.property.clone())));
            c.tracks.truncate(MAX_MOTION_TRACKS);
            for t in &mut c.tracks {
                // Stable sort, then keep the first keyframe of a time.
                t.keyframes.sort_by_key(|k| k.time);
                t.keyframes.dedup_by_key(|k| k.time);
                t.keyframes.truncate(MAX_MOTION_KEYFRAMES);
                for k in &mut t.keyframes {
                    k.easing = k.easing.sanitized();
                }
            }
        }
    }
}

/// Write the clips as the versioned block (`document.json`, key `motion`).
pub(crate) fn write_clips<S: Serializer>(clips: &[MotionClip], s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Block<'a> {
        version: u32,
        clips: &'a [MotionClip],
    }
    Block { version: MOTION_VERSION, clips }.serialize(s)
}

/// Read the `motion` key of a `document.json`, leniently: a bare list (no version) or a block, and of
/// each clip what is understood. A clip that can't be read at all is dropped; of a clip with some
/// tracks that can't be read, the others are kept.
pub(crate) fn read_clips<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MotionClip>, D::Error> {
    let v = Value::deserialize(d)?;
    let list = match v {
        Value::Array(a) => a,
        Value::Object(mut o) => match o.remove("clips") {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    Ok(list.into_iter().filter_map(clip_of).take(MAX_MOTION_CLIPS).collect())
}

/// One clip from its JSON: whole if it reads, else with the tracks that read.
fn clip_of(mut v: Value) -> Option<MotionClip> {
    if let Ok(c) = serde_json::from_value::<MotionClip>(v.clone()) {
        return Some(c);
    }
    let o = v.as_object_mut()?;
    let tracks = match o.insert("tracks".into(), json!([])) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    let mut clip: MotionClip = serde_json::from_value(v).ok()?;
    clip.tracks = tracks.into_iter().filter_map(|t| serde_json::from_value::<MotionTrack>(t).ok()).collect();
    Some(clip)
}
