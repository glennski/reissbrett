//! The motion timeline (RSB-120, redesigned in RSB-161): a dock at the bottom of the workspace that
//! lists the tracks of a motion clip, grouped by layer, with their keyframes on a time ruler, a
//! playhead to scrub and play, an inspector for the selected keyframe (time, value and the
//! transition into it) and the easing popover ([`crate::motion_easing`]).
//!
//! The panel only reads the clip and acts through the `motion.*` commands (every edit one undo step,
//! the same ids the CLI and MCP run). Playing and scrubbing show the document as of the playhead's
//! time on the canvas ([`MotionUi::preview_doc`], built by `motion.evaluate`'s own function): an
//! overlay of a copy, so the layers keep the editable values they hold themselves. Stopping, closing
//! the panel or switching files puts the canvas back on them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use egui::accesskit::Role;
use egui::{
    Align, Align2, Context, CornerRadius, Event, Frame, Id, Key, Layout, Margin, Modifiers, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    UiBuilder, pos2, vec2,
};
use reissbrett_doc::{Document, Keyframe, MotionClip, MotionProp, MotionTrack, MotionTrackState, MotionValue, NodeId};
use reissbrett_engine::cmd::motion as engine;
use reissbrett_geom::Easing;
use serde_json::{Value, json};

use crate::a11y;
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::motion_easing::{self, EasingUi, Preset, Target};
use crate::right::{menu_check, menu_item, menu_popup};
use crate::theme::{self, Tokens, regular, semibold};
use crate::widgets::{self, FieldEdit, Lead};
use crate::{FigApp, a11y::Region};

/// The dock's height (the design's reference: 320).
const DOCK_H: f32 = 320.0;
/// The gap between the floating dock and the window's edges.
const DOCK_GAP: f32 = 12.0;
/// The most the time axis zooms in: the whole clip over this many axis widths.
const ZOOM_MAX: f32 = 40.0;
/// What the dock keeps at the least, in a window too short for its full height.
const MIN_DOCK_H: f32 = 200.0;
/// The header: a 28 pt control with 8 pt above and below.
const HEADER_H: f32 = 44.0;
const RULER_H: f32 = 28.0;
/// A layer's header row and a property row.
const GROUP_H: f32 = 28.0;
const ROW_H: f32 = 32.0;
const FOOT_H: f32 = 32.0;
/// The names' column (the design's 224). Every time column starts at its right edge.
const LABEL_W: f32 = 224.0;
/// The inspector's column. It keeps its width whether or not a keyframe is selected, so selecting
/// one never moves the time axis under the pointer that is dragging a keyframe.
const INSPECTOR_W: f32 = 264.0;
/// A keyframe's frame (hit area): 28 by 28 with the diamond in its middle.
const KEY_FRAME: f32 = 28.0;
/// The time axis starts this far in from the ruler's ends, so the keyframes at 0 and at the end
/// stay whole.
const AXIS_INSET: f32 = 16.0;
/// The playhead's step with the arrow keys (milliseconds): fine, and with Shift.
pub const STEP_FINE: f64 = 10.0;
pub const STEP_COARSE: f64 = 100.0;

/// A keyframe: its track and time.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyRef {
    pub node: NodeId,
    pub property: String,
    pub time: u32,
}

/// A keyframe being dragged to another time.
#[derive(Clone, Debug)]
pub struct KeyDrag {
    pub key: KeyRef,
    pub to: u32,
}

/// What the preview shows: a copy of the document as of a time, for the document it was made from.
struct Cache {
    base: Arc<Document>,
    clip: u64,
    time_bits: u64,
    doc: Arc<Document>,
    /// Counts up for every copy made. The canvas keys its render jobs on the copy's address, and a
    /// freed address can come back for a copy with other content; this tells the copies apart.
    id: u64,
}

static NEXT_PREVIEW_ID: AtomicU64 = AtomicU64::new(1);

/// The timeline's state (in [`crate::UiState`]).
#[derive(Default)]
pub struct MotionUi {
    /// The panel is shown.
    pub open: bool,
    /// The clip it shows.
    pub clip: Option<u64>,
    /// The playhead, in milliseconds from the start of the clip.
    pub time: f64,
    pub playing: bool,
    /// The canvas shows the document as of the playhead (else the layers' own values).
    pub preview: bool,
    /// The keyframe the easing editor and the keyboard act on.
    pub selected: Option<KeyRef>,
    /// The track the playhead's Add keyframe button and key act on.
    pub active: Option<(NodeId, String)>,
    pub drag: Option<KeyDrag>,
    /// How far the time axis is zoomed in: 1 shows the whole clip (less is read as 1).
    pub zoom: f32,
    /// How far the zoomed axis is scrolled, in points from its start.
    pub pan: f32,
    /// The width of the room for the axis in the last frame (what the zoom is a multiple of).
    pub axis_width: f32,
    pub easing: EasingUi,
    /// The last move of the playhead came from the keyboard: the time display is read out as it
    /// changes (a live region), which during playback or with the pointer would only be noise.
    pub live: bool,
    /// Something in the panel has the keyboard.
    pub has_focus: bool,
    /// The panel's playhead takes the keyboard when it next draws (it was opened by a shortcut).
    pub focus_playhead: bool,
    /// A keyframe takes the keyboard when it next draws (it moved, or the arrows went to it).
    pub focus_key: Option<KeyRef>,
    doc_uid: Option<u64>,
    /// The clock (seconds) and the playhead (ms) when playback started.
    play: Option<(f64, f64)>,
    cache: Option<Cache>,
}

impl MotionUi {
    /// Act on `view.motion`'s request: `on` shows, hides (or, absent, toggles) the panel, `clip` picks
    /// the clip and `time` the playhead (which also turns the preview on).
    pub fn request(&mut self, data: &Value) {
        match data.get("on").and_then(Value::as_bool) {
            Some(on) => self.set_open(on),
            // The shortcut while the panel is open and the keyboard is elsewhere goes to it.
            None if self.open && !self.has_focus => self.focus_playhead = true,
            None => self.set_open(!self.open),
        }
        if let Some(c) = data.get("clip").and_then(Value::as_u64) {
            self.clip = Some(c);
            self.selected = None;
        }
        if let Some(t) = data.get("time").and_then(Value::as_f64).filter(|t| t.is_finite()) {
            self.time = t.max(0.0);
            self.preview = true;
            self.playing = false;
            self.play = None;
        }
    }

    fn set_open(&mut self, on: bool) {
        self.open = on;
        if on {
            self.focus_playhead = true;
        } else {
            self.stop();
        }
    }

    /// Playback and the preview end: the canvas shows the layers' own values.
    pub fn stop(&mut self) {
        self.playing = false;
        self.play = None;
        self.preview = false;
        self.cache = None;
        self.drag = None;
        self.has_focus = false;
        self.easing.close();
    }

    /// Follow the file: its clips are the ones this state names, and what it names must exist.
    fn sync(&mut self, uid: u64, doc: &Document) {
        match self.doc_uid {
            // The first file seen keeps what a request set before it.
            None => self.doc_uid = Some(uid),
            Some(seen) if seen != uid => {
                let open = self.open;
                *self = Self { open, doc_uid: Some(uid), ..Self::default() };
            }
            Some(_) => {}
        }
        if self.clip.is_none_or(|c| doc.motion_clip(c).is_none()) {
            self.clip = doc.motion.first().map(|c| c.id);
            self.selected = None;
            self.active = None;
        }
        let Some(clip) = self.clip.and_then(|c| doc.motion_clip(c)) else {
            self.stop();
            return;
        };
        self.time = self.time.clamp(0.0, f64::from(clip.duration));
        if let Some(k) = &self.selected
            && !clip.track(k.node, &k.property).is_some_and(|t| t.key_at(k.time).is_some())
        {
            self.selected = None;
        }
        if let Some((node, prop)) = &self.active
            && clip.track(*node, prop).is_none()
        {
            self.active = None;
        }
        // The easing popover edits a segment of this clip: it goes when the segment does.
        let stale = self.easing.open.as_ref().is_some_and(|e| {
            e.target.clip != clip.id
                || !clip
                    .track(e.target.node, &e.target.property)
                    .is_some_and(|t| t.key_at(e.target.time).is_some() && t.key_at(e.target.to).is_some())
        });
        if stale {
            self.easing.close();
        }
    }

    /// The document the canvas draws while the preview is on: the copy as of the playhead, if it was
    /// made from `base` (an edit since makes a new base, and the copy waits to be made again).
    pub fn preview_doc(&self, base: &Arc<Document>) -> Option<Arc<Document>> {
        self.preview_copy(base).map(|(doc, _)| doc)
    }

    /// [`Self::preview_doc`] with the number of the copy, new for every copy made.
    pub fn preview_copy(&self, base: &Arc<Document>) -> Option<(Arc<Document>, u64)> {
        let c = self.cache.as_ref()?;
        (self.preview && Arc::ptr_eq(&c.base, base) && Some(c.clip) == self.clip && c.time_bits == self.time.to_bits()).then(|| (c.doc.clone(), c.id))
    }

    /// The playhead in whole milliseconds.
    pub fn playhead_ms(&self, duration: u32) -> u32 {
        self.time.round().clamp(0.0, f64::from(duration)) as u32
    }

    /// Move the playhead (from the keyboard when `live`).
    fn jump(&mut self, ms: f64, duration: u32, live: bool) {
        self.time = ms.clamp(0.0, f64::from(duration));
        self.preview = true;
        self.playing = false;
        self.play = None;
        self.live = live;
    }

