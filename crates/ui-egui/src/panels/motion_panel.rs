//! The motion timeline (RSB-120): a panel at the bottom of the window that lists the tracks of a
//! motion clip with their keyframes on a time ruler, a playhead to scrub and play, and the easing of
//! the selected keyframe ([`crate::motion_easing`]).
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
    Align, Align2, Context, CornerRadius, Event, Frame, Id, Key, Layout, Modifiers, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, UiBuilder, pos2, vec2,
};
use reissbrett_doc::{Document, MotionClip, MotionProp, MotionTrackState, NodeId};
use reissbrett_engine::cmd::motion as engine;
use reissbrett_geom::Easing;
use serde_json::{Value, json};

use crate::a11y;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::motion_easing::{self, EasingUi, Target};
use crate::right::{menu_check, menu_item, menu_popup};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{self, FieldEdit, Lead};
use crate::{FigApp, a11y::Region};

/// The panel's height.
const PANEL_H: f32 = 232.0;
const HEADER_H: f32 = 34.0;
const RULER_H: f32 = 24.0;
const ROW_H: f32 = 24.0;
const FOOT_H: f32 = 22.0;
/// The track names' column.
const LABEL_W: f32 = 190.0;
/// The easing editor's column. It keeps its width whether or not a keyframe is selected, so
/// selecting one never moves the time axis under the pointer that is dragging a keyframe.
const EASING_W: f32 = 288.0;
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
    label: String,
    state: MotionTrackState,
    keys: Vec<(u32, Easing)>,
}

fn rows_of(doc: &Document, clip: &MotionClip) -> Vec<Row> {
    clip.tracks
        .iter()
        .map(|track| {
            let state = doc.motion_track_state(track);
            let prop = track.prop().map_or_else(|| track.property.clone(), |p| prop_label(p).to_string());
            let mut label = match doc.node(track.node) {
                Some(n) => format!("{} · {prop}", n.name),
                None => format!("{} · {prop}", tr("Layer missing")),
            };
            match state {
                MotionTrackState::Unsupported => label = format!("{label} ({})", tr("not supported by this version")),
                MotionTrackState::Inapplicable => label = format!("{label} ({})", tr("does not apply to this layer")),
                MotionTrackState::Live | MotionTrackState::Orphaned => {}
            }
            Row {
                node: track.node,
                property: track.property.clone(),
                label,
                state,
                keys: track.keyframes.iter().map(|k| (k.time, k.easing)).collect(),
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
    egui::Panel::bottom("motion_timeline")
        .resizable(false)
        .exact_size(PANEL_H)
        .frame(Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)))
        .show(ui, |ui| body(app, ui));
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

/// A small toggle button with a text label (Loop, Preview).
fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_string(), regular(11.0), if on { t.accent_text } else { t.text });
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    a11y::toggle(&resp, label, on);
    let fill = if on {
        t.selected_row
    } else if resp.hovered() {
        t.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(crate::theme::RADIUS_CONTROL),
        Stroke::new(1.0, if on { t.accent } else { t.border_strong }),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, if on { t.accent_text } else { t.text });
    resp
}

