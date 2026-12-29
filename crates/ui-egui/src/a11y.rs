//! Accessibility: names, roles and states for the custom-painted widgets (the AccessKit tree a
//! screen reader reads), and the keyboard navigation mode.
//!
//! Keyboard navigation: F6 / Shift+F6 move the keyboard between the regions of the window (the
//! toolbar, the layers panel, the canvas, the properties panel and the top bar); Tab / Shift+Tab follow the
//! framework's one Tab order over every control the window draws, across regions; Enter or Space
//! activate the control; the arrows move along the toolbar and through the layer rows; a menu or
//! flyout opened from the keyboard takes it, and gives it back to its button when it closes; a press
//! on the canvas, Escape, and a file that opens or comes to the front give the canvas the keyboard,
//! where every shortcut works as usual (Tab selects the next layer). A focus ring shows the control
//! with the keyboard until the next pointer press.
//!
//! The regions' controls come from what the last frame drew (egui keeps every widget's rectangle
//! and sense), so panels don't register their controls. Widget names are only built while a screen
//! reader asks for the tree (egui runs the node writers only then).
//!
//! Locking: egui runs the node writers (`accesskit_node_builder`) and the `ctx.data`, `ctx.input`,
//! `ctx.memory` and `ctx.viewport` closures with its context locked. Nothing in them may call the
//! context again (a nested call deadlocks; debug builds panic after 10 s): read what they need
//! first, as everything here does (`a11y_tests` runs every path with the tree on).

use craft_ui::runtime::overlay::{self, OpenFilter};
use egui::accesskit::{self, Role, Toggled};
use egui::{Context, CornerRadius, Event, FocusDirection, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Response, Stroke, StrokeKind, Ui};
use reissbrett_engine::keymap;

use crate::FigApp;
use crate::i18n::tr;
use crate::theme::Tokens;

/// The commands F6 and Shift+F6 are bound to.
pub const NEXT_REGION: &str = "view.nextRegion";
pub const PREVIOUS_REGION: &str = "view.previousRegion";

/// A part of the window F6 moves the keyboard to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Region {
    Toolbar,
    Layers,
    #[default]
    Canvas,
    Properties,
    /// The tabs and the global actions. A press on it leaves the keyboard where it was.
    Topbar,
}

impl Region {
    /// In F6 order.
    pub const ALL: [Region; 5] = [Region::Toolbar, Region::Layers, Region::Canvas, Region::Properties, Region::Topbar];

    pub fn id(self) -> &'static str {
        match self {
            Region::Toolbar => "toolbar",
            Region::Layers => "layers",
            Region::Canvas => "canvas",
            Region::Properties => "properties",
            Region::Topbar => "topbar",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id().eq_ignore_ascii_case(s))
    }

    fn index(self) -> usize {
        self as usize
    }

    /// This region's entry of a per-region array.
    fn of<T>(self, a: &[T; 5]) -> &T {
        let [t, l, c, p, b] = a;
        match self {
            Region::Toolbar => t,
            Region::Layers => l,
            Region::Canvas => c,
            Region::Properties => p,
            Region::Topbar => b,
        }
    }

    fn of_mut<T>(self, a: &mut [T; 5]) -> &mut T {
        let [t, l, c, p, b] = a;
        match self {
            Region::Toolbar => t,
            Region::Layers => l,
            Region::Canvas => c,
            Region::Properties => p,
            Region::Topbar => b,
        }
    }
}

/// What a frame drew that the next frame's keyboard navigation needs.
#[derive(Clone, Copy, Default)]
struct Drawn {
    /// Where each region is (None: not shown).
    rects: [Option<Rect>; 5],
    /// The control F6 lands on in each region (the active tool, the selected layer's row).
    preferred: [Option<Id>; 5],
    /// The canvas widget.
    canvas: Option<Id>,
    /// An open popup the app draws itself: (the control that opened it, the popup's area id).
    popup: Option<(Id, Id)>,
    /// A layer row had the keyboard.
    row_focused: bool,
}

/// Where the keyboard goes on the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Move {
    /// By this many regions (F6, Shift+F6).
    Step(i32),
    /// To this region.
    To(Region),
}

/// Keyboard navigation state (in [`crate::UiState`]).
#[derive(Default)]
pub struct Nav {
    /// The region with the keyboard.
    pub region: Region,
    /// Keyboard mode: the keyboard moved the focus since the last pointer press (the ring shows).
    pub keyboard: bool,
    last: Drawn,
    next: Drawn,
    pending: Option<Move>,
    /// Frames left to give the selected layer's row the keyboard (the arrows moved the selection,
    /// and its row may only be laid out a frame later).
    refocus: u8,
    /// The control that opened the popup the keyboard went into, and the popup's layer.
    opener: Option<(Id, LayerId)>,
    /// A control the keyboard moved to: the properties panel scrolls it into view.
    scroll_to: Option<Id>,
    /// The file the canvas last showed (its uid).
    shown: Option<u64>,
    /// A file opened or came to the front, and its canvas has yet to ask for the keyboard.
    wants_canvas: bool,
    /// What had the keyboard as the last frame ended; the outer none is a last frame with no
    /// regions (the home screen, the presenter).
    focus_at_end: Option<Option<Id>>,
}

impl Nav {
    /// Move the keyboard `step` regions on (`view.nextRegion` / `view.previousRegion`).
    pub fn step(&mut self, step: i32) {
        self.pending = Some(match self.pending {
            Some(Move::Step(s)) => Move::Step(s.saturating_add(step)),
            _ => Move::Step(step),
        });
    }

    /// Give `region` the keyboard (control channel `ui.set {focusRegion}`).
    pub fn go(&mut self, region: Region) {
        self.pending = Some(Move::To(region));
    }

    /// The region the point `p` is in (the toolbar floats over the canvas; the side panels scroll,
    /// so a control scrolled below a panel's bottom still belongs to it).
    fn region_at(&self, p: Pos2) -> Option<Region> {
        let rect = |r: Region| *r.of(&self.last.rects);
        for r in [Region::Toolbar, Region::Topbar] {
            if rect(r).is_some_and(|rect| rect.contains(p)) {
                return Some(r);
            }
        }
        for r in [Region::Layers, Region::Properties] {
            if rect(r).is_some_and(|rect| rect.x_range().contains(p.x) && p.y >= rect.min.y) {
                return Some(r);
            }
        }
        rect(Region::Canvas).filter(|r| r.contains(p)).map(|_| Region::Canvas)
    }

    fn shown(&self, r: Region) -> bool {
        r == Region::Canvas || r.of(&self.last.rects).is_some()
    }
}

// ---------------------------------------------------------------------------------------------
// What the panels tell navigation while they draw.

