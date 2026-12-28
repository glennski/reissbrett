//! Context cards on the canvas (RSB-115, RSB-54): the entries that sit free on the page or are
//! linked to layers, drawn above the design at their place. A linked card follows its first layer (a
//! frame, a component, an auto layout frame) and lies outside any layout flow, because the entries
//! are not layers: they are stored beside the layer tree. A curved connector with a dot at each end
//! joins it to every layer it is linked to; the connectors of the picked entry, of the card under the
//! pointer and of the selected layers are drawn stronger, with the layer outlined.
//!
//! A card shows its title and the formatted text. Its header drags it (a drop is `context.move`);
//! with the keyboard on the header the arrows move it by a small step, Shift by a larger one, and
//! Enter edits it. A card of at least [`context_panel::INLINE_EDIT_MIN`] is edited in place, a
//! smaller one in the pop-up: the one editor every entry shares. F6 on the canvas steps through the
//! headers (`a11y::card_stop`). The right and bottom edges and the corner grip resize it
//! (`context.resize`), the focused grip with the arrows. The card's menu links it, unlinks it,
//! returns it to the rail or deletes it, always through the `context.*` commands.
//!
//! Dragging the dot on a card's side onto a layer links the entry to it (`context.bind {add}`);
//! dragging the dot at a connector's end onto another layer moves that link (`{replace}`). Dropped
//! anywhere else, nothing changes. Enter on the card's dot links the selected layer.
//!
//! `view.contextOnCanvas` hides all of it: no card, connector, handle or hit test.

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use reissbrett_doc::{ContextSite, NodeId, clamp_card_size};
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::context_panel::{self, CardDrag, CardResize, FLASH_SECS, Host, INLINE_EDIT_MIN, LinkDrag, PILL_H};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{RADIUS_CONTROL, Tokens, regular, semibold};
use crate::{markdown, widgets};

/// The design's card (`Context/Inline document`): its corner radius, inset, header height, the gap
/// under the header and the size of a header button.
const RADIUS: u8 = 12;
const PAD: f32 = 16.0;
const HEADER_H: f32 = 24.0;
const GAP: f32 = 12.0;
const BUTTON: f32 = 24.0;
/// How thick the resize strip along an edge is, and how large the corner grip.
const EDGE: f32 = 6.0;
const CORNER: f32 = 18.0;
/// A press that moves further than this drags the card (screen points).
const DRAG_SLOP: f32 = 3.0;
/// What an arrow key moves a focused card, and with Shift (screen points).
const STEP: f32 = 8.0;
const BIG_STEP: f32 = 40.0;
/// Blocks of Markdown a card draws.
const CARD_BLOCKS: usize = 40;
/// A connector's end dot, and the square that takes its pointer.
const DOT_RADIUS: f32 = 6.0;
const DOT_HIT: f32 = 18.0;
/// The most connectors drawn in one frame.
const MAX_CONNECTORS: usize = 500;

/// Where a card is: all that is needed to leave out what is out of view.
struct Card {
    id: u64,
    /// The stored size (screen points).
    size: Vec2,
    /// Page coordinates of the card's top-left corner.
    x: f64,
    y: f64,
    /// The linked layers on this page with their bounds on the screen, the followed one first.
    links: Vec<(NodeId, Rect)>,
}

/// What a drawn card shows.
struct Face {
    /// The stored size (screen points).
    size: Vec2,
    name: String,
    text: String,
    state: String,
    /// The linked layers (also those on other pages), with their names.
    linked: Vec<(NodeId, String)>,
    /// The selected layer, when the card is linked and not to it yet.
    linkable: Option<NodeId>,
}

/// What a card asked for.
enum Act {
    /// Edit the entry; the card's size says where.
    Edit(u64, Vec2),
    /// Close the editor in the card.
    Done,
    Move(u64, Pos2),
    Resize(u64, Vec2),
    /// Link the entry to the layer too.
    Link(u64, NodeId),
    /// Unlink one layer, or all of them.
    Unlink(u64, Option<NodeId>),
    ToRail(u64),
    Delete(u64),
}