/// A keyframe's diamond centred on `c`.
fn diamond(painter: &Painter, c: Pos2, r: f32, fill: egui::Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)], fill, stroke));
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
    let rows = rows_of(&doc, &clip);
    let dur = f64::from(clip.duration);
    let selected = app.ui.motion.selected.clone();
    let foot = Rect::from_min_max(pos2(full.min.x, full.max.y - foot_height(ui, full.width(), &doc)), full.max);
    let right = full.max.x - EASING_W;
    let ruler = Rect::from_min_max(pos2(full.min.x + LABEL_W, header.max.y), pos2(right, header.max.y + RULER_H));
    let axis = Rect::from_min_max(pos2(ruler.min.x + 16.0, ruler.min.y), pos2((right - 16.0).max(ruler.min.x + 96.0), ruler.max.y));
    let rows_rect = Rect::from_min_max(pos2(full.min.x, ruler.max.y), pos2(right, foot.min.y));
    ui.painter().hline(egui::Rangef::new(full.min.x, right), ruler.max.y, Stroke::new(1.0, t.border));
    focus |= ruler_widget(app, ui, ruler, axis, &clip, &rows);
    focus |= rows_area(app, ui, rows_rect, axis, &clip, &rows);
    // The playhead over the ruler and, when there are tracks, the rows (an empty clip's guidance is
    // text the line would run through).
    let x = time_to_x(axis, dur, app.ui.motion.time);
    if (axis.min.x - 1.0..=axis.max.x + 1.0).contains(&x) {
        let line = Stroke::new(1.5, t.accent);
        let bottom = if rows.is_empty() { ruler.max.y } else { rows_rect.max.y };
        ui.painter().line_segment([pos2(x, ruler.max.y - 8.0), pos2(x, bottom)], line);
        // Below the ruler's labels, pointing at the tick it stands on.
        let tip = pos2(x, ruler.max.y);
        ui.painter().add(Shape::convex_polygon(vec![tip + vec2(-5.0, -8.0), tip + vec2(5.0, -8.0), tip], t.accent, Stroke::NONE));
    }
    let column = Rect::from_min_max(pos2(right, header.max.y + 4.0), pos2(full.max.x, foot.min.y));
    ui.painter().vline(right, egui::Rangef::new(header.max.y, foot.min.y), Stroke::new(1.0, t.border));
    easing_column(app, ui, column, &doc, &clip, selected.as_ref(), rows.is_empty());
    footer(ui, foot, &doc, app.ui.motion.preview);
    app.ui.motion.has_focus = focus || ctx.memory(|m| m.focused()).is_some_and(|f| focused_in(&ctx, f, full));
}

/// The easing column: the editor of the selected keyframe, or the hint to select one.
fn easing_column(app: &mut FigApp, ui: &mut Ui, column: Rect, doc: &Document, clip: &MotionClip, selected: Option<&KeyRef>, no_tracks: bool) {
    let key = selected.and_then(|sel| clip.track(sel.node, &sel.property)?.key_at(sel.time).map(|k| (sel, k.easing)));
    let Some((sel, current)) = key else {
        if !no_tracks {
            easing_hint(ui, column);
        }
        return;
    };
    let layer = doc.node(sel.node).map_or_else(|| tr("Layer missing").to_string(), |n| n.name.clone());
    let prop = MotionProp::from_path(&sel.property).map_or_else(|| sel.property.clone(), |p| prop_label(p).to_string());
    let name = trf("{property} of {layer} at {time}", &[("property", &prop), ("layer", &layer), ("time", &fmt_time(f64::from(sel.time)))]);
    let target = Target { clip: clip.id, node: sel.node, property: sel.property.clone(), time: sel.time, name };
    motion_easing::show(app, ui, column, &target, current);
}

/// What the easing column says while no keyframe is selected.
fn easing_hint(ui: &mut Ui, column: Rect) {
    let t = Tokens::get(ui.ctx());
    let text = tr("Select a keyframe to edit its easing.");
    let galley = ui.painter().layout(text.to_string(), regular(11.0), t.text_secondary, (column.width() - 24.0).max(80.0));
    let at = pos2(column.min.x + 12.0, column.min.y + 8.0);
    let resp = ui.interact(Rect::from_min_size(at, galley.size()), Id::unique("motion_easing_hint"), Sense::hover());
    a11y::label(&resp, text);
    ui.painter().galley(at, galley, t.text_secondary);
}

/// Whether the widget `id` is drawn inside `panel`.
fn focused_in(ctx: &Context, id: Id, panel: Rect) -> bool {
    ctx.read_response(id).is_some_and(|r| panel.intersects(r.rect))
}