/// `ui` draws (part of) `region` this frame; it is also a container named `label` for screen
/// readers. Call it before the region's widgets.
pub fn region(nav: &mut Nav, ui: &Ui, region: Region, role: Role, label: &str) {
    area(nav, region, ui.max_rect());
    container(ui, role, label);
}

/// `region` covers `rect` this frame (added to what it already covers).
pub fn area(nav: &mut Nav, region: Region, rect: Rect) {
    let slot = region.of_mut(&mut nav.next.rects);
    *slot = Some(slot.map_or(rect, |s| s.union(rect)));
}

/// A container node named `label` holding `ui`'s widgets (call before them).
pub fn container(ui: &Ui, role: Role, label: &str) {
    let r = ui.max_rect();
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_role(role);
        n.set_label(label);
        n.set_bounds(bounds(r));
    });
}

/// `ui`'s container node covers `rect` (a container smaller than its `Ui`: the toolbar).
pub fn container_bounds(ui: &Ui, rect: Rect) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| n.set_bounds(bounds(rect)));
}

/// F6 into `region` lands on `id` (the active tool, the selected layer's row).
pub fn prefer(nav: &mut Nav, region: Region, id: Id) {
    *region.of_mut(&mut nav.next.preferred) = Some(id);
}

/// The canvas widget: a press on it, F6 and Escape give it the keyboard (shortcuts keep working
/// while it has it); screen readers read it as "Canvas" with `describe()` (what is selected) as its
/// description.
pub fn canvas(nav: &mut Nav, resp: &Response, describe: impl FnOnce() -> String) {
    nav.next.canvas = Some(resp.id);
    area(nav, Region::Canvas, resp.rect);
    shared(&resp.ctx, |s| s.canvas = Some(resp.id));
    canvas_keys(&resp.ctx, resp.id);
    node(resp, tr("Canvas"), |n| {
        n.set_role(Role::Group);
        n.set_description(describe());
    });
}

/// While the canvas has the keyboard, Escape is a shortcut there.
fn canvas_keys(ctx: &Context, canvas: Id) {
    ctx.memory_mut(|m| m.set_focus_lock_filter(canvas, egui::EventFilter { escape: true, ..Default::default() }));
}

/// An open popup drawn by the app itself (egui `Area` `area`), opened from `opener`: a keyboard
/// user who opened it moves into it.
pub fn popup(nav: &mut Nav, opener: Id, area: Id) {
    nav.next.popup = Some((opener, area));
}

/// A layer row: while it has the keyboard, the arrows move through the layers.
pub fn layer_row(nav: &mut Nav, resp: &Response) {
    if resp.has_focus() {
        nav.next.row_focused = true;
    }
}

/// The properties panel's scroll area: scroll the control the keyboard just moved to into view.
/// Call at the end of the scroll area's contents.
pub fn scroll_focus(nav: &mut Nav, ui: &Ui) {
    if let Some(id) = nav.scroll_to.take()
        && let Some(r) = ui.ctx().read_response(id)
        && nav.region_at(r.rect.center()) == Some(Region::Properties)
        && !ui.clip_rect().contains_rect(r.rect)
    {
        r.scroll_to_me(None);
    }
}

// ---------------------------------------------------------------------------------------------
// State the widget helpers read from the context (they only see a `Ui` or a `Response`).

#[derive(Clone, Default)]
struct Shared {
    canvas: Option<Id>,
    /// A control that belongs to the canvas (the text size handle's slider) and drawn this frame:
    /// with the keyboard on it the canvas shortcuts (undo, Escape, Delete) stay on.
    canvas_companion: Option<Id>,
    /// The headers of the context cards drawn this frame, in drawing order: F6 on the canvas goes
    /// through them (after the companion) before it leaves for the next region.
    card_stops: Vec<Id>,
    keyboard: bool,
    /// The focused widget showed its focus itself this frame (no ring needed).
    ring: Option<Id>,
    /// The focused widget's ring goes round this rectangle (clipped to the second) instead of the
    /// widget: a control made of several widgets, a row whose visible part is inset.
    ring_rect: Option<(Id, Rect, Rect)>,
    /// The corner radius of the focused widget's ring, where it isn't the controls' own (a pill).
    ring_radius: Option<(Id, u8)>,
    /// The focused control's name (`ui.inspect` › `focus.control`).
    name: String,
    /// `ui.inspect {a11y}` asked for the tree: it is built at the end of every frame from now on.
    tree_on: bool,
    /// The tree of the last frame that built one (see [`tree`]), and the name it gives the control
    /// with the keyboard.
    tree: Option<serde_json::Value>,
    tree_focus: String,
}

/// Run `f` on the running window's temporary `Shared` accessibility state.
fn shared<R>(ctx: &Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    let id = Id::unique(("reissbrett_a11y", ctx.viewport_id()));
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(id)))
}

/// The canvas's widget id, once it has been drawn.
pub fn canvas_id(ctx: &Context) -> Option<Id> {
    shared(ctx, |s| s.canvas)
}

/// `resp` is a control that belongs to the canvas (it draws and steps something on it, as the text
/// size handle's slider does): call it each frame it is drawn. While it has the keyboard the
/// canvas shortcuts stay on, so a step made from it can be undone from it.
pub fn canvas_companion(resp: &Response) {
    shared(&resp.ctx, |s| s.canvas_companion = Some(resp.id));
}

/// `resp` is the header of a context card on the canvas: call it each frame it is drawn. F6 on the
/// canvas stops on each card header in turn (Shift+F6 goes back), so a card is reachable by keyboard
/// without Show on canvas. Unlike a companion, a card header keeps the canvas shortcuts off.
pub fn card_stop(resp: &Response) {
    shared(&resp.ctx, |s| s.card_stops.push(resp.id));
}

/// Whether a widget other than the canvas has the keyboard (a field, a focused button): the
/// canvas shortcuts stay off then. The canvas and its companions (see [`canvas_companion`]) don't count.
pub fn field_focused(ctx: &Context) -> bool {
    let (canvas, companion) = shared(ctx, |s| (s.canvas, s.canvas_companion));
    ctx.memory(|m| m.focused()).is_some_and(|f| Some(f) != canvas && Some(f) != companion)
}

/// The name of the control with the keyboard (empty when unnamed or nothing has it).
pub fn focused_name(ctx: &Context) -> String {
    if ctx.memory(|m| m.focused()).is_none() {
        return String::new();
    }
    // A control that did not name itself as it drew still has its name in the tree, once asked for.
    shared(ctx, |s| if s.name.is_empty() { s.tree_focus.clone() } else { s.name.clone() })
}