/// The cards of the page being shown.
fn cards(app: &FigApp) -> Vec<Card> {
    let Ok(ds) = app.session.ds() else { return Vec::new() };
    let doc = &ds.doc;
    if !ds.view.context_cards {
        return Vec::new();
    }
    doc.context
        .iter()
        .filter_map(|e| {
            let (page, x, y) = match doc.context_site(e) {
                ContextSite::Rail => return None,
                ContextSite::Canvas { page, x, y } | ContextSite::Layer { page, x, y, .. } => (page, x, y),
            };
            if page != ds.page {
                return None;
            }
            let links = doc
                .context_links(e)
                .into_iter()
                .filter(|(_, p)| *p == ds.page)
                .filter_map(|(t, _)| {
                    let b = doc.world_bounds(t)?;
                    Some((t, Rect::from_two_pos(app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1))))
                })
                .collect();
            let [w, h] = e.card_size();
            Some(Card { id: e.id, size: vec2(w as f32, h as f32), x, y, links })
        })
        .collect()
}

fn face(app: &FigApp, id: u64) -> Option<Face> {
    let ds = app.session.ds().ok()?;
    let doc = &ds.doc;
    let e = doc.context_entry(id)?;
    let linked: Vec<(NodeId, String)> = e.targets().filter_map(|t| Some((t, doc.node(t)?.name.clone()))).collect();
    let linkable = context_panel::selected_layer(app).filter(|l| !linked.is_empty() && !linked.iter().any(|(t, _)| t == l));
    let [w, h] = e.card_size();
    Some(Face {
        size: vec2(w as f32, h as f32),
        name: context_panel::name(doc, e),
        // A card draws the start of a long text only.
        text: e.markdown.chars().take(4000).collect(),
        state: context_panel::state_text(doc, e),
        linked,
        linkable,
    })
}

/// The points a connector from `card` to `layer` starts and ends at, on their facing sides, and
/// whether it leaves sideways.
fn anchors(card: Rect, layer: Rect) -> (Pos2, Pos2, bool) {
    if layer.min.x >= card.max.x {
        (card.right_center(), layer.left_center(), true)
    } else if layer.max.x <= card.min.x {
        (card.left_center(), layer.right_center(), true)
    } else if layer.min.y >= card.max.y {
        (card.center_bottom(), layer.center_top(), false)
    } else if layer.max.y <= card.min.y {
        (card.center_top(), layer.center_bottom(), false)
    } else if layer.contains_rect(card) {
        (card.right_center(), pos2(layer.max.x, card.center().y), true)
    } else {
        (card.right_center(), layer.clamp(card.right_center()), true)
    }
}

/// A connector: a curve that leaves and arrives along its axis, with a dot at each end.
fn connector(painter: &egui::Painter, a: Pos2, b: Pos2, sideways: bool, color: Color32, width: f32) {
    let half = if sideways { vec2((b.x - a.x) / 2.0, 0.0) } else { vec2(0.0, (b.y - a.y) / 2.0) };
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [a, a + half, b - half, b],
        false,
        Color32::TRANSPARENT,
        Stroke::new(width, color),
    ));
    painter.circle_filled(a, DOT_RADIUS, color);
    painter.circle_filled(b, DOT_RADIUS, color);
}

/// A square around `at` that takes the pointer (and, with a click sense, the keyboard): a connector's
/// end, in a layer of its own that stays above `card`'s.
fn dot(ctx: &egui::Context, canvas: Rect, card: u64, id: Id, at: Pos2, sense: Sense) -> Option<egui::Response> {
    canvas.contains(at).then(|| {
        let area = egui::Area::new(id).order(Order::Middle).fixed_pos(at - Vec2::splat(DOT_HIT / 2.0)).constrain(false);
        let out = area.show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(DOT_HIT), Sense::hover());
            ui.interact(rect, id.with("dot"), sense)
        });
        ctx.set_sublayer(egui::LayerId::new(Order::Middle, Id::unique(("context_card", card))), out.response.layer_id);
        out.inner
    })
}