    fn play_or_pause(&mut self, clip: &MotionClip, now: f64) {
        if self.playing {
            self.playing = false;
            self.play = None;
            return;
        }
        if self.time >= f64::from(clip.duration) {
            self.time = 0.0;
        }
        self.playing = true;
        self.preview = true;
        self.live = false;
        self.play = Some((now, self.time));
    }
}

/// `ms` as seconds with three decimals ("1.250 s").
pub fn fmt_time(ms: f64) -> String {
    let ms = if ms.is_finite() { ms.max(0.0).round() as u64 } else { 0 };
    format!("{}.{:03} s", ms / 1000, ms % 1000)
}

/// The step between ruler ticks (ms): the smallest from a ladder that keeps ticks `min_px` apart on an
/// axis `width` wide showing `duration` ms.
pub fn tick_step(duration: f64, width: f32, min_px: f32) -> f64 {
    const LADDER: [f64; 15] =
        [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0, 30_000.0, 60_000.0, 300_000.0, 600_000.0];
    let per_ms = f64::from(width.max(1.0)) / duration.max(1.0);
    LADDER.into_iter().find(|s| s * per_ms >= f64::from(min_px)).unwrap_or(600_000.0)
}

/// Where `ms` is on `axis`, an axis showing `duration` ms.
pub fn time_to_x(axis: Rect, duration: f64, ms: f64) -> f32 {
    axis.min.x + (ms / duration.max(1.0)) as f32 * axis.width()
}

/// The whole millisecond at `x` on `axis`, kept within the clip.
pub fn x_to_time(axis: Rect, duration: f64, x: f32) -> f64 {
    let f = f64::from((x - axis.min.x) / axis.width().max(1.0));
    (f * duration).round().clamp(0.0, duration)
}

/// The first press of `key` this frame: its modifiers, with the event taken out of the input so the
/// canvas shortcuts don't also act on it.
pub(crate) fn take_key(ctx: &Context, key: Key) -> Option<Modifiers> {
    ctx.input_mut(|i| {
        let at = i.events.iter().position(|e| matches!(e, Event::Key { key: k, pressed: true, .. } if *k == key))?;
        match i.events.remove(at) {
            Event::Key { modifiers, .. } => Some(modifiers),
            _ => None,
        }
    })
}

/// The name of a property in the panels.
pub fn prop_label(p: MotionProp) -> &'static str {
    match p {
        MotionProp::X => tr("X"),
        MotionProp::Y => tr("Y"),
        MotionProp::Width => tr("Width"),
        MotionProp::Height => tr("Height"),
        MotionProp::Rotation => tr("Rotation"),
        MotionProp::Opacity => tr("Opacity"),
        MotionProp::CornerRadius => tr("Corner radius"),
        MotionProp::Fill => tr("Fill"),
        MotionProp::FontSize => tr("Font size"),
    }
}

/// One track as the panel shows it.
struct Row {
    node: NodeId,
    property: String,
    /// The track's whole name ("Rectangle 1 · Opacity", with what is wrong with it): what a screen
    /// reader hears and what a removal names.
    label: String,
    /// The layer's name, for its header.
    layer: String,
    /// What the row itself shows: the property, with what is wrong with it.
    name: String,
    state: MotionTrackState,
    keys: Vec<(u32, Easing)>,
    /// The track's value at the playhead ("240 px"), empty for a track without keyframes.
    value: String,
}

/// The tracks of `clip`, a layer's tracks together (in the order the layers first appear), with
/// the value of each at `time` ms.
fn rows_of(doc: &Document, clip: &MotionClip, time: f64) -> Vec<Row> {
    let mut layers: Vec<NodeId> = Vec::new();
    for track in &clip.tracks {
        if !layers.contains(&track.node) {
            layers.push(track.node);
        }
    }
    let local = clip.local_time(time);
    layers
        .into_iter()
        .flat_map(|node| clip.tracks.iter().filter(move |t| t.node == node))
        .map(|track| {
            let state = doc.motion_track_state(track);
            let prop = track.prop().map_or_else(|| track.property.clone(), |p| prop_label(p).to_string());
            let layer = match doc.node(track.node) {
                Some(n) => n.name.clone(),
                None => tr("Layer missing").to_string(),
            };
            let mut name = prop.clone();
            match state {
                MotionTrackState::Unsupported => name = format!("{name} ({})", tr("not supported by this version")),
                MotionTrackState::Inapplicable => name = format!("{name} ({})", tr("does not apply to this layer")),
                MotionTrackState::Live | MotionTrackState::Orphaned => {}
            }
            Row {
                node: track.node,
                property: track.property.clone(),
                label: format!("{layer} · {name}"),
                layer,
                name,
                state,
                keys: track.keyframes.iter().map(|k| (k.time, k.easing)).collect(),
                value: track.sample(local).map(|v| value_text(track.prop(), &v)).unwrap_or_default(),
            }
        })
        .collect()
}

/// What the keyframe button of `prop` on `node` does at `time`: puts a keyframe there, takes the one
/// there away (it already holds the layer's own value), or updates it to the layer's own value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Add,
    Remove,
    Update,
}

impl KeyAction {
    /// The tooltip and the screen reader's name of the button.
    pub fn label(self) -> &'static str {
        match self {
            KeyAction::Add => tr("Add keyframe at the playhead"),
            KeyAction::Remove => tr("Remove keyframe at the playhead"),
            KeyAction::Update => tr("Update keyframe at the playhead to the layer's value"),
        }
    }
}

/// Whether two values are the same one (numbers within a millionth).
fn same_value(a: &reissbrett_doc::MotionValue, b: &reissbrett_doc::MotionValue) -> bool {
    match (a.number(), b.number()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-6,
        _ => a == b,
    }
}

/// The action of the keyframe button for `prop` of `node` at `time` ms.
pub fn key_action(doc: &Document, clip: &MotionClip, node: NodeId, prop: &str, time: u32) -> KeyAction {
    let Some(key) = clip.track(node, prop).and_then(|t| t.key_at(time)) else { return KeyAction::Add };
    let own = MotionProp::from_path(prop).and_then(|p| engine::base_value(doc, node, p));
    match own {
        Some(v) if !same_value(&v, &key.value) => KeyAction::Update,
        _ => KeyAction::Remove,
    }
}

/// The keyframe button's action at the playhead for `prop` of `node`: a keyframe with the layer's own
/// value (the base the clip overlays), taken away when it already holds that value. Says what it did.
pub(crate) fn toggle_key(app: &mut FigApp, clip_id: u64, node: NodeId, prop: &str) {
    let Ok(doc) = app.session.ds().map(|d| d.doc.clone()) else { return };
    let Some(clip) = doc.motion_clip(clip_id) else { return };
    let time = app.ui.motion.playhead_ms(clip.duration);
    let at = fmt_time(f64::from(time));
    let action = key_action(&doc, clip, node, prop, time);
    let ran = match action {
        KeyAction::Remove => app.run("motion.keyframe.delete", json!({"clip": clip_id, "node": node, "property": prop, "time": time})),
        KeyAction::Add | KeyAction::Update => app.run("motion.keyframe.set", json!({"clip": clip_id, "node": node, "property": prop, "time": time})),
    };
    if ran.is_none() {
        return;
    }
    let said = match action {
        KeyAction::Add => trf("Keyframe added at {time}", &[("time", &at)]),
        KeyAction::Remove => trf("Keyframe removed at {time}", &[("time", &at)]),
        KeyAction::Update => trf("Keyframe updated at {time}", &[("time", &at)]),
    };
    app.toast(said);
    if action != KeyAction::Remove {
        app.ui.motion.active = Some((node, prop.to_string()));
        app.ui.motion.selected = Some(KeyRef { node, property: prop.to_string(), time });
    }
}

impl FigApp {
    /// The document the canvas draws instead of `base` while the motion preview is on.
    pub(crate) fn motion_preview_doc(&self, base: &Arc<Document>) -> Option<(Arc<Document>, u64)> {
        self.ui.motion.preview_copy(base)
    }
}

/// The height of the dock in a window with `room` points of height for the workspace: the design's
/// 320, but never more than 60 % of the room (the canvas stays usable) and never under what the
/// header, the ruler, one row and the foot need.
pub fn dock_height(room: f32) -> f32 {
    (room * 0.6).clamp(MIN_DOCK_H, DOCK_H)
}

/// The transition into the keyframe at `time`: the segment from the keyframe before it. Returns
/// where the segment starts, where it ends (`time`) and the easing it has (stored on its start).
/// `None` for the first keyframe, which nothing leads into.
pub fn segment_into(keys: &[(u32, Easing)], time: u32) -> Option<(u32, u32, Easing)> {
    keys.iter().filter(|(t, _)| *t < time).max_by_key(|(t, _)| *t).map(|(t, e)| (*t, time, *e))
}

/// The unit a property's value is shown in and what its stored number is multiplied by to get
/// there (opacity is stored as 0 to 1 and shown as a percentage).
pub fn value_unit(prop: Option<MotionProp>) -> (&'static str, f64) {
    match prop {
        Some(MotionProp::Opacity) => (" %", 100.0),
        Some(MotionProp::Rotation) => ("°", 1.0),
        Some(MotionProp::Fill) | None => ("", 1.0),
        Some(_) => (" px", 1.0),
    }
}

/// A value as the timeline's rows and inspector show it ("240 px", "50 %", "#FF0000").
pub fn value_text(prop: Option<MotionProp>, v: &MotionValue) -> String {
    match v {
        MotionValue::Color(c) => c.to_css_hex(),
        MotionValue::Number(n) => {
            let (suffix, scale) = value_unit(prop);
            format!("{}{suffix}", widgets::fmt_num(n * scale))
        }
    }
}