/// The screen-reader tree of the last frame, for `ui.inspect {a11y: true}`: `{focus, nodes}` with
/// each node's role, name, description, value, states and bounds, in reading order with its depth.
/// The tree is only built while something asks for it, so the first call switches it on for the
/// rest of the session (the same tree a running screen reader gets) and answers `{pending: true}`;
/// the next frame has it.
pub fn tree(ctx: &Context) -> serde_json::Value {
    ctx.enable_accesskit();
    ctx.request_repaint();
    shared(ctx, |s| {
        s.tree_on = true;
        s.tree.clone()
    })
    .unwrap_or_else(|| serde_json::json!({"pending": true, "note": "the tree is switched on; ask again after the next frame"}))
}

/// The most nodes `ui.inspect {a11y}` lists.
const TREE_MAX: usize = 3000;

/// At the end of a frame, while the tree is wanted: keep what this frame's tree holds.
fn snapshot(ctx: &Context) {
    let focused = ctx.memory(|m| m.focused());
    let list: Option<Vec<(Id, Option<Id>, accesskit::Node)>> = ctx.viewport(|v| {
        let state = v.this_pass.accesskit_state.as_ref()?;
        Some(state.created.iter().filter_map(|id| Some((*id, state.parent_map.get(id).copied(), state.nodes.get(id)?.clone()))).collect())
    });
    let Some(list) = list else { return };
    let (tree, focus) = tree_json(&list, focused);
    shared(ctx, |s| {
        s.tree = Some(tree);
        s.tree_focus = focus;
    });
}

/// Whether a node says anything: a name, a value, a description or a role of its own.
fn informative(n: &accesskit::Node) -> bool {
    n.label().is_some() || n.value().is_some() || n.description().is_some() || !matches!(n.role(), Role::GenericContainer | Role::Unknown)
}

/// The JSON of `list` (node, its parent, creation order) and the name of the focused node. Nodes
/// that say nothing are left out and their children move up.
fn tree_json(list: &[(Id, Option<Id>, accesskit::Node)], focused: Option<Id>) -> (serde_json::Value, String) {
    use serde_json::{Value, json};
    let kept: std::collections::HashMap<Id, bool> = list.iter().map(|(id, _, n)| (*id, informative(n) || Some(*id) == focused)).collect();
    let parents: std::collections::HashMap<Id, Id> = list.iter().filter_map(|(id, p, _)| Some((*id, (*p)?))).collect();
    let depth = |id: Id| {
        let (mut d, mut at) = (0, id);
        while let Some(p) = parents.get(&at).copied().filter(|_| d < 32) {
            d += usize::from(kept.get(&p).copied().unwrap_or(false));
            at = p;
        }
        d
    };
    let mut focus_name = String::new();
    let mut focus = Value::Null;
    let mut nodes = Vec::new();
    let mut truncated = false;
    for (id, _, n) in list.iter().filter(|(id, ..)| kept.get(id).copied().unwrap_or(false)) {
        if nodes.len() >= TREE_MAX {
            truncated = true;
            break;
        }
        let mut o = serde_json::Map::new();
        o.insert("role".into(), json!(format!("{:?}", n.role())));
        o.insert("depth".into(), json!(depth(*id)));
        for (key, v) in [("name", n.label()), ("description", n.description()), ("value", n.value()), ("key", n.keyboard_shortcut())] {
            if let Some(v) = v.filter(|v| !v.is_empty()) {
                o.insert(key.into(), json!(v));
            }
        }
        if let Some(v) = n.numeric_value() {
            o.insert("number".into(), json!(v));
        }
        if let Some(v) = n.toggled() {
            o.insert("toggled".into(), json!(format!("{v:?}")));
        }
        for (key, v) in [("expanded", n.is_expanded()), ("selected", n.is_selected())] {
            if let Some(v) = v {
                o.insert(key.into(), json!(v));
            }
        }
        if let Some(v) = n.has_popup() {
            o.insert("popup".into(), json!(format!("{v:?}")));
        }
        if let Some(v) = n.level() {
            o.insert("level".into(), json!(v));
        }
        if n.is_disabled() {
            o.insert("disabled".into(), json!(true));
        }
        if let Some(b) = n.bounds() {
            o.insert("bounds".into(), json!([b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0]));
        }
        if Some(*id) == focused {
            o.insert("focused".into(), json!(true));
            focus_name = n.label().unwrap_or_default().to_owned();
            focus = json!({"role": format!("{:?}", n.role()), "name": focus_name});
        }
        nodes.push(Value::Object(o));
    }
    (json!({"focus": focus, "count": nodes.len(), "truncated": truncated, "nodes": nodes}), focus_name)
}

/// Whether a screen reader reads the tree this frame: spelled-out values (colours, zoom) are only
/// built then.
pub fn active(ctx: &Context) -> bool {
    ctx.viewport(|v| v.this_pass.accesskit_state.is_some())
}

/// Keyboard mode is on (the focus ring shows).
pub fn keyboard(ctx: &Context) -> bool {
    shared(ctx, |s| s.keyboard)
}

// ---------------------------------------------------------------------------------------------
// Frame hooks.

/// Before the panels draw: pointer presses, the focused control's region, and the navigation
/// keys (F6, arrows, Escape), which are taken out of the input when they move the keyboard.
pub fn begin(app: &mut FigApp, ctx: &Context) {
    app.ui.nav.last = std::mem::take(&mut app.ui.nav.next);
    keys(app, ctx);
    let keyboard = app.ui.nav.keyboard;
    shared(ctx, |s| {
        s.keyboard = keyboard;
        s.ring = None;
        s.ring_rect = None;
        s.ring_radius = None;
        s.canvas_companion = None;
        s.card_stops.clear();
        // Written again by the focused control as it draws.
        s.name.clear();
    });
}

/// The canvas's extra stops (the text size handle's slider, drawn last frame, then the context
/// card headers) are stops of their own between the canvas and the next region: F6 on the canvas
/// goes into the first, F6 on a stop goes to the next one, Shift+F6 goes one back to the canvas.
/// True when `mv` did that.
fn into_companion(app: &mut FigApp, ctx: &Context, mv: Move, focused: Option<Id>) -> bool {
    let (companion, cards) = shared(ctx, |s| (s.canvas_companion, s.card_stops.clone()));
    let Some(canvas) = app.ui.nav.last.canvas.filter(|_| app.ui.nav.region == Region::Canvas) else { return false };
    let chain: Vec<Id> = std::iter::once(canvas).chain(companion).chain(cards).collect();
    let Some(at) = focused.and_then(|f| chain.iter().position(|c| *c == f)) else { return false };
    let to = match mv {
        Move::Step(1) => chain.get(at + 1),
        Move::Step(-1) => at.checked_sub(1).and_then(|i| chain.get(i)),
        _ => None,
    };
    let Some(to) = to.copied() else { return false };
    ctx.memory_mut(|m| {
        m.move_focus(FocusDirection::None);
        m.request_focus(to);
    });
    app.ui.nav.keyboard = true;
    ctx.request_repaint();
    true
}