/// The layer a connector dropped at `at` would link to: the one a click there would select.
fn layer_at(app: &FigApp, at: Pos2, deep: bool) -> Option<NodeId> {
    let ds = app.session.ds().ok()?;
    let leaf = app.session.hit_pick(&ds.doc, ds.page, app.to_page(at), 2.0 / ds.view.zoom.max(1e-6), deep)?;
    let target = reissbrett_doc::geometry::select_target(&ds.doc, leaf, &[], deep);
    ds.doc.node(target).is_some_and(|n| !n.is_page()).then_some(target)
}

/// The connector being dragged: drawn to the pointer, the layer it would link outlined, and linked
/// when the button is let go over one. Escape or anywhere else drops it.
fn link_drag(app: &mut FigApp, ctx: &egui::Context, painter: &egui::Painter, accent: Color32) {
    let Some(drag) = app.ui.context.link else { return };
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.ui.context.link = None;
        return;
    }
    let canvas = app.canvas.rect;
    let (pointer, down, deep) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down(), i.modifiers.command));
    // Over a card, the toolbar or anything else that floats there is no layer to link.
    let on_canvas = |p: &Pos2| canvas.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l.order == Order::Background);
    let target = pointer
        .filter(on_canvas)
        .and_then(|p| layer_at(app, p, deep))
        .filter(|t| app.session.doc().ok().and_then(|d| d.context_entry(drag.id)).is_some_and(|e| !e.targets().any(|x| x == *t)));
    let bounds = target.and_then(|t| app.session.doc().ok()?.world_bounds(t));
    let bounds = bounds.map(|b| Rect::from_two_pos(app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1)));
    if let Some(r) = bounds {
        painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(2.0, accent), StrokeKind::Outside);
    }
    if let Some(p) = pointer {
        connector(painter, drag.from, p, true, accent, 2.0);
    }
    ctx.set_cursor_icon(if target.is_some() { CursorIcon::Alias } else { CursorIcon::Grabbing });
    if down {
        return;
    }
    app.ui.context.link = None;
    let Some(target) = target else { return };
    let params = match drag.replace {
        Some(old) => json!({"id": drag.id, "target": target, "replace": old}),
        None => json!({"id": drag.id, "target": target, "add": true}),
    };
    bind(app, drag.id, target, params);
}

/// Run `context.bind` and say what it did.
fn bind(app: &mut FigApp, id: u64, target: NodeId, params: serde_json::Value) {
    let Ok(doc) = app.session.doc() else { return };
    let entry = doc.context_entry(id).map(|e| context_panel::name(doc, e)).unwrap_or_default();
    let layer = doc.node(target).map(|n| n.name.clone()).unwrap_or_default();
    if app.run("context.bind", params).is_some() {
        app.toast(trf("{name} is now linked to {layer}", &[("name", &entry), ("layer", &layer)]));
    }
}