/// The times the ruler and the grid mark on an axis `width` wide showing `duration` ms: from 0 in
/// steps that keep the marks `min_px` apart.
pub fn tick_times(duration: f64, width: f32, min_px: f32) -> Vec<f64> {
    let step = tick_step(duration, width, min_px);
    let mut out = Vec::new();
    let mut at = 0.0;
    while at <= duration + 0.5 {
        out.push(at);
        at += step;
    }
    out
}

/// The text of a ruler mark: milliseconds, or whole seconds once the step is a second or more.
fn tick_label(at: f64, step: f64) -> String {
    if step >= 1000.0 { format!("{} s", (at / 1000.0).round() as u64) } else { format!("{} ms", at.round() as u64) }
}

/// Draw the timeline when `allowed` (the interface is shown, the window wide enough) and open;
/// otherwise end playback and the preview. Runs before the canvas draws, so the canvas gets this
/// frame's playhead.
pub fn show(app: &mut FigApp, ui: &mut Ui, allowed: bool) {
    let ctx = ui.ctx().clone();
    let Ok((uid, doc)) = app.session.ds().map(|d| (d.uid, d.doc.clone())) else {
        app.ui.motion.stop();
        return;
    };
    app.ui.motion.sync(uid, &doc);
    if !allowed || !app.ui.motion.open {
        app.ui.motion.stop();
        return;
    }
    tick(app, &ctx, &doc);
    let t = Tokens::get(&ctx);
    // The dock floats like the side panels: glass over a blurred canvas, 12 from the window on
    // the left, right and below, rounded like them, no carrier strip under it (RSB-176).
    let inset = DOCK_GAP;
    let page_bg = crate::canvas::page_background(app, &ctx, &t);
    let behind = crate::canvas::backdrop(app, ctx.pixels_per_point());
    let height = dock_height(ui.available_height());
    let margin = Margin { left: inset as i8, right: inset as i8, top: 0, bottom: inset as i8 };
    let dock = egui::Panel::bottom("motion_timeline")
        .resizable(false)
        .exact_size(height + inset)
        .show_separator_line(false)
        .frame(Frame::NONE.inner_margin(margin))
        .show(ui, |ui| {
            let surface = crate::app::pane_surface(app, ui, &t);
            body(app, ui);
            theme::round_corners_over(ui.painter(), surface, f32::from(theme::RADIUS_PANEL), page_bg, behind, Some(&t));
        })
        .response
        .rect;
    // The easing popover belongs to the selected keyframe: another selection closes it.
    let stale = app.ui.motion.easing.open.as_ref().is_some_and(|e| {
        app.ui.motion.selected.as_ref().is_none_or(|k| k.node != e.target.node || k.property != e.target.property || k.time != e.target.to)
    });
    if stale {
        app.ui.motion.easing.close();
    }
    motion_easing::show(app, &ctx, dock);
    // What the panel did (a scrub, an edit) is on the canvas this frame.
    if let Ok(doc) = app.session.ds().map(|d| d.doc.clone()) {
        app.ui.motion.sync(uid, &doc);
        refresh_preview(app, &doc);
    }
}

/// Advance playback to this frame's time.
fn tick(app: &mut FigApp, ctx: &Context, doc: &Arc<Document>) {
    let now = app.clock.now();
    let m = &mut app.ui.motion;
    let Some(clip) = m.clip.and_then(|c| doc.motion_clip(c)) else { return };
    if m.playing {
        let (t0, ms0) = *m.play.get_or_insert((now, m.time));
        let dur = f64::from(clip.duration);
        let mut at = ms0 + (now - t0) * 1000.0;
        if at >= dur {
            if clip.looping {
                at = at.rem_euclid(dur);
                m.play = Some((now, at));
            } else {
                at = dur;
                m.playing = false;
                m.play = None;
            }
        }
        m.time = at;
        ctx.request_repaint();
    }
    refresh_preview(app, doc);
}

/// Make the preview's copy of the document for the playhead, if there isn't one.
fn refresh_preview(app: &mut FigApp, base: &Arc<Document>) {
    let m = &mut app.ui.motion;
    let Some(clip) = m.clip.filter(|_| m.preview) else {
        m.cache = None;
        return;
    };
    if m.cache.as_ref().is_some_and(|c| Arc::ptr_eq(&c.base, base) && c.clip == clip && c.time_bits == m.time.to_bits()) {
        return;
    }
    match engine::document_at(base, clip, m.time) {
        Ok(doc) => {
            m.cache = Some(Cache {
                base: base.clone(),
                clip,
                time_bits: m.time.to_bits(),
                doc: Arc::new(doc),
                id: NEXT_PREVIEW_ID.fetch_add(1, Ordering::Relaxed),
            })
        }
        Err(_) => {
            m.cache = None;
            m.preview = false;
        }
    }
}

/// A keyframe's diamond centred on `c`.
fn diamond(painter: &Painter, c: Pos2, r: f32, fill: egui::Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)], fill, stroke));
}

/// Text painted at `at` that a screen reader reads too (the painted text has a node of its own).
fn painted(ui: &mut Ui, id: Id, at: Pos2, align: Align2, text: &str, font: egui::FontId, color: egui::Color32) {
    let rect = ui.painter().text(at, align, text, font, color);
    let resp = ui.interact(rect, id, Sense::hover());
    a11y::label(&resp, text);
}

/// A small caption above a field (11 pt, secondary).
fn caption(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add(egui::Label::new(egui::RichText::new(text).font(regular(11.0)).color(t.text_secondary)).truncate());
}

/// The time axis for `view` (the room for it): `view` stretched by the zoom and moved by the pan.
/// A scroll over `area` pans (a sideways scroll or Shift and the wheel), and a pinch or Cmd or
/// Ctrl with the wheel zooms around the pointer. While the clip plays the axis follows the playhead.
fn zoomed_axis(app: &mut FigApp, ui: &Ui, view: Rect, area: Rect, dur: f64) -> Rect {
    let m = &mut app.ui.motion;
    let mut zoom = m.zoom.clamp(1.0, ZOOM_MAX);
    let mut pan = m.pan;
    let over = ui.rect_contains_pointer(area);
    if over {
        let (scroll, shift, pinch, at) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers.shift, i.zoom_delta(), i.pointer.hover_pos()));
        let sideways = if scroll.x != 0.0 {
            scroll.x
        } else if shift {
            scroll.y
        } else {
            0.0
        };
        pan -= sideways;
        if (pinch - 1.0).abs() > f32::EPSILON {
            let from = at.map_or(view.center().x, |p| p.x) - view.min.x;
            let new = (zoom * pinch).clamp(1.0, ZOOM_MAX);
            pan = (pan + from) * new / zoom - from;
            zoom = new;
        }
    }
    let max_pan = (view.width() * (zoom - 1.0)).max(0.0);
    if m.playing && zoom > 1.0 {
        let x = (m.time / dur.max(1.0)) as f32 * view.width() * zoom - pan;
        if !(0.0..=view.width()).contains(&x) {
            pan = (m.time / dur.max(1.0)) as f32 * view.width() * zoom - view.width() * 0.1;
        }
    }
    (m.zoom, m.pan, m.axis_width) = (zoom, pan.clamp(0.0, max_pan), view.width());
    Rect::from_min_size(pos2(view.min.x - m.pan, view.min.y), vec2(view.width() * zoom, view.height()))
}

/// The panel's contents.
fn body(app: &mut FigApp, ui: &mut Ui) {
    a11y::container(ui, Role::Group, tr("Motion timeline"));
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let Ok(doc) = app.session.ds().map(|d| d.doc.clone()) else { return };
    let clip = app.ui.motion.clip.and_then(|c| doc.motion_clip(c)).cloned();
    let full = ui.max_rect();
    let header = Rect::from_min_size(full.min, vec2(full.width(), HEADER_H));
    ui.painter().hline(full.x_range(), header.max.y, Stroke::new(1.0, t.border));
    let mut focus = false;
    header_row(app, ui, header, &doc, clip.as_ref(), &mut focus);
    let Some(clip) = clip else {
        let below = Rect::from_min_max(pos2(full.min.x, header.max.y), full.max);
        empty_state(app, ui, below, true);
        app.ui.motion.has_focus = focus;
        return;
    };
    let rows = rows_of(&doc, &clip, app.ui.motion.time);
    let dur = f64::from(clip.duration);
    let selected = app.ui.motion.selected.clone();
    let foot = Rect::from_min_max(pos2(full.min.x, full.max.y - foot_height(ui, full.width(), &doc)), full.max);
    // The inspector keeps its width whether or not a keyframe is selected, so selecting one never
    // moves the time axis under the pointer that is dragging a keyframe.
    let right = full.max.x - INSPECTOR_W;
    let ruler = Rect::from_min_max(pos2(full.min.x + LABEL_W, header.max.y), pos2(right, header.max.y + RULER_H));
    let view = Rect::from_min_max(pos2(ruler.min.x + AXIS_INSET, ruler.min.y), pos2((right - AXIS_INSET).max(ruler.min.x + 96.0), ruler.max.y));
    let rows_rect = Rect::from_min_max(pos2(full.min.x, ruler.max.y), pos2(right, foot.min.y));
    ui.painter().hline(egui::Rangef::new(full.min.x, right), ruler.max.y, Stroke::new(1.0, t.border));
    // The axis is the whole clip laid out `zoom` times as wide as the room for it and scrolled by
    // `pan`; what is outside `view` is clipped away where it is drawn.
    let axis = zoomed_axis(app, ui, view, Rect::from_min_max(ruler.min, pos2(right, rows_rect.max.y)), dur);
    // The label column's head, level with the ruler.
    painted(
        ui,
        Id::unique("motion_labels_head"),
        pos2(full.min.x + 12.0, ruler.center().y),
        Align2::LEFT_CENTER,
        tr("Layers and properties"),
        regular(11.0),
        t.text_secondary,
    );
    focus |= ruler_widget(app, ui, ruler, axis, &clip, &rows);
    focus |= rows_area(app, ui, rows_rect, view, axis, &clip, &rows);
    // The playhead over the ruler and, when there are tracks, the rows (an empty clip's guidance is
    // text the line would run through): a violet line and, on the ruler, its time.
    let x = time_to_x(axis, dur, app.ui.motion.time);
    if (view.min.x - 1.0..=view.max.x + 1.0).contains(&x) {
        let bottom = if rows.is_empty() { ruler.max.y } else { rows_rect.max.y };
        ui.painter().line_segment([pos2(x, ruler.min.y + 24.0), pos2(x, bottom)], Stroke::new(1.5, t.motion));
        let label = format!("{} ms", app.ui.motion.playhead_ms(clip.duration));
        let galley = ui.painter().layout_no_wrap(label, semibold(11.0), if t.dark { t.panel } else { egui::Color32::WHITE });
        let chip = Rect::from_center_size(pos2(x, ruler.min.y + 14.0), galley.size() + vec2(16.0, 8.0));
        let shift = (ruler.min.x - chip.min.x).max(0.0) - (chip.max.x - ruler.max.x).max(0.0);
        let chip = chip.translate(vec2(shift, 0.0));
        ui.painter().rect_filled(chip, CornerRadius::same(theme::RADIUS_CONTROL), t.motion);
        ui.painter().galley(chip.center() - galley.size() / 2.0, galley, t.panel);
    }
    let column = Rect::from_min_max(pos2(right, header.max.y), pos2(full.max.x, foot.min.y));
    ui.painter().vline(right, egui::Rangef::new(header.max.y, foot.min.y), Stroke::new(1.0, t.border));
    inspector(app, ui, column, &doc, &clip, &rows, selected.as_ref());
    footer(ui, foot, &doc, &clip, app.ui.motion.preview);
    app.ui.motion.has_focus = focus || ctx.memory(|m| m.focused()).is_some_and(|f| focused_in(&ctx, f, full));
}