fn keys(app: &mut FigApp, ctx: &Context) {
    // A press hides the ring, and the keyboard goes to the region pressed in.
    let press = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    if let Some(p) = press {
        let nav = &mut app.ui.nav;
        nav.keyboard = false;
        nav.opener = None;
        nav.refocus = 0;
        if ctx.layer_id_at(p).is_none_or(|l| l == LayerId::background())
            && let Some(r) = nav.region_at(p).filter(|r| *r != Region::Topbar)
        {
            nav.region = r;
        }
    }
    let focused = ctx.memory(|m| m.focused());
    let at_end = app.ui.nav.focus_at_end.take();
    let widget = focused.and_then(|id| last_widget(ctx, id));
    let on_background = widget.is_none_or(|w| w.layer_id == LayerId::background());
    // The control with the keyboard decides the region (a click into a field, a Tab in a panel);
    // a press elsewhere takes the keyboard from it later this frame.
    if let Some(w) = widget.filter(|_| on_background && press.is_none())
        && let Some(r) = app.ui.nav.region_at(w.rect.center())
    {
        app.ui.nav.region = r;
    }
    // Tab or Shift+Tab inside a window of its own (a dialog, a floating window) moves egui's focus
    // there and has to show the ring as it does in the panels. The runtime takes the key out of
    // egui's input before the frame, so this goes by the focus: it left one control of the window
    // for another one, and no press and no code of the app did it (the app moves the keyboard
    // into a window from outside it, which is another layer).
    if press.is_none()
        && !on_background
        && let (Some(Some(before)), Some(now)) = (at_end, widget)
        && Some(before) != focused
        && last_widget(ctx, before).is_some_and(|w| w.layer_id == now.layer_id)
    {
        app.ui.nav.keyboard = true;
    }
    // Dialogs, the Actions palette and the presenter keep egui's own keyboard handling.
    if blocked(app) {
        app.ui.nav.pending = None;
        return;
    }
    if widget.is_some() && on_background && press.is_none() {
        tabbed(&mut app.ui.nav, ctx, at_end, focused);
    }
    // F6 / Shift+F6 (and the commands they run).
    if let Some((id, key, m)) = binding_pressed(ctx, &[NEXT_REGION, PREVIOUS_REGION]) {
        ctx.input_mut(|i| i.consume_key(m, key));
        app.ui.nav.step(if id == NEXT_REGION { 1 } else { -1 });
    }
    if let Some(mv) = app.ui.nav.pending.take() {
        if into_companion(app, ctx, mv, focused) {
            return;
        }
        let to = match mv {
            Move::To(r) => r,
            Move::Step(s) => next_region(&app.ui.nav, s),
        };
        // egui's own Tab and arrow moves would undo the move.
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        enter(app, ctx, to);
        return;
    }
    popups(app, ctx, focused, widget);
    if !on_background {
        return;
    }
    let region = app.ui.nav.region;
    // The modifiers each key was pressed with (not the ones held when the frame began).
    let pressed = |k: Key, m: Modifiers| {
        ctx.input(|i| {
            i.events.iter().any(|e| matches!(e, Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.matches_exact(m)))
        })
    };
    // egui moves the focus with the arrows too; here they belong to fields (steps), the toolbar
    // and the layer rows.
    let arrows = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
    if focused.is_some() && arrows.iter().any(|k| ctx.input(|i| i.key_pressed(*k))) {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    }
    let in_region =
        focused.is_some_and(|f| widget.is_some_and(|w| app.ui.nav.region_at(w.rect.center()) == Some(region)) && Some(f) != app.ui.nav.last.canvas);
    match region {
        Region::Toolbar if in_region => {
            for (k, step) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
                if pressed(k, Modifiers::NONE) {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
                    app.ui.nav.keyboard = true;
                    step_within(app, ctx, region, step);
                }
            }
            for (k, last) in [(Key::Home, false), (Key::End, true)] {
                if pressed(k, Modifiers::NONE) {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
                    app.ui.nav.keyboard = true;
                    let list = focusables(ctx, &app.ui.nav, region);
                    if let Some(id) = if last { list.last() } else { list.first() } {
                        focus(app, ctx, id.0);
                    }
                }
            }
        }
        Region::Layers if in_region && app.ui.nav.last.row_focused => {
            // The canvas shortcuts are off while a row has the keyboard: rename (F2, Cmd/Ctrl+R)
            // and the context menu (Shift+F10) work on its layer here.
            if let Some((id, key, m)) = binding_pressed(ctx, &["object.rename", "view.contextMenu"]) {
                ctx.input_mut(|i| i.consume_key(m, key));
                crate::shortcuts::run_binding(app, id);
            }
            for k in arrows {
                let shift = matches!(k, Key::ArrowUp | Key::ArrowDown) && pressed(k, Modifiers::SHIFT);
                if (pressed(k, Modifiers::NONE) || shift) && crate::layers::key_nav(app, k, shift) {
                    ctx.input_mut(|i| i.consume_key(if shift { Modifiers::SHIFT } else { Modifiers::NONE }, k));
                    app.ui.nav.keyboard = true;
                    app.ui.nav.refocus = 3;
                }
            }
        }
        _ => {}
    }
    // Escape gives the keyboard back to the canvas (a popup it closes keeps it where it was; a layer
    // rename it cancels gives it back to the row).
    if region != Region::Canvas
        && app.ui.rename.is_none()
        && pressed(Key::Escape, Modifiers::NONE)
        && !egui::Popup::is_any_open(ctx)
        && app.ui.nav.opener.is_none()
        && !menus_open(app)
    {
        // From the keyboard the canvas takes it; after the pointer (Escape in a field) only the
        // region changes.
        if app.ui.nav.keyboard {
            enter(app, ctx, Region::Canvas);
        } else {
            app.ui.nav.region = Region::Canvas;
        }
        return;
    }
    // In keyboard mode the canvas keeps the keyboard.
    if app.ui.nav.keyboard
        && region == Region::Canvas
        && ctx.memory(|m| m.focused()).is_none()
        && let Some(c) = app.ui.nav.last.canvas
    {
        ctx.memory_mut(|m| m.request_focus(c));
    }
}

/// Tab from one control to another turns keyboard mode on. The framework takes the key out of egui's
/// input and moves the focus before the frame, while the app and a press move it as a frame draws:
/// only Tab leaves the focus on another control than the last frame ended with. A closing dialog or
/// menu, in a layer of its own, gives the focus back between frames too.
fn tabbed(nav: &mut Nav, ctx: &Context, at_end: Option<Option<Id>>, focused: Option<Id>) {
    let (Some(before), Some(id)) = (at_end, focused) else { return };
    let from_region = before.is_none_or(|b| last_widget(ctx, b).is_some_and(|w| w.layer_id == LayerId::background()));
    if before == focused || !from_region || nav.last.canvas == focused {
        return;
    }
    nav.keyboard = true;
    if nav.region == Region::Properties {
        nav.scroll_to = Some(id);
    }
}