/// Draw the cards above the canvas and run what they ask for.
pub fn show(app: &mut FigApp, ctx: &egui::Context) {
    context_panel::tick(app, ctx);
    finish_drag(app, ctx);
    let canvas = app.canvas.rect;
    let list = cards(app);
    let editing = app.ui.context.editing.filter(|e| e.host == Host::Card).map(|e| e.id);
    if list.is_empty() {
        app.ui.context.drag = None;
        app.ui.context.resize = None;
        app.ui.context.link = None;
        app.ui.context.card_focus = None;
        if editing.is_some() {
            context_panel::close_editor(app, ctx);
        }
        return;
    }
    let t = Tokens::get(ctx);
    let now = ctx.input(|i| i.time);
    let uid = app.session.ds().map_or(0, |d| d.uid);
    let selected = app.ui.context.selected(uid);
    let selection = app.session.selection();
    let pointer = ctx.pointer_hover_pos();
    // A view-only file has nothing to drag or link.
    let editable = app.session.active_read_only().is_none();
    let flash = app.ui.context.flash;
    let mut drag = app.ui.context.drag;
    let mut resize = app.ui.context.resize;
    let focus = app.ui.context.card_focus;
    let mut focused = false;
    // The size the card that holds the editor was drawn at.
    let mut edited: Option<Vec2> = None;
    let links = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::unique("context_links"))).with_clip_rect(canvas);
    let accent = crate::theme::canvas_accent(ctx);
    let mut asked: Option<Act> = None;
    let mut ends = Vec::new();
    let mut connectors = 0;
    for c in &list {
        let dragged = drag.filter(|d| d.id == c.id && d.moved);
        let at = dragged.map_or_else(|| app.to_screen(c.x, c.y), |d| d.at);
        // A card larger than the canvas is drawn at the canvas's size.
        let size = resize.filter(|r| r.id == c.id).map_or(c.size, |r| r.size).min(canvas.size());
        // Far outside the canvas: not drawn. One that is drawn is held inside the canvas (below):
        // a card is a layer above the panels, so one straddling the edge would cover them.
        let away = at.x > canvas.max.x || at.y > canvas.max.y || at.x + size.x < canvas.min.x || at.y + size.y < canvas.min.y;
        let picked = selected == Some(c.id);
        let of_selection = c.links.iter().any(|(t, _)| selection.contains(t));
        let flashing = flash.is_some_and(|(id, since)| id == c.id && now - since < FLASH_SECS);
        let mut rect = Rect::from_min_size(at, size);
        if (!away || dragged.is_some())
            && let Some(face) = face(app, c.id)
        {
            let outline = if flashing { Some((accent, 3.0)) } else { (picked || of_selection).then_some((accent, 1.5)) };
            let out = egui::Area::new(Id::unique(("context_card", c.id))).order(Order::Middle).fixed_pos(at).constrain_to(canvas).show(ctx, |ui| {
                let mut editor = |ui: &mut Ui| context_panel::card_editor(app, ui, c.id);
                let editor = (editing == Some(c.id)).then_some(&mut editor as &mut dyn FnMut(&mut Ui));
                card(ui, &t, (c.id, &face), (at, size), (&mut drag, &mut resize), editor, (outline, picked), focus == Some(c.id))
            });
            rect = out.response.rect;
            if editing == Some(c.id) {
                edited = Some(size);
            }
            focused |= focus == Some(c.id);
            if let Some(a) = out.inner {
                asked = Some(a);
            }
        }
        let hovered = pointer.is_some_and(|p| rect.expand(DOT_HIT / 2.0).contains(p));
        let hot = picked || flashing || hovered || of_selection;
        for (target, layer) in &c.links {
            let (a, b, sideways) = anchors(rect, *layer);
            if connectors < MAX_CONNECTORS && canvas.intersects(Rect::from_two_pos(a, b).expand(DOT_RADIUS)) {
                connectors += 1;
                let color = if hot { accent } else { accent.gamma_multiply(0.7) };
                connector(&links, a, b, sideways, color, if hot { 3.0 } else { 2.0 });
                if hot {
                    links.rect_stroke(*layer, CornerRadius::ZERO, Stroke::new(1.0, accent), StrokeKind::Outside);
                }
                if editable && !away {
                    ends.push((c.id, *target, a, b));
                }
            }
        }
        // The dot that links: on the side the first connector leaves from.
        if editable && (!away || dragged.is_some()) {
            let from = c.links.first().map_or_else(|| rect.right_center(), |(_, layer)| anchors(rect, *layer).0);
            if let Some(r) = dot(ctx, canvas, c.id, Id::unique(("context_link", c.id)), from, Sense::click_and_drag()) {
                let name = list_name(app, c.id);
                a11y::named_button(&r, &trf("Link {name}", &[("name", &name)]));
                a11y::describe(&r, tr("Drag onto a layer to link it, or press Enter to link the selected layer"));
                let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::unique(("context_link", c.id)))).with_clip_rect(canvas);
                if (hot || r.hovered() || r.has_focus()) && c.links.is_empty() {
                    painter.circle(from, DOT_RADIUS, t.panel, Stroke::new(2.0, accent));
                }
                if r.has_focus() {
                    painter.circle_stroke(from, DOT_RADIUS + 3.0, Stroke::new(2.0, accent));
                }
                if r.hovered() {
                    ctx.set_cursor_icon(CursorIcon::Grab);
                }
                if r.drag_started() {
                    app.ui.context.link = Some(LinkDrag { id: c.id, replace: None, from });
                } else if r.clicked() {
                    match context_panel::selected_layer(app) {
                        Some(layer) => asked = Some(Act::Link(c.id, layer)),
                        None => app.toast(tr("Drag the dot onto a layer, or select one first").to_string()),
                    }
                }
                r.on_hover_text(tr("Drag onto a layer to link it"));
            }
        }
    }
    drag_ends(app, ctx, canvas, ends);
    app.ui.context.drag = drag;
    app.ui.context.resize = resize;
    let drop = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("context_link_drag"))).with_clip_rect(canvas);
    link_drag(app, ctx, &drop, accent);
    // Kept until the card is drawn (a page switch takes a frame); dropped when no card of this page is it.
    if focused || focus.is_some_and(|id| !list.iter().any(|c| c.id == id)) {
        app.ui.context.card_focus = None;
    }
    if let Some(id) = editing
        && app.ui.context.editing.is_some_and(|e| e.id == id && e.host == Host::Card)
    {
        match edited {
            // Made too small for it: the editor goes on in the pop-up.
            Some(size) if resize.is_none() && !fits_editor(size) => context_panel::edit(app, id, Host::Popup, true),
            Some(_) => {}
            // The card is no longer drawn (another page, out of view).
            None => {
                context_panel::close_editor(app, ctx);
                app.ui.context.card_focus = None;
            }
        }
    }
    if let Some(asked) = asked {
        run(app, ctx, asked);
    }
}