/// The inspector: the selected keyframe's time, value and transition, or the clip's overview.
fn inspector(app: &mut FigApp, ui: &mut Ui, area: Rect, doc: &Document, clip: &MotionClip, rows: &[Row], selected: Option<&KeyRef>) {
    let inner = Rect::from_min_max(pos2(area.min.x + 12.0, area.min.y + 8.0), pos2(area.max.x - 12.0, area.max.y));
    let key = selected.and_then(|sel| {
        let track = clip.track(sel.node, &sel.property)?;
        let key = track.key_at(sel.time)?;
        Some((sel, track, key))
    });
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        egui::ScrollArea::vertical().id_salt("motion_inspector").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = widgets::LABEL_GAP;
            a11y::container(ui, Role::Group, tr("Motion inspector"));
            match key {
                Some((sel, track, key)) => keyframe_inspector(app, ui, doc, clip, sel, track, key),
                None => clip_overview(ui, clip, rows),
            }
        });
    });
}

/// The inspector while no keyframe is selected: the clip, and what to do to get to a keyframe.
fn clip_overview(ui: &mut Ui, clip: &MotionClip, rows: &[Row]) {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    let name = widgets::elide_font(ui, &clip.name, width, semibold(12.0));
    ui.label(egui::RichText::new(name).font(semibold(12.0)).color(t.text));
    let keys: usize = rows.iter().map(|r| r.keys.len()).sum();
    caption(ui, &trf("{tracks} · {keyframes}", &[("tracks", &trn("{n} tracks", rows.len(), &[])), ("keyframes", &trn("{n} keyframes", keys, &[]))]));
    ui.add_space(6.0);
    let hint = if rows.is_empty() {
        tr("Add keyframes to a track to edit their time, value and transition.")
    } else {
        tr("Select a keyframe to edit its time, value and transition.")
    };
    ui.add(egui::Label::new(egui::RichText::new(hint).font(regular(11.0)).color(t.text_secondary)));
}

/// The inspector of the selected keyframe: where it is in time, what it holds, how the value gets
/// to it, and the ways to copy and remove it. Each edit is a `motion.*` command, one undo step.
fn keyframe_inspector(app: &mut FigApp, ui: &mut Ui, doc: &Document, clip: &MotionClip, sel: &KeyRef, track: &MotionTrack, key: &Keyframe) {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    let id = Id::unique(("motion_inspector", sel.node, sel.property.as_str(), sel.time));
    let layer = doc.node(sel.node).map_or_else(|| tr("Layer missing").to_string(), |n| n.name.clone());
    let prop = MotionProp::from_path(&sel.property);
    let prop_name = prop.map_or_else(|| sel.property.clone(), |p| prop_label(p).to_string());
    let title = widgets::elide_font(ui, &layer, width, semibold(12.0));
    ui.label(egui::RichText::new(title).font(semibold(12.0)).color(t.text));
    caption(ui, &prop_name);
    ui.add_space(6.0);
    // The time, as a number: dragging is not the only way to move a keyframe.
    caption(ui, tr("Time"));
    let time = widgets::number_field(ui, id.with("time"), Lead::Named(tr("Time")), Some(f64::from(sel.time)), " ms", width, 10.0);
    if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, true)) = time {
        let to = v.round().clamp(0.0, f64::from(clip.duration)) as u32;
        if to != sel.time {
            move_key(app, clip.id, sel, to);
        }
    }
    ui.add_space(6.0);
    // The value the keyframe holds. A colour is read here and set on the layer (the keyframe
    // button takes the layer's own value).
    caption(ui, tr("Value"));
    match key.value {
        MotionValue::Number(n) => {
            let (suffix, scale) = value_unit(prop);
            let edit = widgets::number_field(ui, id.with("value"), Lead::Named(tr("Value")), Some(n * scale), suffix, width, 1.0);
            if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, true)) = edit {
                let props = json!({"clip": clip.id, "node": sel.node, "property": sel.property, "time": sel.time, "value": v / scale});
                app.run("motion.keyframe.set", props);
            }
        }
        MotionValue::Color(c) => {
            let text = c.to_css_hex();
            let (rect, resp) = ui.allocate_exact_size(vec2(width, widgets::FIELD_H), Sense::hover());
            a11y::label(&resp, &trf("{property}: {value}", &[("property", &tr("Value")), ("value", &text)]));
            ui.painter().rect_filled(rect, CornerRadius::same(widgets::FIELD_RADIUS), t.field);
            ui.painter().text(pos2(rect.min.x + widgets::INSET, rect.center().y), Align2::LEFT_CENTER, text, regular(widgets::CONTROL_FONT), t.text);
        }
    }
    ui.add_space(6.0);
    // The transition into this keyframe: the segment from the keyframe before it.
    caption(ui, tr("Transition to this keyframe"));
    let keys: Vec<(u32, Easing)> = track.keyframes.iter().map(|k| (k.time, k.easing)).collect();
    match segment_into(&keys, sel.time) {
        Some((from, to, easing)) => {
            let target =
                Target { clip: clip.id, node: sel.node, property: sel.property.clone(), time: from, to, name: format!("{layer} / {prop_name}") };
            transition(app, ui, target, easing, width);
        }
        None => caption(ui, tr("The first keyframe has no transition into it.")),
    }
    ui.add_space(6.0);
    // Duplicate and delete: the alternatives to the keyboard.
    let at = app.ui.motion.playhead_ms(clip.duration);
    if widgets::button(ui, tr("Duplicate at the playhead"), false, at != sel.time).clicked() {
        duplicate_key(app, clip, sel);
    }
    if widgets::button(ui, tr("Remove keyframe"), false, true).clicked() {
        delete_key(app, clip.id, sel);
    }
}

/// The transition control: its kind (a dropdown), the segment and curve in words, and the editor.
fn transition(app: &mut FigApp, ui: &mut Ui, target: Target, easing: Easing, width: f32) {
    let label = Preset::of(easing).label();
    let resp = widgets::dropdown(ui, label, width, None);
    // Named for what it sets; the dropdown alone goes by the kind it shows.
    a11y::combo(&resp, tr("Easing"), label, a11y::menu_open(&resp));
    let mut picked = None;
    menu_popup(&resp).show(|ui| {
        for p in Preset::ALL {
            if menu_check(ui, p == Preset::of(easing), p.label(), "") {
                picked = Some(p);
                ui.close();
            }
        }
    });
    if let Some(p) = picked {
        let e = p.easing(easing);
        match p {
            // These two need numbers: the editor opens on the curve the kind starts from.
            Preset::Custom | Preset::Steps => {
                motion_easing::open(app, target.clone(), easing);
                app.ui.motion.easing.draft = Some(e);
            }
            _ if e != easing => motion_easing::set(app, &target, e),
            _ => {}
        }
    }
    caption(ui, &trf("{from}–{to} ms · {curve}", &[("from", &target.time.to_string()), ("to", &target.to.to_string()), ("curve", &easing.name())]));
    if widgets::button(ui, tr("Edit curve"), false, true).clicked() {
        motion_easing::open(app, target, easing);
    }
}

/// Whether the widget `id` is drawn inside `panel`.
fn focused_in(ctx: &Context, id: Id, panel: Rect) -> bool {
    ctx.read_response(id).is_some_and(|r| panel.intersects(r.rect))
}