/// The first of the commands `ids` a key pressed this frame is bound to (canvas keys), with the key.
pub(crate) fn binding_pressed(ctx: &Context, ids: &[&str]) -> Option<(&'static str, Key, Modifiers)> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                crate::shortcuts::lookup(keymap::Context::Canvas, *key, *physical_key, *modifiers)
                    .filter(|b| ids.contains(&b.id))
                    .map(|b| (b.id, *key, *modifiers))
            }
            _ => None,
        })
    })
}

/// A layer rename from the keyboard ended: the selected layer's row takes the keyboard again.
pub fn refocus_row(nav: &mut Nav) {
    if nav.keyboard {
        nav.region = Region::Layers;
        nav.refocus = 3;
    }
}

/// Open the context menu from the keyboard (Shift+F10, `view.contextMenu`): for the selection, at
/// its layer row when the layers panel has the keyboard, else on the canvas below the selection
/// (the middle of the canvas with nothing selected). The menu takes the keyboard (keyboard mode),
/// and gives it back to the row or the canvas when it closes. Call after the panels drew.
pub fn context_menu(app: &mut FigApp, ctx: &Context) {
    let nav = &app.ui.nav;
    let rect_of = |id: Id| ctx.viewport(|v| v.this_pass.widgets.get(id).or_else(|| v.prev_pass.widgets.get(id)).map(|w| w.rect));
    let row = (app.ui.layers_focus || nav.region == Region::Layers)
        .then(|| Region::Layers.of(&nav.next.preferred).or(*Region::Layers.of(&nav.last.preferred)))
        .flatten()
        .and_then(|id| Some((id, rect_of(id)?)));
    let (opener, pos, region) = match row {
        Some((id, r)) => (Some(id), egui::pos2(r.min.x + 40.0, r.max.y), Region::Layers),
        None => {
            let canvas = app.canvas.rect;
            let below = app.session.ds().ok().and_then(|ds| {
                let b = ds.selection.iter().filter_map(|i| ds.doc.world_bounds(*i)).reduce(|a, b| a.union(b))?;
                Some(egui::pos2(app.to_screen(b.x0, b.y1).x, app.to_screen(b.x0, b.y1).y + 8.0))
            });
            let pos = below.filter(|p| canvas.contains(*p)).unwrap_or(canvas.center());
            (nav.next.canvas.or(nav.last.canvas), pos, Region::Canvas)
        }
    };
    app.ui.context_menu = Some((pos, app.session.selection()));
    let nav = &mut app.ui.nav;
    nav.keyboard = true;
    nav.region = region;
    nav.opener = None;
    if let Some(id) = opener {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    ctx.request_repaint();
}

/// After everything drew: the layer row the arrows moved to takes the keyboard, and the focus ring.
pub fn end(app: &mut FigApp, ctx: &Context) {
    // A popup registered before it closed later in the frame (Escape) isn't open any more.
    if !menus_open(app) {
        app.ui.nav.next.popup = None;
    }
    focus_canvas(app, ctx);
    let nav = &mut app.ui.nav;
    if nav.refocus > 0 {
        nav.refocus -= 1;
        if let Some(id) = *Region::Layers.of(&nav.next.preferred) {
            if ctx.memory(|m| m.focused()) != Some(id) {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            nav.refocus = 0;
        }
        ctx.request_repaint();
    }
    nav.focus_at_end = Some(ctx.memory(|m| m.focused()));
    if nav.keyboard {
        ring(ctx);
    }
    keep_tree(ctx);
}

/// Keep this frame's tree for `ui.inspect {a11y: true}` while it is wanted. The screens that draw no
/// editor (Home, the first start, presenting) end their frame before [`end`] and call this instead.
pub fn keep_tree(ctx: &Context) {
    if shared(ctx, |s| s.tree_on) {
        snapshot(ctx);
    }
}

/// The canvas asks for the keyboard when its file opened or came to the front, and while nothing has
/// it in a mode that needs Tab. It waits for a
/// dialog, menu or popup to close, and leaves the keyboard with a text field and with a floating
/// window's control.
fn focus_canvas(app: &mut FigApp, ctx: &Context) {
    let Some(canvas) = app.ui.nav.next.canvas else { return };
    let Ok(uid) = app.session.ds().map(|d| d.uid) else { return };
    let nav = &mut app.ui.nav;
    if nav.last.canvas.is_none() || nav.shown != Some(uid) {
        nav.shown = Some(uid);
        nav.wants_canvas = true;
    }
    let focused = ctx.memory(|m| m.focused());
    let needed = nav.wants_canvas || (focused.is_none() && tab_mode(app));
    if !needed || overlay_open(app, ctx) {
        return;
    }
    let layer = focused.map(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.layer_id)));
    // A field that takes the keyboard as it opens is drawn in the next pass.
    if layer == Some(None) {
        ctx.request_repaint();
        return;
    }
    app.ui.nav.wants_canvas = false;
    if !ctx.text_edit_focused() && layer.flatten().is_none_or(|l| l == LayerId::background()) {
        ctx.memory_mut(|m| m.request_focus(canvas));
        canvas_keys(ctx, canvas);
        ctx.request_repaint();
    }
}

/// A mode on the canvas in which Tab has work: the keyboard selection box, pick select, text editing.
fn tab_mode(app: &FigApp) -> bool {
    app.ui.key_box.is_some() || app.ui.pick.is_some() || app.session.ds().is_ok_and(|d| d.text_edit.is_some())
}

/// A dialog, the palette, the presenter, a menu or a popup is open, or a closing menu is about to
/// give the keyboard back to its button.
fn overlay_open(app: &FigApp, ctx: &Context) -> bool {
    blocked(app)
        || menus_open(app)
        || app.ui.nav.opener.is_some()
        || crate::dialogs::open(&app.ui)
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || overlay::any_open(ctx, OpenFilter::Modal)
}

/// Dialogs, the palette, the presenter and the home screen have no regions.
pub(crate) fn blocked(app: &FigApp) -> bool {
    let u = &app.ui;
    u.palette.is_some()
        || u.about
        || u.preferences
        || u.variables.is_some()
        || u.export_preview
        || u.html_export
        || u.color_profile.is_some()
        || u.present.is_some()
        || u.home
        || u.find.is_some()
        || !app.has_files()
}