/// The header: the clip, the transport, the time, the duration and the actions.
fn header_row(app: &mut FigApp, ui: &mut Ui, header: Rect, doc: &Document, clip: Option<&MotionClip>, focus: &mut bool) {
    let now = app.clock.now();
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(header.shrink2(vec2(8.0, 4.0))).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let Some(clip) = clip else {
            ui.label(egui::RichText::new(tr("Motion")).font(semibold(11.0)).color(Tokens::get(ui.ctx()).text));
            close_button(app, ui);
            return;
        };
        // The clip: its name (editable) and the menu of clips.
        let id = Id::unique("motion_clip_name");
        if let Some(name) = widgets::text_field_named(ui, id.with(clip.id), &clip.name, 130.0, tr("Clip name")) {
            app.run("motion.clip.rename", json!({"clip": clip.id, "name": name}));
        }
        let (rect, menu) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
        a11y::menu_button(&menu, tr("Motion clips"), a11y::menu_open(&menu));
        let t = Tokens::get(ui.ctx());
        if menu.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        }
        icons::paint(ui.painter(), widgets::icon_glyph_rect(rect), Icon::Chevron, t.icon);
        clip_menu(app, &menu, doc, clip);
        // The transport.
        let play = if app.ui.motion.playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
        if icons::button(ui, play.0, 24.0, app.ui.motion.playing, play.1).clicked() {
            app.ui.motion.play_or_pause(clip, now);
        }
        if widgets::button(ui, tr("Stop playback"), false, true).clicked() {
            app.ui.motion.stop();
            app.ui.motion.time = 0.0;
        }
        if chip(ui, tr("Loop"), clip.looping).clicked() {
            app.run("motion.clip.loop", json!({"clip": clip.id, "loop": !clip.looping}));
        }
        if chip(ui, tr("Preview"), app.ui.motion.preview).clicked() {
            let m = &mut app.ui.motion;
            m.preview = !m.preview;
            if !m.preview {
                m.playing = false;
                m.play = None;
            }
        }
        // The time, read out while the keyboard moves it.
        let time = trf("{time} of {duration}", &[("time", &fmt_time(app.ui.motion.time)), ("duration", &fmt_time(f64::from(clip.duration)))]);
        let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 24.0), Sense::hover());
        if app.ui.motion.live {
            a11y::live_status(&resp, &time);
        } else {
            a11y::status(&resp, &time, "");
        }
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, &time, semibold(11.0), t.text);
        // The duration.
        let edit = widgets::number_field(ui, id.with("duration"), Lead::Named(tr("Duration")), Some(f64::from(clip.duration)), " ms", 84.0, 100.0);
        if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, true)) = edit {
            app.run("motion.clip.duration", json!({"clip": clip.id, "duration": v.round()}));
        }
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
        close_button(app, ui);
    });
}

fn close_button(app: &mut FigApp, ui: &mut Ui) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if icons::button(ui, Icon::Close, 24.0, false, tr("Close motion timeline")).clicked() {
            app.run("view.motion", json!({"on": false}));
        }
    });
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

/// What the panel says when there is nothing to show: no clip yet, or a clip without keyframes.
fn empty_state(app: &mut FigApp, ui: &mut Ui, area: Rect, no_clip: bool) {
    let t = Tokens::get(ui.ctx());
    let text = if no_clip {
        tr("This file has no motion clip yet. A clip animates properties of layers over time with keyframes.")
    } else {
        tr("This clip has no keyframes yet. Select a layer, then use the diamond next to a property in the Motion section of the Design panel.")
    };
    let galley = ui.painter().layout(text.to_string(), regular(11.0), t.text_secondary, (area.width() - 32.0).max(80.0));
    let at = pos2(area.min.x + 16.0, area.min.y + 16.0);
    let h = galley.size().y;
    // A screen reader reads the guidance too: the painted text has a node of its own.
    let resp = ui.interact(Rect::from_min_size(at, galley.size()), Id::unique("motion_empty_state"), Sense::hover());
    a11y::label(&resp, text);
    ui.painter().galley(at, galley, t.text_secondary);
    if no_clip {
        let r = Rect::from_min_size(at + vec2(0.0, h + 10.0), vec2(120.0, 24.0));
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            if widgets::button(ui, tr("New clip"), true, true).clicked() {
                new_clip(app);
            }
        });
    }
}