/// The header: the clip, the transport, the time, the duration and the actions. The controls
/// scroll sideways in a window too narrow for all of them; the X stays where it is.
fn header_row(app: &mut FigApp, ui: &mut Ui, header: Rect, doc: &Document, clip: Option<&MotionClip>, focus: &mut bool) {
    let now = app.clock.now();
    let close =
        Rect::from_center_size(pos2(header.max.x - 12.0 - widgets::FIELD_H / 2.0, header.center().y), vec2(widgets::FIELD_H, widgets::FIELD_H));
    // The zoom stands beside the X and does not scroll away with the other controls.
    let zoom_w = if clip.is_some() { ZOOM_CONTROLS_W } else { 0.0 };
    let zoom = Rect::from_min_max(pos2(close.min.x - 8.0 - zoom_w, header.min.y), pos2(close.min.x - 8.0, header.max.y));
    let controls = Rect::from_min_max(pos2(header.min.x + 12.0, header.min.y), pos2(zoom.min.x - 8.0, header.max.y));
    ui.scope_builder(UiBuilder::new().max_rect(controls).layout(Layout::left_to_right(Align::Center)), |ui| {
        egui::ScrollArea::horizontal()
            .id_salt("motion_header")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| header_controls(app, ui, now, doc, clip, focus));
            });
    });
    if let Some(clip) = clip {
        ui.scope_builder(UiBuilder::new().max_rect(zoom).layout(Layout::left_to_right(Align::Center)), |ui| zoom_controls(app, ui, clip));
    }
    ui.scope_builder(UiBuilder::new().max_rect(close), |ui| {
        if icons::button(ui, Icon::Close, widgets::FIELD_H, false, tr("Close motion timeline")).clicked() {
            app.run("view.motion", json!({"on": false}));
        }
    });
}

/// Width the zoom slider and the fit button take beside the X.
const ZOOM_CONTROLS_W: f32 = 250.0;

/// The zoom of the time axis, beside the X so a narrow window does not scroll it away.
fn zoom_controls(app: &mut FigApp, ui: &mut Ui, clip: &MotionClip) {
    ui.spacing_mut().item_spacing.x = 8.0;
    // How much of the clip the time axis shows: a slider (the whole clip at the left) and a button
    // that fits it all again. Scrolling the axis sideways pans it, a pinch zooms.
    let zoom_id = Id::unique("motion_zoom");
    let level = f64::from(app.ui.motion.zoom.max(1.0).ln() / ZOOM_MAX.ln());
    if let Some((Some(v), _)) = widgets::slider(ui, zoom_id, 0.0..=1.0, None, Some(level), 96.0, tr("Timeline zoom")) {
        let old = app.ui.motion.zoom.max(1.0);
        let new = ZOOM_MAX.powf(v as f32).clamp(1.0, ZOOM_MAX);
        // Around the playhead, so what you are looking at stays under it.
        let m = &mut app.ui.motion;
        let width = m.axis_width.max(1.0);
        let at = (m.time / f64::from(clip.duration).max(1.0)) as f32;
        m.pan = (at * width * new - (at * width * old - m.pan)).max(0.0);
        m.zoom = new;
    }
    if widgets::button(ui, tr("Fit all"), false, app.ui.motion.zoom > 1.0).clicked() {
        app.ui.motion.zoom = 1.0;
        app.ui.motion.pan = 0.0;
    }
}

/// The header's controls, left to right.
fn header_controls(app: &mut FigApp, ui: &mut Ui, now: f64, doc: &Document, clip: Option<&MotionClip>, focus: &mut bool) {
    ui.spacing_mut().item_spacing.x = 8.0;
    let t = Tokens::get(ui.ctx());
    let Some(clip) = clip else {
        ui.label(egui::RichText::new(tr("Animation")).font(semibold(12.0)).color(t.text));
        return;
    };
    // The clip: its name (editable) and the menu of clips.
    let id = Id::unique("motion_clip_name");
    if let Some(name) = widgets::text_field_named(ui, id.with(clip.id), &clip.name, 140.0, tr("Clip name")) {
        app.run("motion.clip.rename", json!({"clip": clip.id, "name": name}));
    }
    let (rect, menu) = ui.allocate_exact_size(vec2(widgets::FIELD_H, widgets::FIELD_H), Sense::click());
    a11y::menu_button(&menu, tr("Motion clips"), a11y::menu_open(&menu));
    crate::anim::wash(ui, &menu, rect, CornerRadius::same(theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(12.0, 12.0)), Icon::Chevron, t.icon);
    clip_menu(app, &menu, doc, clip);
    // The duration, with its label beside it.
    ui.label(egui::RichText::new(tr("Duration")).font(regular(11.0)).color(t.text_secondary));
    let edit = widgets::number_field(ui, id.with("duration"), Lead::Named(tr("Duration")), Some(f64::from(clip.duration)), " ms", 96.0, 100.0);
    if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, true)) = edit {
        app.run("motion.clip.duration", json!({"clip": clip.id, "duration": v.round()}));
    }
    // The transport.
    let play = if app.ui.motion.playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
    if icons::button(ui, play.0, widgets::FIELD_H, app.ui.motion.playing, play.1).clicked() {
        app.ui.motion.play_or_pause(clip, now);
    }
    if widgets::button(ui, tr("Go to start"), false, app.ui.motion.time > 0.0).clicked() {
        app.ui.motion.jump(0.0, clip.duration, false);
    }
    if widgets::button(ui, tr("Stop playback"), false, true).clicked() {
        app.ui.motion.stop();
        app.ui.motion.time = 0.0;
    }
    if option_box(ui, tr("Loop"), clip.looping) {
        app.run("motion.clip.loop", json!({"clip": clip.id, "loop": !clip.looping}));
    }
    if option_box(ui, tr("Preview"), app.ui.motion.preview) {
        let m = &mut app.ui.motion;
        m.preview = !m.preview;
        if !m.preview {
            m.playing = false;
            m.play = None;
        }
    }
    // The time, read out while the keyboard moves it.
    let time = trf("{time} of {duration}", &[("time", &fmt_time(app.ui.motion.time)), ("duration", &fmt_time(f64::from(clip.duration)))]);
    let (rect, resp) = ui.allocate_exact_size(vec2(150.0, widgets::FIELD_H), Sense::hover());
    if app.ui.motion.live {
        a11y::live_status(&resp, &time);
    } else {
        a11y::status(&resp, &time, "");
    }
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, &time, regular(widgets::CONTROL_FONT), t.text);
    // Add a keyframe at the playhead on the active track.
    let active = app.ui.motion.active.clone().filter(|(n, p)| clip.track(*n, p).is_some());
    let label = match &active {
        Some((n, p)) => match key_action(doc, clip, *n, p, app.ui.motion.playhead_ms(clip.duration)) {
            KeyAction::Add => tr("Add keyframe"),
            KeyAction::Remove => tr("Remove keyframe"),
            KeyAction::Update => tr("Update keyframe"),
        },
        None => tr("Add keyframe"),
    };
    let resp = widgets::button(ui, label, false, active.is_some());
    if active.is_none() {
        a11y::disabled(&resp);
    }
    if resp.clicked()
        && let Some((node, prop)) = active
    {
        toggle_key(app, clip.id, node, &prop);
    }
    *focus |= resp.has_focus();
}

/// A checkbox that is as wide as its label (the shared one is up to 200 wide, which would push the
/// next control away). Returns whether it was clicked.
fn option_box(ui: &mut Ui, label: &str, on: bool) -> bool {
    let w = ui.painter().layout_no_wrap(label.to_string(), regular(widgets::CONTROL_FONT), egui::Color32::WHITE).size().x + 14.0 + 8.0 + 4.0;
    ui.allocate_ui(vec2(w, widgets::FIELD_H), |ui| widgets::checkbox(ui, on, label)).inner
}

/// The menu of clips: pick one, make one, delete this one, remove orphaned tracks.
fn clip_menu(app: &mut FigApp, anchor: &Response, doc: &Document, clip: &MotionClip) {
    menu_popup(anchor).width(200.0).show(|ui| {
        for c in &doc.motion {
            if menu_check(ui, c.id == clip.id, &c.name, "") {
                let m = &mut app.ui.motion;
                m.clip = Some(c.id);
                m.selected = None;
                m.active = None;
                m.time = 0.0;
                ui.close();
            }
        }
        ui.separator();
        if menu_item(ui, tr("New clip"), "") {
            new_clip(app);
            ui.close();
        }
        if menu_item(ui, tr("Delete clip"), "") {
            app.run("motion.clip.delete", json!({"clip": clip.id}));
            ui.close();
        }
        let orphans = doc.motion_orphans();
        if orphans > 0 && menu_item(ui, tr("Remove tracks of deleted layers"), "") {
            app.run("motion.prune", json!({}));
            ui.close();
        }
    });
}

/// Make a clip and show it.
fn new_clip(app: &mut FigApp) {
    if let Some(id) = app.run("motion.clip.create", json!({})).and_then(|v| v.get("id").and_then(Value::as_u64)) {
        let m = &mut app.ui.motion;
        m.clip = Some(id);
        m.selected = None;
        m.active = None;
        m.time = 0.0;
        m.open = true;
    }
}