/// Menus the app draws itself (Escape closes them, and the keyboard stays put).
fn menus_open(app: &FigApp) -> bool {
    app.ui.main_menu || app.ui.tool_flyout.is_some() || app.ui.context_menu.is_some() || app.ui.notices.is_open()
}

/// The region `step` regions on from the current one, skipping regions not shown.
fn next_region(nav: &Nav, step: i32) -> Region {
    // A full turn at most each way.
    let step = step.clamp(-5, 5);
    let n = Region::ALL.len() as i32;
    let cur = nav.region.index() as i32;
    let dir = step.signum();
    let mut i = cur;
    let mut left = step.abs();
    for _ in 0..(n * step.abs().max(1)) {
        if left == 0 {
            break;
        }
        i = (i + dir).rem_euclid(n);
        if Region::ALL.get(i as usize).is_some_and(|r| nav.shown(*r)) {
            left -= 1;
        }
    }
    Region::ALL.get(i as usize).copied().unwrap_or_default()
}

/// Give `region` the keyboard: the canvas, or the region's preferred control, else its first.
/// Open menus close.
fn enter(app: &mut FigApp, ctx: &Context, region: Region) {
    egui::Popup::close_all(ctx);
    app.ui.main_menu = false;
    app.ui.tool_flyout = None;
    app.ui.context_menu = None;
    let nav = &mut app.ui.nav;
    nav.region = region;
    nav.keyboard = true;
    nav.opener = None;
    nav.refocus = 0;
    if region == Region::Canvas {
        match nav.last.canvas {
            Some(c) => ctx.memory_mut(|m| m.request_focus(c)),
            None => drop_focus(ctx),
        }
        ctx.request_repaint();
        return;
    }
    let list = focusables(ctx, nav, region);
    let target = region.of(&nav.last.preferred).filter(|p| list.iter().any(|(id, _)| id == p)).or_else(|| list.first().map(|w| w.0));
    match target {
        Some(id) => focus(app, ctx, id),
        None => drop_focus(ctx),
    }
}

fn drop_focus(ctx: &Context) {
    ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f);
        }
    });
}

fn focus(app: &mut FigApp, ctx: &Context, id: Id) {
    ctx.memory_mut(|m| m.request_focus(id));
    if app.ui.nav.region == Region::Properties {
        app.ui.nav.scroll_to = Some(id);
    }
    ctx.request_repaint();
}

/// The toolbar's arrows: the next or previous control in the region, wrapping.
fn step_within(app: &mut FigApp, ctx: &Context, region: Region, step: i32) {
    let list = focusables(ctx, &app.ui.nav, region);
    let n = list.len() as i32;
    if n == 0 {
        return;
    }
    let focused = ctx.memory(|m| m.focused());
    let cur = focused.and_then(|f| list.iter().position(|(id, _)| *id == f));
    let Some(cur) = cur else {
        let first = if step > 0 { list.first() } else { list.last() };
        if let Some((id, _)) = first {
            focus(app, ctx, *id);
        }
        return;
    };
    let next = (cur as i32 + step.signum()).rem_euclid(n);
    if let Some((id, _)) = list.get(next as usize) {
        focus(app, ctx, *id);
    }
}

/// The controls of `region` the last frame drew, in drawing order (the panels' edges, which resize
/// them, are left out).
fn focusables(ctx: &Context, nav: &Nav, region: Region) -> Vec<(Id, Rect)> {
    let canvas = nav.last.canvas;
    // The panel and pages-list edges must never enter the F6/Tab order.
    let edges = [Id::unique(("panel_edge", "left")), Id::unique(("panel_edge", "right")), Id::unique("pages_edge")];
    ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .get_layer(LayerId::background())
            .filter(|w| {
                w.enabled
                    && w.sense.is_focusable()
                    && w.rect.is_positive()
                    && w.rect.is_finite()
                    && Some(w.id) != canvas
                    && !edges.contains(&w.id)
                    && nav.region_at(w.rect.center()) == Some(region)
            })
            .map(|w| (w.id, w.rect))
            .collect()
    })
}

fn last_widget(ctx: &Context, id: Id) -> Option<egui::WidgetRect> {
    ctx.viewport(|v| v.prev_pass.widgets.get(id).copied())
}

/// The first control of `layer` the last frame drew (not the area itself: egui's `Area` senses
/// clicks on its background as `<area id>.with("move")`).
pub(crate) fn first_in(ctx: &Context, layer: LayerId) -> Option<Id> {
    let background = layer.id.with("move");
    ctx.viewport(|v| {
        v.prev_pass.widgets.get_layer(layer).find(|w| w.enabled && w.sense.is_focusable() && w.rect.is_positive() && w.id != background).map(|w| w.id)
    })
}

/// A menu opened from the keyboard takes it (its first item); when the keyboard leaves the menu
/// (Escape, or a pick that closes it), the control that opened it gets it back.
fn popups(app: &mut FigApp, ctx: &Context, focused: Option<Id>, widget: Option<egui::WidgetRect>) {
    let nav = &mut app.ui.nav;
    if let Some((opener, layer)) = nav.opener {
        let in_menu = widget.is_some_and(|w| w.layer_id == layer);
        if focused.is_none() {
            nav.opener = None;
            if last_widget(ctx, opener).is_some() {
                ctx.memory_mut(|m| m.request_focus(opener));
                ctx.request_repaint();
            }
        } else if !in_menu && first_in(ctx, layer).is_none() {
            nav.opener = None;
        }
        return;
    }
    if !nav.keyboard {
        return;
    }
    let Some(f) = focused.filter(|_| widget.is_some_and(|w| w.layer_id == LayerId::background())) else { return };
    let layer = match nav.last.popup {
        Some((opener, area)) if opener == f => LayerId::new(Order::Foreground, area),
        _ => {
            // egui's `Popup::default_response_id` of the control (the menus `menu_popup` opens).
            let id = f.with("popup");
            if !egui::Popup::is_id_open(ctx, id) {
                return;
            }
            LayerId::new(Order::Foreground, id)
        }
    };
    if let Some(first) = first_in(ctx, layer) {
        ctx.memory_mut(|m| m.request_focus(first));
        nav.opener = Some((f, layer));
        ctx.request_repaint();
    }
}

/// The focus ring around the focused control (unless it showed its focus itself).
fn ring(ctx: &Context) {
    let Some(id) = ctx.memory(|m| m.focused()) else { return };
    let (own, canvas, custom, radius) =
        shared(ctx, |s| (s.ring == Some(id), s.canvas == Some(id), s.ring_rect.filter(|r| r.0 == id), s.ring_radius.filter(|r| r.0 == id)));
    let radius = radius.map_or(crate::theme::RADIUS_CONTROL, |r| r.1.saturating_add(1));
    if own {
        return;
    }
    let Some(w) = ctx.viewport(|v| v.this_pass.widgets.get(id).copied()) else { return };
    let painter = ctx.layer_painter(w.layer_id);
    let (rect, painter) = match custom {
        Some((_, rect, clip)) => (rect.expand(1.0), painter.with_clip_rect(clip)),
        None if canvas => (w.rect.shrink(3.0), painter),
        None => (w.interact_rect.expand(1.0), painter),
    };
    if rect.is_positive() {
        paint_ring(&painter, rect, radius);
    }
}