/// The connectors' far ends (entry, its layer, the line's start, the end): dragged onto another
/// layer, the link moves there.
fn drag_ends(app: &mut FigApp, ctx: &egui::Context, canvas: Rect, ends: Vec<(u64, NodeId, Pos2, Pos2)>) {
    for (id, target, from, at) in ends {
        if let Some(r) = dot(ctx, canvas, id, Id::unique(("context_link_end", id, target)), at, Sense::drag()) {
            if r.hovered() {
                ctx.set_cursor_icon(CursorIcon::Grab);
            }
            if r.drag_started() {
                app.ui.context.link = Some(LinkDrag { id, replace: Some(target), from });
            }
        }
    }
}

/// Run what a card was asked to do.
fn run(app: &mut FigApp, ctx: &egui::Context, asked: Act) {
    match asked {
        Act::Edit(id, size) => context_panel::edit(app, id, if fits_editor(size) { Host::Card } else { Host::Popup }, true),
        Act::Done => context_panel::close_editor(app, ctx),
        Act::Move(id, to) => {
            let p = app.to_page(to);
            app.run("context.move", json!({"id": id, "x": p.x, "y": p.y}));
        }
        Act::Resize(id, size) => {
            app.run("context.resize", json!({"id": id, "width": size.x.round(), "height": size.y.round()}));
        }
        Act::Link(id, target) => bind(app, id, target, json!({"id": id, "target": target, "add": true})),
        Act::Unlink(id, target) => {
            let n = list_name(app, id);
            let mut params = json!({"id": id});
            if let Some(target) = target {
                params["target"] = json!(target);
            }
            if app.run("context.unbind", params).is_some() {
                app.toast(trf("{name} is no longer linked and stays on the canvas", &[("name", &n)]));
            }
        }
        Act::ToRail(id) => {
            let n = list_name(app, id);
            if app.run("context.toRail", json!({"id": id})).is_some() {
                app.toast(trf("{name} is no longer on the canvas", &[("name", &n)]));
            }
        }
        Act::Delete(id) => {
            let n = list_name(app, id);
            if app.run("context.remove", json!({"id": id})).is_some() {
                app.toast(trf("Deleted {name}", &[("name", &n)]));
            }
        }
    }
}

fn list_name(app: &FigApp, id: u64) -> String {
    app.session.doc().ok().and_then(|d| d.context_entry(id).map(|e| context_panel::name(d, e))).unwrap_or_default()
}

fn fits_editor(size: Vec2) -> bool {
    size.x >= INLINE_EDIT_MIN.x && size.y >= INLINE_EDIT_MIN.y
}