/// What the panel says when there is nothing to show: no clip yet (a card with the one action), or
/// a clip without keyframes.
fn empty_state(app: &mut FigApp, ui: &mut Ui, area: Rect, no_clip: bool) {
    let t = Tokens::get(ui.ctx());
    if !no_clip {
        let text =
            tr("This clip has no keyframes yet. Select a layer, then use the diamond next to a property in the Motion section of the Design panel.");
        let galley = ui.painter().layout(text.to_string(), regular(widgets::CONTROL_FONT), t.text_secondary, (area.width() - 32.0).max(80.0));
        let at = pos2(area.min.x + 16.0, area.min.y + 16.0);
        // A screen reader reads the guidance too: the painted text has a node of its own.
        let resp = ui.interact(Rect::from_min_size(at, galley.size()), Id::unique("motion_empty_state"), Sense::hover());
        a11y::label(&resp, text);
        ui.painter().galley(at, galley, t.text_secondary);
        return;
    }
    // The foot: what a clip is bound to, and that the design's own values stay.
    let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - FOOT_H), area.max);
    painted(
        ui,
        Id::unique("motion_empty_foot"),
        pos2(foot.min.x + 12.0, foot.center().y),
        Align2::LEFT_CENTER,
        tr("Clips belong to the file. The base values of your design stay as they are."),
        regular(11.0),
        t.text_secondary,
    );
    let guidance = tr("This file has no motion clip yet. A clip animates properties of layers over time with keyframes.");
    let text_w = 320.0_f32.min((area.width() - 32.0).max(80.0));
    let galley = ui.painter().layout(guidance.to_string(), regular(widgets::CONTROL_FONT), t.text_secondary, text_w);
    let title = ui.painter().layout_no_wrap(tr("Your first clip").to_string(), semibold(14.0), t.text);
    // A tile that hints at tracks, then the words and the action, centred in what is left.
    let tile_w = if area.width() >= 560.0 { 160.0 } else { 0.0 };
    let gap = if tile_w > 0.0 { 24.0 } else { 0.0 };
    let block_h = title.size().y + 8.0 + galley.size().y + 12.0 + widgets::FIELD_H;
    let room = Rect::from_min_max(area.min, pos2(area.max.x, foot.min.y));
    let total_w = tile_w + gap + text_w;
    let origin = pos2((room.center().x - total_w / 2.0).max(room.min.x + 16.0), (room.center().y - block_h / 2.0).max(room.min.y + 8.0));
    if tile_w > 0.0 {
        let tile = Rect::from_min_size(pos2(origin.x, origin.y + (block_h - 80.0).max(0.0) / 2.0), vec2(tile_w, 80.0));
        ui.painter().rect_filled(tile, CornerRadius::same(theme::RADIUS_CONTROL), t.field);
        for (i, w) in [0.45, 0.8, 0.6].into_iter().enumerate() {
            let y = tile.min.y + 18.0 + i as f32 * 22.0;
            let bar = Rect::from_min_size(pos2(tile.min.x + 12.0, y), vec2((tile_w - 24.0) * w, 3.0));
            ui.painter().rect_filled(bar, CornerRadius::same(1), t.border_strong);
        }
    }
    let x = origin.x + tile_w + gap;
    let title_at = pos2(x, origin.y);
    let title_rect = Rect::from_min_size(title_at, title.size());
    ui.painter().galley(title_at, title, t.text);
    let title_resp = ui.interact(title_rect, Id::unique("motion_empty_title"), Sense::hover());
    a11y::label(&title_resp, tr("Your first clip"));
    let body_at = pos2(x, origin.y + title_rect.height() + 8.0);
    let body_rect = Rect::from_min_size(body_at, galley.size());
    ui.painter().galley(body_at, galley, t.text_secondary);
    let body_resp = ui.interact(body_rect, Id::unique("motion_empty_state"), Sense::hover());
    a11y::label(&body_resp, guidance);
    let button = Rect::from_min_size(pos2(x, body_rect.max.y + 12.0), vec2(160.0, widgets::FIELD_H));
    ui.scope_builder(UiBuilder::new().max_rect(button), |ui| {
        if widgets::button(ui, tr("New clip"), true, true).clicked() {
            new_clip(app);
        }
    });
}

/// The ruler: ticks, and the playhead's slider (a press or drag scrubs; the keys move it).
fn ruler_widget(app: &mut FigApp, ui: &mut Ui, ruler: Rect, axis: Rect, clip: &MotionClip, rows: &[Row]) -> bool {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let dur = f64::from(clip.duration);
    let step = tick_step(dur, axis.width(), 56.0);
    let painter = ui.painter().with_clip_rect(ruler);
    for at in tick_times(dur, axis.width(), 56.0) {
        let x = time_to_x(axis, dur, at);
        painter.vline(x, egui::Rangef::new(ruler.max.y - 6.0, ruler.max.y), Stroke::new(1.0, t.border_strong));
        let label = tick_label(at, step);
        // The label at the end of the axis stands left of its tick: to the right it would run past the ruler.
        let (anchor, dx) = if x + 48.0 > ruler.max.x { (Align2::RIGHT_BOTTOM, -3.0) } else { (Align2::LEFT_BOTTOM, 3.0) };
        painter.text(pos2(x + dx, ruler.max.y - 4.0), anchor, label, regular(11.0), t.text_secondary);
    }
    let id = Id::unique("motion_playhead");
    let resp = ui.interact(ruler, id, Sense::click_and_drag());
    a11y::slider(&resp, tr("Playhead"), Some(app.ui.motion.time), 0.0, dur);
    let value = fmt_time(app.ui.motion.time);
    ctx.accesskit_node_builder(resp.id, |n| {
        n.set_value(value);
        n.set_description(tr("Left and right move it, Shift in larger steps, Cmd or Ctrl to the next keyframe, Space plays"));
    });
    if app.ui.motion.focus_playhead {
        app.ui.motion.focus_playhead = false;
        resp.request_focus();
        app.ui.nav.keyboard = true;
    }
    scrub(app, axis, &resp, dur);
    if resp.has_focus() {
        playhead_keys(app, &ctx, clip, rows);
    }
    a11y::ring_around(ui, ruler.shrink(1.0), &resp);
    resp.has_focus()
}

/// A press or drag on `resp` puts the playhead at the pointer.
fn scrub(app: &mut FigApp, axis: Rect, resp: &Response, dur: f64) {
    if (resp.is_pointer_button_down_on() || resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let m = &mut app.ui.motion;
        let ms = x_to_time(axis, dur, pos.x);
        m.jump(ms, dur as u32, false);
    }
}

/// The keys of the playhead.
fn playhead_keys(app: &mut FigApp, ctx: &Context, clip: &MotionClip, rows: &[Row]) {
    let dur = f64::from(clip.duration);
    let now = app.clock.now();
    for (key, dir) in [(Key::ArrowLeft, -1.0), (Key::ArrowRight, 1.0)] {
        while let Some(m) = take_key(ctx, key) {
            let cur = app.ui.motion.time;
            let to = if m.command {
                // The previous or next keyframe of any track, else the end of the clip.
                let mut times: Vec<f64> = rows.iter().flat_map(|r| r.keys.iter().map(|k| f64::from(k.0))).collect();
                times.sort_by(f64::total_cmp);
                let found = if dir < 0.0 { times.iter().rev().find(|t| **t < cur - 0.5) } else { times.iter().find(|t| **t > cur + 0.5) };
                found.copied().unwrap_or(if dir < 0.0 { 0.0 } else { dur })
            } else {
                cur + dir * if m.shift { STEP_COARSE } else { STEP_FINE }
            };
            app.ui.motion.jump(to, clip.duration, true);
        }
    }
    if take_key(ctx, Key::Home).is_some() {
        app.ui.motion.jump(0.0, clip.duration, true);
    }
    if take_key(ctx, Key::End).is_some() {
        app.ui.motion.jump(dur, clip.duration, true);
    }
    if take_key(ctx, Key::Space).is_some() {
        app.ui.motion.play_or_pause(clip, now);
    }
    if take_key(ctx, Key::K).is_some()
        && let Some((node, prop)) = app.ui.motion.active.clone()
    {
        toggle_key(app, clip.id, node, &prop);
    }
    if take_key(ctx, Key::Escape).is_some() {
        app.ui.nav.go(Region::Canvas);
    }
}