fn paint_ring(painter: &egui::Painter, rect: Rect, radius: u8) {
    let t = Tokens::get(painter.ctx());
    // A neutral 1.5 pt outline and, outside it, a 3 pt ring in the same ink at a third of its
    // strength (the design's focus: contour plus ring), so the keyboard shows on any surface.
    let radius = CornerRadius::same(radius);
    painter.rect_stroke(rect.expand(1.5), radius, Stroke::new(3.0, t.focus.gamma_multiply(0.35)), StrokeKind::Outside);
    painter.rect_stroke(rect, radius, Stroke::new(1.5, t.focus), StrokeKind::Outside);
}

/// The focus ring goes round `rect` (inside `ui`'s clip) while `resp` has the keyboard: a control
/// made of several widgets (a number field's label and value), a row whose visible part is inset.
pub fn ring_around(ui: &Ui, rect: Rect, resp: &Response) {
    if resp.has_focus() {
        let clip = ui.clip_rect().expand(4.0);
        shared(&resp.ctx, |s| s.ring_rect = Some((resp.id, rect, clip)));
    }
}

/// While `resp` has the keyboard, its ring has corners of `radius`: a pill's.
pub fn ring_radius(resp: &Response, radius: u8) {
    if resp.has_focus() {
        shared(&resp.ctx, |s| s.ring_radius = Some((resp.id, radius)));
    }
}

/// `resp` shows its focus itself (a highlighted menu row): no ring around it.
pub fn own_focus(resp: &Response) {
    if resp.has_focus() {
        shared(&resp.ctx, |s| s.ring = Some(resp.id));
    }
}

// ---------------------------------------------------------------------------------------------
// Names, roles and states.

fn bounds(r: Rect) -> accesskit::Rect {
    accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() }
}

fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

/// Write `resp`'s node: its bounds, `label`, then `fill`. Also remembers the focused control's name.
fn node(resp: &Response, label: &str, fill: impl FnOnce(&mut accesskit::Node)) {
    remember(resp, label);
    let r = resp.rect;
    resp.ctx.accesskit_node_builder(resp.id, |n| {
        n.set_bounds(bounds(r));
        if !label.is_empty() {
            n.set_label(label);
        }
        fill(n);
    });
}

/// Keep the focused control's name for `ui.inspect`.
fn remember(resp: &Response, name: &str) {
    if resp.has_focus() && !name.is_empty() {
        shared(&resp.ctx, |s| {
            if s.name != name {
                s.name.clear();
                s.name.push_str(name);
            }
        });
    }
}

/// A tooltip's name and key: "Rectangle  R" is the name "Rectangle" and the key "R" (tooltips
/// put two spaces before the key).
pub fn split_tip(tip: &str) -> (&str, Option<&str>) {
    match tip.split_once("  ") {
        Some((name, key)) if !key.trim().is_empty() => (name.trim_end(), Some(key.trim())),
        _ => (tip, None),
    }
}

/// A button named by its tooltip ("Align left  ⌥A": the name and the key).
pub fn button(resp: &Response, tip: &str) {
    let (name, key) = split_tip(tip);
    node(resp, name, |n| {
        n.set_role(Role::Button);
        if let Some(k) = key {
            n.set_keyboard_shortcut(k);
        }
    });
}

/// A button named by `label` as it is: no key is split off (a file name may hold two spaces).
pub fn named_button(resp: &Response, label: &str) {
    node(resp, label, |n| n.set_role(Role::Button));
}

/// A column header that sorts its list when pressed: named by its visible `label`, and `order`
/// (already translated: "sorted A to Z") says how the list is ordered by it, if it is.
pub fn sort_button(resp: &Response, label: &str, order: Option<&str>) {
    node(resp, label, |n| {
        n.set_role(Role::Button);
        if let Some(order) = order {
            n.set_description(order);
        }
    });
}

/// A link, named by its text.
pub fn link(resp: &Response, label: &str) {
    node(resp, label, |n| n.set_role(Role::Link));
}

/// A button opening a menu or flyout, `expanded` while it is open.
pub fn menu_button(resp: &Response, label: &str, expanded: bool) {
    node(resp, label, |n| {
        n.set_role(Role::Button);
        n.set_has_popup(accesskit::HasPopup::Menu);
        n.set_expanded(expanded);
    });
}

/// A button that shows or hides what is under it, `expanded` while that shows.
pub fn disclosure(resp: &Response, label: &str, expanded: bool) {
    node(resp, label, |n| {
        n.set_role(Role::Button);
        n.set_expanded(expanded);
    });
}

/// A toggle button (a tool, a segment), pressed when `on`.
pub fn toggle(resp: &Response, tip: &str, on: bool) {
    let (name, key) = split_tip(tip);
    node(resp, name, |n| {
        n.set_role(Role::Button);
        n.set_toggled(toggled(on));
        if let Some(k) = key {
            n.set_keyboard_shortcut(k);
        }
    });
}

/// A static, non-editable text label.
pub fn label(resp: &Response, text: &str) {
    node(resp, text, |n| n.set_role(Role::Label));
}

/// A heading of `level` (1 is the top), named by its text.
pub fn heading(resp: &Response, text: &str, level: u8) {
    node(resp, text, |n| {
        n.set_role(Role::Heading);
        n.set_level(usize::from(level.max(1)));
    });
}

/// An item of a bulleted or numbered list at nesting `depth` (0 is the outermost), named by its text.
pub fn list_text(resp: &Response, text: &str, depth: usize) {
    node(resp, text, |n| {
        n.set_role(Role::ListItem);
        n.set_level(depth + 1);
    });
}

/// A status shown in place (a badge), with what it means.
pub fn status(resp: &Response, label: &str, description: &str) {
    node(resp, label, |n| {
        n.set_role(Role::Status);
        n.set_description(description);
    });
}

/// A line of status text that is read out when it changes, wherever the keyboard is (a polite live
/// region): the state of something that finishes on its own, such as a sign-in.
pub fn live_status(resp: &Response, text: &str) {
    node(resp, text, |n| {
        n.set_role(Role::Status);
        n.set_live(accesskit::Live::Polite);
    });
}

/// A status a screen reader announces when it appears (who is making changes, say), with what it
/// means.
pub fn announced(resp: &Response, label: &str, description: &str) {
    node(resp, label, |n| {
        n.set_role(Role::Status);
        n.set_description(description);
        n.set_live(accesskit::Live::Polite);
    });
}