/// One card at `at` (screen), `size` large. The header drags it and names it; its menu has the rest.
/// `editor` draws the editor in place of the text. The header's buttons and the grip show on the card
/// under the pointer, with the keyboard or picked in the list.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    t: &Tokens,
    (id, c): (u64, &Face),
    (at, size): (Pos2, Vec2),
    (drag, resize): (&mut Option<CardDrag>, &mut Option<CardResize>),
    editor: Option<&mut dyn FnMut(&mut Ui)>,
    (outline, picked): (Option<(Color32, f32)>, bool),
    take_keyboard: bool,
) -> Option<Act> {
    let mut asked = None;
    let radius = CornerRadius::same(RADIUS);
    let frame = egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(radius).shadow(egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: t.shadow,
    });
    let shown = frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        a11y::container(ui, egui::accesskit::Role::Group, &trf("Context card {name}", &[("name", &c.name)]));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let inner = rect.shrink(PAD);
        // The header: icon, name (the drag handle), and the buttons.
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_H));
        let more = Rect::from_min_size(pos2(head.max.x - BUTTON, head.min.y), Vec2::splat(BUTTON));
        let edit = more.translate(vec2(-BUTTON - 4.0, 0.0));
        let handle = Rect::from_min_max(rect.min, pos2(edit.min.x - 4.0, head.max.y + GAP / 2.0));
        let hr = ui.interact(handle, Id::unique(("context_card_head", id)), Sense::click_and_drag());
        // The arrows move the card, not egui's focus: the filter holds from the pass the header takes
        // the keyboard (`request_focus_with_filter`) and while it keeps it.
        let keep_arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        if take_keyboard {
            ui.memory_mut(|m| m.request_focus_with_filter(hr.id, keep_arrows));
        } else if hr.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(hr.id, keep_arrows));
        }
        a11y::card_stop(&hr);
        let pointed = ui.rect_contains_pointer(rect);
        if hr.hovered() || hr.has_focus() || hr.dragged() {
            ui.painter().rect_filled(handle, CornerRadius { nw: RADIUS, ne: 0, sw: 0, se: 0 }, t.hover);
        }
        icons::paint(ui.painter(), Rect::from_center_size(pos2(head.min.x + 8.0, head.center().y), Vec2::splat(16.0)), Icon::ContextNote, t.text);
        let x = head.min.x + 24.0;
        let room = (handle.max.x - x).max(20.0);
        let name = widgets::elide_font(ui, &c.name, room, semibold(14.0));
        ui.painter().text(pos2(x, head.center().y), Align2::LEFT_CENTER, name, semibold(14.0), t.text);
        a11y::named_button(&hr, &c.name);
        a11y::describe(&hr, &c.state);
        a11y::describe(&hr, tr("Enter edits it; arrow keys move it"));
        a11y::ring_around(ui, handle, &hr);
        let hr = hr.on_hover_text(c.state.as_str());
        if hr.hovered() || hr.dragged() {
            ui.ctx().set_cursor_icon(if hr.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
        drag_state(ui, &hr, id, at, drag);
        if hr.clicked() && !drag.is_some_and(|d| d.moved) && editor.is_none() {
            asked = Some(Act::Edit(id, size));
        }
        if hr.has_focus()
            && let Some(d) = arrows(ui)
        {
            asked = Some(Act::Move(id, at + d));
        }
        let edit_resp = editor.is_none().then(|| ui.interact(edit, Id::unique(("context_card_edit", id)), Sense::click()));
        let more_resp = ui.interact(more, Id::unique(("context_card_more", id)), Sense::click());
        let lit = pointed
            || picked
            || hr.has_focus()
            || more_resp.has_focus()
            || a11y::menu_open(&more_resp)
            || edit_resp.as_ref().is_some_and(|r| r.has_focus());
        if let Some(er) = edit_resp {
            crate::anim::wash(ui, &er, edit, CornerRadius::same(RADIUS_CONTROL), t.hover);
            if lit {
                icons::paint(ui.painter(), widgets::icon_glyph_rect(edit), Icon::Pencil, t.icon);
            }
            a11y::named_button(&er, &trf("Edit {name}", &[("name", &c.name)]));
            a11y::ring_around(ui, edit, &er);
            if er.on_hover_text(tr("Edit")).clicked() {
                asked = Some(Act::Edit(id, size));
            }
        }
        crate::anim::wash(ui, &more_resp, more, CornerRadius::same(RADIUS_CONTROL), t.hover);
        if lit {
            icons::paint(ui.painter(), widgets::icon_glyph_rect(more), Icon::Dots, t.icon);
        }
        a11y::ring_around(ui, more, &more_resp);
        let more_resp = more_resp.tip(trf("More for {name}", &[("name", &c.name)]));
        crate::right::menu_popup(&more_resp).show(|ui| {
            let mut item = |ui: &mut Ui, label: &str, act: Act| {
                if crate::right::menu_item(ui, label, "") {
                    asked = Some(act);
                    ui.close();
                }
            };
            if editor.is_none() {
                item(ui, tr("Edit"), Act::Edit(id, size));
            }
            if let Some(layer) = c.linkable {
                item(ui, tr("Link to selection"), Act::Link(id, layer));
            }
            match c.linked.as_slice() {
                [] => {}
                [_] => item(ui, tr("Unlink"), Act::Unlink(id, None)),
                several => {
                    for (target, layer) in several {
                        item(ui, &trf("Unlink {layer}", &[("layer", layer)]), Act::Unlink(id, Some(*target)));
                    }
                }
            }
            item(ui, tr("Remove from canvas"), Act::ToRail(id));
            item(ui, tr("Delete"), Act::Delete(id));
        });
        // Between the header and, while it is edited here, Done: the editor, or the text
        // (selecting in it moves nothing).
        let mut bottom = inner.max.y;
        if editor.is_some() {
            let row = Rect::from_min_max(pos2(inner.min.x, inner.max.y - PILL_H), inner.max);
            let mut actions = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if context_panel::pill(&mut actions, tr("Done"), t.selected_row).clicked() {
                asked = Some(Act::Done);
            }
            bottom = row.min.y - GAP;
        }
        let body = Rect::from_min_max(pos2(inner.min.x, head.max.y + GAP), pos2(inner.max.x, bottom));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.expand(1.0).intersect(ui.clip_rect()));
        if let Some(editor) = editor {
            editor(&mut child);
        } else if c.text.trim().is_empty() {
            child.label(egui::RichText::new(tr("No text yet")).font(regular(12.0)).color(t.text_secondary));
        } else {
            egui::ScrollArea::vertical().id_salt(("context_card_body", id)).max_height(body.height()).auto_shrink([false, false]).show(
                &mut child,
                |ui| {
                    ui.set_width(body.width() - 8.0);
                    markdown::show(ui, &c.text, CARD_BLOCKS);
                },
            );
        }
        if let Some(a) = resize_handles(ui, t, (id, c), (rect, lit), resize) {
            asked = Some(a);
        }
    });
    if let Some((color, width)) = outline {
        ui.painter().rect_stroke(shown.response.rect, radius, Stroke::new(width, color), StrokeKind::Outside);
    }
    asked
}