/// The track rows: a header for each layer, then one row for each of its animated properties with
/// the name, the value at the playhead and the keyframes on the time axis. The rows scroll
/// together, so a name stays level with its lane. Returns whether a control in them has the
/// keyboard.
fn rows_area(app: &mut FigApp, ui: &mut Ui, rect: Rect, view: Rect, axis: Rect, clip: &MotionClip, rows: &[Row]) -> bool {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let dur = f64::from(clip.duration);
    if rows.is_empty() {
        empty_state(app, ui, rect, false);
        return false;
    }
    let ticks = tick_times(dur, axis.width(), 56.0);
    // What of the lanes shows: the room for the axis and half a keyframe at each end.
    let shows = |r: Rect| Rect::from_min_max(pos2(view.min.x - KEY_FRAME / 2.0, r.min.y), pos2(view.max.x + KEY_FRAME / 2.0, r.max.y));
    let mut focus = false;
    let mut remove: Option<(NodeId, String)> = None;
    let mut next_focus: Option<KeyRef> = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::vertical().id_salt("motion_rows").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            a11y::container(ui, Role::Group, tr("Tracks"));
            let mut group: Option<NodeId> = None;
            for (ri, row) in rows.iter().enumerate() {
                if group != Some(row.node) {
                    group = Some(row.node);
                    let (g, _) = ui.allocate_exact_size(vec2(rect.width(), GROUP_H), Sense::hover());
                    let shown = widgets::elide_font(ui, &row.layer, LABEL_W - 24.0, semibold(widgets::CONTROL_FONT));
                    painted(
                        ui,
                        Id::unique(("motion_group", row.node)),
                        pos2(g.min.x + 12.0, g.center().y),
                        Align2::LEFT_CENTER,
                        &shown,
                        semibold(widgets::CONTROL_FONT),
                        t.text,
                    );
                }
                let (r, _) = ui.allocate_exact_size(vec2(rect.width(), ROW_H), Sense::hover());
                let active = app.ui.motion.active.as_ref().is_some_and(|(n, p)| *n == row.node && *p == row.property);
                let live = row.state == MotionTrackState::Live;
                // The track keyframes go to is marked by a neutral band and a bold name, not by colour alone.
                if active {
                    ui.painter().rect_filled(r, CornerRadius::ZERO, t.hover);
                }
                let lane_painter = ui.painter().with_clip_rect(shows(r).intersect(ui.clip_rect()));
                for &at in &ticks {
                    lane_painter.vline(time_to_x(axis, dur, at), r.y_range(), Stroke::new(1.0, t.border));
                }
                // The name and the value at the playhead, and the button that takes the track away.
                let remove_r = Rect::from_center_size(pos2(r.min.x + LABEL_W - 20.0, r.center().y), vec2(24.0, 24.0));
                let name_r = Rect::from_min_max(r.min, pos2(remove_r.min.x - 4.0, r.max.y));
                let name_id = Id::unique(("motion_track", row.node, row.property.as_str()));
                let name = ui.interact(name_r, name_id, Sense::click());
                a11y::toggle(&name, &row.label, active);
                if name.clicked() {
                    app.ui.motion.active = Some((row.node, row.property.clone()));
                }
                let color = if live { t.text } else { t.text_secondary };
                let font = if active { semibold(widgets::CONTROL_FONT) } else { regular(widgets::CONTROL_FONT) };
                let value_w = ui.painter().layout_no_wrap(row.value.clone(), regular(11.0), t.text_secondary).size().x;
                ui.painter().text(pos2(name_r.max.x, r.center().y), Align2::RIGHT_CENTER, &row.value, regular(11.0), t.text_secondary);
                let shown = widgets::elide_font(ui, &row.name, (name_r.width() - 24.0 - value_w - 12.0).max(24.0), font.clone());
                ui.painter().text(pos2(name_r.min.x + 24.0, r.center().y), Align2::LEFT_CENTER, shown, font, color);
                let rm = ui.interact(remove_r, name_id.with("remove"), Sense::click());
                let rm_name = trf("Remove track {name}", &[("name", &row.label)]);
                a11y::button(&rm, &rm_name);
                // No cross on every row at rest: it fades in with the pointer over the row or the
                // keyboard on it (the button stays one for the keyboard and screen readers).
                let near = ui.rect_contains_pointer(r) || rm.has_focus() || name.has_focus() || active;
                let shown = crate::anim::fade(ui.ctx(), name_id.with("remove-shown"), near, crate::anim::HOVER_MS);
                if shown > 0.0 {
                    crate::anim::wash(ui, &rm, remove_r, CornerRadius::same(theme::RADIUS_CONTROL), t.hover);
                    icons::paint(ui.painter(), widgets::icon_glyph_rect(remove_r), Icon::Close, t.icon_secondary.gamma_multiply(shown));
                }
                if rm.clicked() && shown > 0.5 {
                    remove = Some((row.node, row.property.clone()));
                }
                // The time axis: a press scrubs and picks the track.
                let lane = shows(r);
                let bg = ui.interact(lane, name_id.with("lane"), Sense::CLICK | Sense::DRAG);
                if bg.is_pointer_button_down_on() || bg.dragged() {
                    app.ui.motion.active = Some((row.node, row.property.clone()));
                }
                scrub(app, axis, &bg, dur);
                if row.keys.len() > 1 {
                    let (a, b) = (row.keys[0].0, row.keys[row.keys.len() - 1].0);
                    let bar = Rect::from_min_max(
                        pos2(time_to_x(axis, dur, f64::from(a)), r.center().y - 1.0),
                        pos2(time_to_x(axis, dur, f64::from(b)), r.center().y + 1.0),
                    );
                    lane_painter.rect_filled(bar, CornerRadius::same(1), if live { t.border_strong } else { t.border });
                }
                for &(time, easing) in &row.keys {
                    let kr = KeyRef { node: row.node, property: row.property.clone(), time };
                    let x = time_to_x(axis, dur, f64::from(time));
                    let c = pos2(x, r.center().y);
                    // The keyframe's frame is 28 by 28 with the diamond in its middle.
                    let hit = Rect::from_center_size(c, vec2(KEY_FRAME, KEY_FRAME));
                    // A keyframe the zoom has scrolled out of view is not drawn or hit; one the
                    // keyboard moved to brings itself into view.
                    let hit = hit.intersect(shows(r));
                    if !hit.is_positive() {
                        if app.ui.motion.focus_key.as_ref() == Some(&kr) {
                            let at = (f64::from(time) / dur.max(1.0)) as f32 * axis.width();
                            app.ui.motion.pan = (at - view.width() / 2.0).max(0.0);
                        }
                        continue;
                    }
                    let id = Id::unique(("motion_key", row.node, row.property.as_str(), time));
                    let resp = ui.interact(hit, id, Sense::click_and_drag());
                    let selected = app.ui.motion.selected.as_ref() == Some(&kr);
                    let key_name = trf(
                        "{track}, keyframe at {time}, easing {easing}",
                        &[("track", &row.label), ("time", &fmt_time(f64::from(time))), ("easing", &easing.name())],
                    );
                    a11y::toggle(&resp, &key_name, selected);
                    if app.ui.motion.focus_key.as_ref() == Some(&kr) {
                        app.ui.motion.focus_key = None;
                        resp.request_focus();
                        app.ui.nav.keyboard = true;
                    }
                    // A keyframe picked with the pointer takes the keyboard too: the arrows with Alt, Delete and
                    // Cmd or Ctrl and D act on the keyframe that is selected.
                    if resp.clicked() || resp.drag_started() {
                        resp.request_focus();
                    }
                    if resp.clicked() || resp.drag_started() || resp.gained_focus() {
                        app.ui.motion.selected = Some(kr.clone());
                        app.ui.motion.active = Some((row.node, row.property.clone()));
                    }
                    if resp.drag_started() {
                        app.ui.motion.drag = Some(KeyDrag { key: kr.clone(), to: time });
                    }
                    if resp.dragged()
                        && let Some(pos) = resp.interact_pointer_pos()
                        && let Some(d) = app.ui.motion.drag.as_mut()
                        && d.key == kr
                    {
                        d.to = x_to_time(axis, dur, pos.x) as u32;
                    }
                    if resp.drag_stopped()
                        && let Some(d) = app.ui.motion.drag.take()
                        && d.key == kr
                        && d.to != time
                    {
                        move_key(app, clip.id, &kr, d.to);
                    }
                    if resp.has_focus() {
                        focus = true;
                        next_focus = key_keys(app, &ctx, clip, rows, ri, &kr);
                    }
                    // Neutral where there is a keyframe; violet with a contour (and a little larger)
                    // for the selected one, so the selection is not told by colour alone.
                    let drawn = if selected { 7.5 } else { 6.0 };
                    let (fill, edge) = if selected {
                        (t.motion, Stroke::new(2.0, t.text))
                    } else if live {
                        (t.icon, Stroke::new(1.0, t.panel))
                    } else {
                        (t.text_secondary, Stroke::new(1.0, t.panel))
                    };
                    diamond(&lane_painter, c, drawn, fill, edge);
                    if easing != Easing::Linear {
                        diamond(&lane_painter, c, drawn - 3.5, t.panel, Stroke::NONE);
                    }
                    a11y::ring_around(ui, Rect::from_center_size(c, vec2(20.0, 20.0)), &resp);
                    if let Some(d) = app.ui.motion.drag.as_ref().filter(|d| d.key == kr && d.to != time) {
                        let ghost = pos2(time_to_x(axis, dur, f64::from(d.to)), r.center().y);
                        diamond(&lane_painter, ghost, 6.0, t.motion, Stroke::new(1.0, t.text));
                    }
                }
            }
        });
    });
    if let Some((node, prop)) = remove {
        app.run("motion.track.remove", json!({"clip": clip.id, "node": node, "property": prop}));
    }
    if let Some(k) = next_focus {
        app.ui.motion.focus_key = Some(k);
    }
    focus
}

/// Move a keyframe to `to` ms (one undo step) and keep it selected.
fn move_key(app: &mut FigApp, clip: u64, key: &KeyRef, to: u32) {
    let done = app.run("motion.keyframe.move", json!({"clip": clip, "node": key.node, "property": key.property, "from": key.time, "to": to}));
    if done.is_some() {
        let moved = KeyRef { time: to, ..key.clone() };
        app.ui.motion.selected = Some(moved.clone());
        app.ui.motion.focus_key = Some(moved);
        app.toast(trf("Keyframe moved to {time}", &[("time", &fmt_time(f64::from(to)))]));
    }
}

/// Copy a keyframe to the playhead (a step on when the playhead is on it); the copy is selected.
fn duplicate_key(app: &mut FigApp, clip: &MotionClip, key: &KeyRef) {
    let at = app.ui.motion.playhead_ms(clip.duration);
    let to = if at == key.time { (key.time + STEP_COARSE as u32).min(clip.duration) } else { at };
    if to == key.time {
        return;
    }
    let done = app.run("motion.keyframe.duplicate", json!({"clip": clip.id, "node": key.node, "property": key.property, "time": key.time, "to": to}));
    if done.is_some() {
        let copy = KeyRef { time: to, ..key.clone() };
        app.ui.motion.selected = Some(copy.clone());
        app.ui.motion.focus_key = Some(copy);
        app.toast(trf("Keyframe copied to {time}", &[("time", &fmt_time(f64::from(to)))]));
    }
}

/// Take a keyframe away; nothing is selected after it.
fn delete_key(app: &mut FigApp, clip: u64, key: &KeyRef) {
    if app.run("motion.keyframe.delete", json!({"clip": clip, "node": key.node, "property": key.property, "time": key.time})).is_some() {
        app.toast(trf("Keyframe removed at {time}", &[("time", &fmt_time(f64::from(key.time)))]));
        app.ui.motion.selected = None;
    }
}