/// A tab, selected when it's the one shown.
pub fn tab(resp: &Response, label: &str, selected: bool) {
    node(resp, label, |n| {
        n.set_role(Role::Tab);
        n.set_selected(selected);
    });
}

pub fn checkbox(resp: &Response, label: &str, on: bool) {
    checkbox_tri(resp, label, Some(on));
}

/// A checkbox that can be mixed (`None`, announced as "mixed" rather than unchecked).
pub fn checkbox_tri(resp: &Response, label: &str, state: Option<bool>) {
    node(resp, label, |n| {
        n.set_role(Role::CheckBox);
        n.set_toggled(match state {
            Some(on) => toggled(on),
            None => Toggled::Mixed,
        });
    });
}

pub fn radio(resp: &Response, label: &str, on: bool) {
    node(resp, label, |n| {
        n.set_role(Role::RadioButton);
        n.set_toggled(toggled(on));
    });
}

/// A number field: its value (`suffix` after it), or `empty` ("Mixed", "Auto") without one.
pub fn number(resp: &Response, label: &str, value: Option<f64>, suffix: &str, empty: &str) {
    node(resp, label, |n| {
        n.set_role(Role::SpinButton);
        match value {
            Some(v) => {
                n.set_numeric_value(v);
                n.set_value(format!("{}{suffix}", crate::widgets::fmt_num(v)));
            }
            None => n.set_value(empty),
        }
    });
}

/// A picture described by `label`.
pub fn image(resp: &Response, label: &str) {
    node(resp, label, |n| n.set_role(Role::Image));
}

/// A slider over `min`..=`max` at `value` (None = mixed).
pub fn slider(resp: &Response, label: &str, value: Option<f64>, min: f64, max: f64) {
    node(resp, label, |n| {
        n.set_role(Role::Slider);
        n.set_min_numeric_value(min);
        n.set_max_numeric_value(max);
        if let Some(v) = value {
            n.set_numeric_value(v);
            n.set_value(crate::widgets::fmt_num(v));
        }
    });
}

/// A text field showing `value`.
pub fn text(resp: &Response, label: &str, value: &str) {
    node(resp, label, |n| {
        n.set_role(Role::TextInput);
        n.set_value(value);
    });
}

/// A multi-line text box (the Context editor, the agent's request box) with its `value`.
pub fn multiline(resp: &Response, label: &str, value: &str) {
    node(resp, label, |n| {
        n.set_role(Role::MultilineTextInput);
        n.set_value(value);
    });
}

/// A dropdown showing `value`, open when `expanded`.
pub fn combo(resp: &Response, label: &str, value: &str, expanded: bool) {
    // An unlabelled dropdown goes by what it shows.
    if label.is_empty() {
        remember(resp, value);
    }
    node(resp, label, |n| {
        n.set_role(Role::ComboBox);
        n.set_value(value);
        n.set_expanded(expanded);
    });
}

/// Whether the menu `resp` opens ([`crate::right::menu_popup`]) is open.
pub fn menu_open(resp: &Response) -> bool {
    egui::Popup::is_id_open(&resp.ctx, egui::Popup::default_response_id(resp))
}

/// A menu item, a checkable one when `checked` is set. `trail` is what the row shows at its right:
/// a key (`Shift+Cmd+K`, said the platform's way) or other text (a size), its description.
pub fn menu_item(resp: &Response, label: &str, trail: &str, checked: Option<bool>) {
    node(resp, label, |n| {
        match checked {
            Some(on) => {
                n.set_role(Role::MenuItemCheckBox);
                n.set_toggled(toggled(on));
            }
            None => n.set_role(Role::MenuItem),
        }
        if keymap::parse(trail).is_some() {
            n.set_keyboard_shortcut(keymap::display(trail, crate::shortcuts::platform()));
        } else if !trail.is_empty() {
            n.set_description(trail);
        }
    });
}

/// A menu item opening a submenu.
pub fn submenu(resp: &Response, label: &str, open: bool) {
    node(resp, label, |n| {
        n.set_role(Role::MenuItem);
        n.set_has_popup(accesskit::HasPopup::Menu);
        n.set_expanded(open);
    });
}

/// `resp` can't be used now (a menu item whose command doesn't apply).
pub fn disabled(resp: &Response) {
    node(resp, "", |n| n.set_disabled());
}

/// `resp`'s node also says `text` (a menu row's state, e.g. "locked"), after any description
/// already set (joined with ", ").
pub fn describe(resp: &Response, text: &str) {
    node(resp, "", |n| {
        let d = match n.description() {
            Some(old) if !old.is_empty() => format!("{old}, {text}"),
            _ => text.to_string(),
        };
        n.set_description(d);
    });
}

/// What a layer row says besides its name.
pub struct RowInfo<'a> {
    /// The layer's type ("Frame", "Text").
    pub kind: &'a str,
    /// Nesting depth (0: on the page).
    pub depth: usize,
    pub selected: bool,
    /// Open or closed when the layer has children.
    pub expanded: Option<bool>,
    pub hidden: bool,
    pub locked: bool,
}

/// A layer row in the layers tree.
pub fn tree_item(resp: &Response, name: &str, info: &RowInfo) {
    node(resp, name, |n| {
        n.set_role(Role::TreeItem);
        n.set_level(info.depth + 1);
        n.set_selected(info.selected);
        if let Some(open) = info.expanded {
            n.set_expanded(open);
        }
        let mut d = info.kind.to_string();
        for (on, word) in [(info.hidden, tr("hidden")), (info.locked, tr("locked"))] {
            if on {
                d.push_str(", ");
                d.push_str(word);
            }
        }
        n.set_description(d);
    });
}

/// An item of a list with one current item (a page).
pub fn list_item(resp: &Response, label: &str, selected: bool) {
    node(resp, label, |n| {
        n.set_role(Role::ListBoxOption);
        n.set_selected(selected);
    });
}

/// A colour swatch showing `value` ("#FF0000", "Linear gradient").
pub fn color(resp: &Response, label: &str, value: &str) {
    node(resp, label, |n| {
        n.set_role(Role::ColorWell);
        n.set_value(value);
    });
}

/// Tooltips that also name the control for screen readers.
pub trait Tip {
    /// The tooltip, and for a clickable control its name (and key: "Align left  ⌥A").
    fn tip(self, tip: impl AsRef<str>) -> Self;
}

impl Tip for Response {
    fn tip(self, tip: impl AsRef<str>) -> Self {
        if self.sense.senses_click() {
            button(&self, tip.as_ref());
        }
        self.on_hover_ui(move |ui| {
            ui.label(tip.as_ref());
        })
    }
}