/// The strips along the right and bottom edges and the grip in the corner of `rect`. A drag resizes
/// the card (the drop is [`finish_drag`]'s); the grip also takes the keyboard, where the arrows do.
fn resize_handles(ui: &mut Ui, t: &Tokens, (id, c): (u64, &Face), (rect, lit): (Rect, bool), resize: &mut Option<CardResize>) -> Option<Act> {
    let inset = f32::from(RADIUS);
    let right = Rect::from_min_max(pos2(rect.max.x - EDGE, rect.min.y + inset), pos2(rect.max.x, rect.max.y - CORNER));
    let bottom = Rect::from_min_max(pos2(rect.min.x + inset, rect.max.y - EDGE), pos2(rect.max.x - CORNER, rect.max.y));
    let corner = Rect::from_min_size(rect.max - Vec2::splat(CORNER), Vec2::splat(CORNER));
    let mut asked = None;
    for (salt, r, axes, cursor) in [
        ("context_card_right", right, vec2(1.0, 0.0), CursorIcon::ResizeHorizontal),
        ("context_card_bottom", bottom, vec2(0.0, 1.0), CursorIcon::ResizeVertical),
        ("context_card_corner", corner, vec2(1.0, 1.0), CursorIcon::ResizeNwSe),
    ] {
        let grip = axes == vec2(1.0, 1.0);
        let sense = if grip { Sense::click_and_drag() } else { Sense::drag() };
        let resp = ui.interact(r, Id::unique((salt, id)), sense);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            *resize = Some(CardResize { id, from, start: rect.size(), size: rect.size(), axes });
        }
        if resp.dragged()
            && let Some(d) = resize.as_mut().filter(|d| d.id == id)
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let want = d.start + (p - d.from) * d.axes;
            let [w, h] = clamp_card_size([f64::from(want.x), f64::from(want.y)]);
            d.size = vec2(w as f32, h as f32);
        }
        if grip {
            if lit || resp.hovered() || resp.dragged() || resp.has_focus() {
                let color = if resp.hovered() || resp.dragged() { t.text } else { t.icon_secondary };
                let end = rect.max - Vec2::splat(6.0);
                ui.painter().line_segment([pos2(end.x - 8.0, end.y), end], Stroke::new(1.5, color));
                ui.painter().line_segment([pos2(end.x, end.y - 8.0), end], Stroke::new(1.5, color));
            }
            a11y::named_button(&resp, &trf("Resize {name}", &[("name", &c.name)]));
            a11y::describe(&resp, tr("Arrow keys change the size"));
            a11y::ring_around(ui, r, &resp);
            if resp.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() });
                });
                if let Some(d) = arrows(ui) {
                    asked = Some(Act::Resize(id, c.size + d));
                }
            }
        }
    }
    asked
}