/// The keys of a focused keyframe: the arrows go to the neighbouring keyframes, Alt and an arrow
/// moves it (Shift: further), Delete removes it, Cmd or Ctrl and D copies it to the playhead, Enter
/// takes the playhead to it. Returns the keyframe the keyboard goes to, if another.
fn key_keys(app: &mut FigApp, ctx: &Context, clip: &MotionClip, rows: &[Row], row: usize, key: &KeyRef) -> Option<KeyRef> {
    let dur = clip.duration;
    let mut go = None;
    for (k, dir) in [(Key::ArrowLeft, -1_i64), (Key::ArrowRight, 1)] {
        while let Some(m) = take_key(ctx, k) {
            if m.alt {
                let step = (if m.shift { STEP_COARSE } else { STEP_FINE }) as i64;
                let to = (i64::from(key.time) + dir * step).clamp(0, i64::from(dur)) as u32;
                if to != key.time {
                    move_key(app, clip.id, key, to);
                }
            } else if let Some(r) = rows.get(row) {
                let next = if dir < 0 { r.keys.iter().rev().find(|(t, _)| *t < key.time) } else { r.keys.iter().find(|(t, _)| *t > key.time) };
                if let Some((t, _)) = next {
                    go = Some(KeyRef { time: *t, ..key.clone() });
                }
            }
        }
    }
    for (k, dir) in [(Key::ArrowUp, -1_i64), (Key::ArrowDown, 1)] {
        while take_key(ctx, k).is_some() {
            let to = row as i64 + dir;
            if let Some(r) = usize::try_from(to).ok().and_then(|i| rows.get(i)) {
                // The keyframe of that track nearest in time.
                let near = r.keys.iter().min_by_key(|(t, _)| i64::from(*t).abs_diff(i64::from(key.time)));
                if let Some((t, _)) = near {
                    go = Some(KeyRef { node: r.node, property: r.property.clone(), time: *t });
                }
            }
        }
    }
    for k in [Key::Delete, Key::Backspace] {
        while take_key(ctx, k).is_some() {
            delete_key(app, clip.id, key);
        }
    }
    while let Some(m) = take_key(ctx, Key::D) {
        if m.command {
            duplicate_key(app, clip, key);
        }
    }
    if take_key(ctx, Key::Enter).is_some() {
        app.ui.motion.jump(f64::from(key.time), dur, true);
    }
    if take_key(ctx, Key::Escape).is_some() {
        app.ui.nav.go(Region::Canvas);
    }
    go
}

/// The note for the files that cannot animate (SVG, PDF, images, .fig, ...), when the file has a clip.
fn loss_line(doc: &Document) -> Option<String> {
    let note = engine::loss(doc)?["note"].as_str()?.to_string();
    Some(format!("{} {note}", tr("Exports other than a still frame do not animate:")))
}

/// How high the foot is: one line, and the note on lines of its own below (it wraps; it is never
/// cut off, so the keyboard needs no hover to read it).
fn foot_height(ui: &Ui, width: f32, doc: &Document) -> f32 {
    let Some(note) = loss_line(doc) else { return FOOT_H };
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout(note, regular(11.0), t.text_secondary, (width - 24.0).max(80.0));
    FOOT_H + galley.size().y + 4.0
}

/// The foot: what the clip holds, what the preview shows, and under them what the exports leave out.
fn footer(ui: &mut Ui, foot: Rect, doc: &Document, clip: &MotionClip, preview: bool) {
    let t = Tokens::get(ui.ctx());
    ui.painter().hline(foot.x_range(), foot.min.y, Stroke::new(1.0, t.border));
    let line = Rect::from_min_size(foot.min, vec2(foot.width(), FOOT_H));
    // What the clip holds, at the left.
    let keys: usize = clip.tracks.iter().map(|k| k.keyframes.len()).sum();
    let summary =
        trf("{tracks} · {keyframes}", &[("tracks", &trn("{n} tracks", clip.tracks.len(), &[])), ("keyframes", &trn("{n} keyframes", keys, &[]))]);
    painted(
        ui,
        Id::unique("motion_footer_summary"),
        pos2(line.min.x + 12.0, line.center().y),
        Align2::LEFT_CENTER,
        &summary,
        regular(11.0),
        t.text_secondary,
    );
    let summary_w = ui.painter().layout_no_wrap(summary, regular(11.0), t.text_secondary).size().x;
    // What the preview shows, at the right: the room is what the summary leaves.
    let text = if preview {
        tr("The canvas shows the motion at the playhead. The layers keep their own values.")
    } else {
        tr("The canvas shows the layers' own values. Turn on Preview to see the motion.")
    };
    let room = (foot.width() - 24.0 - summary_w - 16.0).max(40.0);
    let shown = widgets::elide_font(ui, text, room, regular(11.0));
    let rect = ui.painter().text(pos2(line.max.x - 12.0, line.center().y), Align2::RIGHT_CENTER, &shown, regular(11.0), t.text_secondary);
    let resp = ui.interact(
        rect.union(Rect::from_min_size(pos2(rect.min.x, line.min.y + 2.0), vec2(rect.width(), FOOT_H - 4.0))),
        Id::unique("motion_footer"),
        Sense::hover(),
    );
    a11y::status(&resp, text, "");
    if shown != text {
        resp.on_hover_text(text);
    }
    if let Some(note) = loss_line(doc) {
        let galley = ui.painter().layout(note.clone(), regular(11.0), t.text_secondary, (foot.width() - 24.0).max(80.0));
        let at = pos2(foot.min.x + 12.0, line.max.y);
        let rect = Rect::from_min_size(at, galley.size());
        ui.painter().galley(at, galley, t.text_secondary);
        let resp = ui.interact(rect, Id::unique("motion_footer_loss"), Sense::hover());
        a11y::status(&resp, &note, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_reads_as_seconds_and_a_negative_or_missing_one_as_zero() {
        assert_eq!(fmt_time(1250.0), "1.250 s");
        assert_eq!(fmt_time(-3.0), "0.000 s");
        assert_eq!(fmt_time(f64::NAN), "0.000 s");
    }

    #[test]
    fn the_axis_maps_times_and_back_and_keeps_them_in_the_clip() {
        let axis = Rect::from_min_size(pos2(100.0, 0.0), vec2(400.0, 20.0));
        let x = time_to_x(axis, 2000.0, 500.0);
        assert!(x > axis.min.x && x < axis.max.x);
        assert_eq!(x_to_time(axis, 2000.0, x), 500.0);
        assert_eq!(x_to_time(axis, 2000.0, axis.min.x - 50.0), 0.0, "left of the start is the start");
        assert_eq!(x_to_time(axis, 2000.0, axis.max.x + 50.0), 2000.0, "right of the end is the end");
    }

    #[test]
    fn ticks_spread_out_as_the_axis_narrows() {
        assert!(tick_step(10_000.0, 200.0, 56.0) > tick_step(10_000.0, 2000.0, 56.0));
        assert!(tick_step(10_000.0, 2000.0, 56.0) * f64::from(2000.0_f32) / 10_000.0 >= 56.0, "ticks keep their distance");
    }

    #[test]
    fn the_playhead_stays_in_the_clip_and_a_scrub_turns_the_preview_on() {
        let mut m = MotionUi::default();
        m.jump(5000.0, 1000, true);
        assert_eq!(m.time, 1000.0);
        assert!(m.preview && m.live);
        m.jump(-4.0, 1000, false);
        assert_eq!((m.time, m.live), (0.0, false));
        assert_eq!(m.playhead_ms(1000), 0);
    }

    #[test]
    fn a_request_opens_picks_the_clip_and_moves_the_playhead_and_stopping_clears_the_preview() {
        let mut m = MotionUi::default();
        m.request(&json!({"on": null, "clip": 3, "time": 250.0}));
        assert!(m.open && m.focus_playhead);
        assert_eq!((m.clip, m.time, m.preview), (Some(3), 250.0, true));
        m.request(&json!({"on": false}));
        assert!(!m.open && !m.preview && !m.playing);
    }

    #[test]
    fn the_transition_into_a_keyframe_is_the_segment_from_the_one_before_it() {
        let keys = [(0, Easing::EaseIn), (400, Easing::Linear), (800, Easing::EaseOut)];
        // The easing of a segment lives on the keyframe it starts at: selecting 800 edits 400's.
        assert_eq!(segment_into(&keys, 800), Some((400, 800, Easing::Linear)));
        assert_eq!(segment_into(&keys, 400), Some((0, 400, Easing::EaseIn)));
        assert_eq!(segment_into(&keys, 0), None, "nothing leads into the first keyframe");
        assert_eq!(segment_into(&keys, 250), Some((0, 250, Easing::EaseIn)), "a time between two keyframes starts at the one before it");
    }

    #[test]
    fn values_read_in_the_unit_the_property_is_edited_in() {
        let half = MotionValue::Number(0.5);
        assert!(value_text(Some(MotionProp::Opacity), &half).starts_with("50"), "opacity is stored 0 to 1 and shown as a percentage");
        assert!(value_text(Some(MotionProp::X), &half).ends_with("px"));
        let (suffix, scale) = value_unit(Some(MotionProp::Opacity));
        assert_eq!(widgets::fmt_num(0.5 * scale), "50");
        assert!(suffix.contains('%'));
    }

    #[test]
    fn the_dock_is_as_tall_as_the_design_asks_unless_the_window_is_short() {
        assert_eq!(dock_height(2000.0), DOCK_H);
        assert!(dock_height(400.0) < DOCK_H, "a short window gets a shorter dock");
        assert!(dock_height(100.0) >= MIN_DOCK_H, "but one the controls still fit in");
    }
}