/// The ruler: ticks, and the playhead's slider (a press or drag scrubs; the keys move it).
fn ruler_widget(app: &mut FigApp, ui: &mut Ui, ruler: Rect, axis: Rect, clip: &MotionClip, rows: &[Row]) -> bool {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let dur = f64::from(clip.duration);
    let step = tick_step(dur, axis.width(), 56.0);
    let mut at = 0.0;
    while at <= dur + 0.5 {
        let x = time_to_x(axis, dur, at);
        ui.painter().vline(x, egui::Rangef::new(ruler.max.y - 6.0, ruler.max.y), Stroke::new(1.0, t.border_strong));
        let label = if step >= 1000.0 { format!("{} s", (at / 1000.0).round() as u64) } else { format!("{:.2} s", at / 1000.0) };
        // The label at the end of the axis stands left of its tick: to the right it would run past the ruler.
        let (anchor, dx) = if x + 40.0 > ruler.max.x { (Align2::RIGHT_TOP, -3.0) } else { (Align2::LEFT_TOP, 3.0) };
        ui.painter().text(pos2(x + dx, ruler.min.y + 2.0), anchor, label, regular(10.0), t.text_secondary);
        at += step;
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

/// The track rows: their names, and the keyframes on the time axis. Returns whether a control in
/// them has the keyboard.
fn rows_area(app: &mut FigApp, ui: &mut Ui, rect: Rect, axis: Rect, clip: &MotionClip, rows: &[Row]) -> bool {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let dur = f64::from(clip.duration);
    if rows.is_empty() {
        empty_state(app, ui, rect, false);
        return false;
    }
    let mut focus = false;
    let mut remove: Option<(NodeId, String)> = None;
    let mut next_focus: Option<KeyRef> = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::vertical().id_salt("motion_rows").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            a11y::container(ui, Role::Group, tr("Tracks"));
            for (ri, row) in rows.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(rect.width(), ROW_H), Sense::hover());
                let active = app.ui.motion.active.as_ref().is_some_and(|(n, p)| *n == row.node && *p == row.property);
                let live = row.state == MotionTrackState::Live;
                if active {
                    ui.painter().rect_filled(r, CornerRadius::ZERO, t.selected_row_child);
                }
                ui.painter().hline(r.x_range(), r.max.y, Stroke::new(1.0, t.border));
                // The name, and the button that takes the track away.
                let remove_r = Rect::from_min_size(pos2(r.min.x + LABEL_W - 28.0, r.min.y), vec2(24.0, ROW_H));
                let name_r = Rect::from_min_max(r.min, pos2(remove_r.min.x, r.max.y));
                let name_id = Id::unique(("motion_track", row.node, row.property.as_str()));
                let name = ui.interact(name_r, name_id, Sense::click());
                a11y::toggle(&name, &row.label, active);
                if name.clicked() {
                    app.ui.motion.active = Some((row.node, row.property.clone()));
                }
                let color = if live { t.text } else { t.text_secondary };
                let shown = widgets::elide(ui, &row.label, name_r.width() - 16.0);
                ui.painter().text(pos2(name_r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, shown, regular(11.0), color);
                let rm = ui.interact(remove_r, name_id.with("remove"), Sense::click());
                let rm_name = trf("Remove track {name}", &[("name", &row.label)]);
                a11y::button(&rm, &rm_name);
                if rm.hovered() {
                    ui.painter().rect_filled(remove_r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
                }
                icons::paint(ui.painter(), widgets::icon_glyph_rect(remove_r), Icon::Close, t.icon_secondary);
                if rm.clicked() {
                    remove = Some((row.node, row.property.clone()));
                }
                // The time axis: a press scrubs and picks the track.
                let lane = Rect::from_min_max(pos2(axis.min.x - 12.0, r.min.y), pos2(axis.max.x + 12.0, r.max.y));
                let bg = ui.interact(lane, name_id.with("lane"), Sense::CLICK | Sense::DRAG);
                if bg.is_pointer_button_down_on() || bg.dragged() {
                    app.ui.motion.active = Some((row.node, row.property.clone()));
                }
                scrub(app, axis, &bg, dur);
                if row.keys.len() > 1 {
                    let (a, b) = (row.keys[0].0, row.keys[row.keys.len() - 1].0);
                    let bar = Rect::from_min_max(
                        pos2(time_to_x(axis, dur, f64::from(a)), r.center().y - 1.5),
                        pos2(time_to_x(axis, dur, f64::from(b)), r.center().y + 1.5),
                    );
                    ui.painter().rect_filled(bar, CornerRadius::same(1), if live { t.border_strong } else { t.border });
                }
                for &(time, easing) in &row.keys {
                    let kr = KeyRef { node: row.node, property: row.property.clone(), time };
                    let x = time_to_x(axis, dur, f64::from(time));
                    let c = pos2(x, r.center().y);
                    let hit = Rect::from_center_size(c, vec2(24.0, ROW_H));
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
                    let drawn = if selected { 7.0 } else { 5.5 };
                    let (fill, edge) = if selected {
                        (t.accent, Stroke::new(2.0, t.text))
                    } else if live {
                        (t.icon, Stroke::new(1.0, t.panel))
                    } else {
                        (t.text_secondary, Stroke::new(1.0, t.panel))
                    };
                    diamond(ui.painter(), c, drawn, fill, edge);
                    if easing != Easing::Linear {
                        diamond(ui.painter(), c, drawn - 3.5, t.panel, Stroke::NONE);
                    }
                    a11y::ring_around(ui, Rect::from_center_size(c, vec2(18.0, 18.0)), &resp);
                    if let Some(d) = app.ui.motion.drag.as_ref().filter(|d| d.key == kr && d.to != time) {
                        let ghost = pos2(time_to_x(axis, dur, f64::from(d.to)), r.center().y);
                        diamond(ui.painter(), ghost, 5.5, t.accent, Stroke::new(1.0, t.text));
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
            if app.run("motion.keyframe.delete", json!({"clip": clip.id, "node": key.node, "property": key.property, "time": key.time})).is_some() {
                app.toast(trf("Keyframe removed at {time}", &[("time", &fmt_time(f64::from(key.time)))]));
                app.ui.motion.selected = None;
            }
        }
    }
    while let Some(m) = take_key(ctx, Key::D) {
        if m.command {
            let at = app.ui.motion.playhead_ms(dur);
            // At its own time the copy goes a step on.
            let to = if at == key.time { (key.time + STEP_COARSE as u32).min(dur) } else { at };
            if to != key.time {
                let done = app.run(
                    "motion.keyframe.duplicate",
                    json!({"clip": clip.id, "node": key.node, "property": key.property, "time": key.time, "to": to}),
                );
                if done.is_some() {
                    let copy = KeyRef { time: to, ..key.clone() };
                    app.ui.motion.selected = Some(copy.clone());
                    app.ui.motion.focus_key = Some(copy);
                    app.toast(trf("Keyframe copied to {time}", &[("time", &fmt_time(f64::from(to)))]));
                }
            }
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
    let galley = ui.painter().layout(note, regular(10.0), t.text_secondary, (width - 24.0).max(80.0));
    FOOT_H + galley.size().y + 4.0
}

/// The foot: what the preview shows, and under it what the exports leave out.
fn footer(ui: &mut Ui, foot: Rect, doc: &Document, preview: bool) {
    let t = Tokens::get(ui.ctx());
    ui.painter().hline(foot.x_range(), foot.min.y, Stroke::new(1.0, t.border));
    let text = if preview {
        tr("The canvas shows the motion at the playhead. The layers keep their own values.")
    } else {
        tr("The canvas shows the layers' own values. Turn on Preview to see the motion.")
    };
    let shown = widgets::elide(ui, text, foot.width() - 24.0);
    let line = Rect::from_min_size(foot.min, vec2(foot.width(), FOOT_H));
    let rect = ui.painter().text(pos2(line.min.x + 12.0, line.center().y), Align2::LEFT_CENTER, &shown, regular(10.0), t.text_secondary);
    let resp = ui.interact(rect.union(line.shrink2(vec2(0.0, 2.0))), Id::unique("motion_footer"), Sense::hover());
    a11y::status(&resp, text, "");
    if shown != text {
        resp.on_hover_text(text);
    }
    if let Some(note) = loss_line(doc) {
        let galley = ui.painter().layout(note.clone(), regular(10.0), t.text_secondary, (foot.width() - 24.0).max(80.0));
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
}