/// Follow a press on the header: a drag moves the card (the drop is the caller's `Act::Move`).
fn drag_state(ui: &Ui, hr: &egui::Response, id: u64, at: Pos2, drag: &mut Option<CardDrag>) {
    let pointer = ui.ctx().input(|i| i.pointer.interact_pos());
    if hr.drag_started()
        && let Some(p) = pointer
    {
        *drag = Some(CardDrag { id, grab: p - at, from: p, at, moved: false });
    }
    if let (Some(d), Some(p)) = (drag.as_mut().filter(|d| d.id == id), pointer)
        && hr.dragged()
    {
        d.moved |= (p - d.from).length() > DRAG_SLOP;
        if d.moved {
            d.at = p - d.grab;
        }
    }
}

/// The step an arrow key asks for (larger with Shift), if one is pressed.
fn arrows(ui: &Ui) -> Option<Vec2> {
    let step = if ui.input(|i| i.modifiers.shift) { BIG_STEP } else { STEP };
    let mut d = vec2(0.0, 0.0);
    ui.input_mut(|i| {
        for (key, v) in [
            (Key::ArrowLeft, vec2(-step, 0.0)),
            (Key::ArrowRight, vec2(step, 0.0)),
            (Key::ArrowUp, vec2(0.0, -step)),
            (Key::ArrowDown, vec2(0.0, step)),
        ] {
            // With or without Shift: both step.
            if i.consume_key(Modifiers::NONE, key) || i.consume_key(Modifiers::SHIFT, key) {
                d += v;
            }
        }
    });
    (d != vec2(0.0, 0.0)).then_some(d)
}

/// The end of a drag: the card's drop point or new size, once the button is up.
pub fn finish_drag(app: &mut FigApp, ctx: &egui::Context) {
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    if let Some(r) = app.ui.context.resize.take()
        && r.size != r.start
    {
        app.run("context.resize", json!({"id": r.id, "width": r.size.x.round(), "height": r.size.y.round()}));
    }
    if let Some(d) = app.ui.context.drag.take()
        && d.moved
    {
        let p = app.to_page(d.at);
        app.run("context.move", json!({"id": d.id, "x": p.x, "y": p.y}));
    }
}
