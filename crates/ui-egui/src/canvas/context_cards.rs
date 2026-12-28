//! Context cards on the canvas (RSB-115): the entries that sit free on the page or are bound to a
//! layer, drawn above the design at their place. A bound card follows its layer (a frame, a
//! component, an auto layout frame) and lies outside any layout flow, because the entries are not
//! layers: they are stored beside the layer tree. A thin line joins a bound card to its layer.
//!
//! A card shows its title, where it sits, the formatted text and an Edit button, after the
//! design's `Context/Canvas card`. Its header drags it (a drop is `context.move`); with the keyboard
//! on the header the arrows move it by a small step, Shift by a larger one, and Enter edits it. A
//! card of at least [`context_panel::INLINE_EDIT_MIN`] is edited in place, a smaller one in the
//! pop-up: the one editor every entry shares. F6 on the canvas steps through the
//! headers (`a11y::card_stop`). The right and bottom edges and the corner grip resize it
//! (`context.resize`), the focused grip with the arrows. The card's menu unlinks, returns it to the
//! rail or deletes it, always through the `context.*` commands.

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use reissbrett_doc::{ContextSite, clamp_card_size};
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::context_panel::{self, CardDrag, CardResize, FLASH_SECS, Host, INLINE_EDIT_MIN, PILL_H};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{RADIUS_CONTROL, RADIUS_PANEL, Tokens, regular, semibold};
use crate::{markdown, widgets};

/// The design's card: its inset, the header (title above the place), the icon tile in it, the gap
/// around the text and the height of the Edit button.
const PAD: f32 = 20.0;
const HEADER_H: f32 = 44.0;
const ICON_TILE: f32 = 36.0;
const GAP: f32 = 12.0;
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

/// What a card needs to be drawn.
struct Card {
    id: u64,
    name: String,
    text: String,
    state: String,
    /// Where it sits, in a few words (under the title).
    place: String,
    icon: Icon,
    /// The stored size (screen points).
    size: Vec2,
    /// Page coordinates of the card's top-left corner.
    x: f64,
    y: f64,
    /// The bound layer's bounds on the screen.
    layer: Option<Rect>,
}

/// What a card asked for.
enum Act {
    /// Edit the entry; the card's size says where.
    Edit(u64, Vec2),
    /// Close the editor in the card.
    Done,
    Move(u64, Pos2),
    Resize(u64, Vec2),
    Unlink(u64),
    ToRail(u64),
    Delete(u64),
}

/// The cards of the page being shown.
fn cards(app: &FigApp) -> Vec<Card> {
    let Ok(ds) = app.session.ds() else { return Vec::new() };
    let doc = &ds.doc;
    doc.context
        .iter()
        .filter_map(|e| {
            let (page, x, y, target) = match doc.context_site(e) {
                ContextSite::Rail => return None,
                ContextSite::Canvas { page, x, y } => (page, x, y, None),
                ContextSite::Layer { target, page, x, y } => (page, x, y, Some(target)),
            };
            (page == ds.page).then(|| Card {
                id: e.id,
                name: context_panel::name(doc, e),
                // A card draws the start of a long text only.
                text: e.markdown.chars().take(4000).collect(),
                state: context_panel::state_text(doc, e),
                place: context_panel::place_text(doc, e, Some(ds.page)),
                icon: context_panel::state_icon(doc.context_site(e)),
                size: {
                    let [w, h] = e.card_size();
                    vec2(w as f32, h as f32)
                },
                x,
                y,
                layer: target.and_then(|t| {
                    let b = doc.world_bounds(t)?;
                    Some(Rect::from_two_pos(app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1)))
                }),
            })
        })
        .collect()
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
    let flash = app.ui.context.flash;
    let mut drag = app.ui.context.drag;
    let mut resize = app.ui.context.resize;
    let focus = app.ui.context.card_focus;
    let mut focused = false;
    // The size the card that holds the editor was drawn at.
    let mut edited: Option<Vec2> = None;
    let links = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::unique("context_links"))).with_clip_rect(canvas);
    let accent = crate::theme::canvas_accent(ctx);
    let mut asked: Option<Act> = None;
    for c in &list {
        let dragged = drag.filter(|d| d.id == c.id && d.moved);
        let at = dragged.map_or_else(|| app.to_screen(c.x, c.y), |d| d.at);
        // A card larger than the canvas is drawn at the canvas's size.
        let size = resize.filter(|r| r.id == c.id).map_or(c.size, |r| r.size).min(canvas.size());
        // Far outside the canvas: not drawn. One that is drawn is held inside the canvas (below):
        // a card is a layer above the panels, so one straddling the edge would cover them.
        let away = at.x > canvas.max.x || at.y > canvas.max.y || at.x + size.x < canvas.min.x || at.y + size.y < canvas.min.y;
        if away && dragged.is_none() {
            continue;
        }
        let outline = match flash {
            Some((id, since)) if id == c.id && now - since < FLASH_SECS => Some((accent, 3.0)),
            _ if selected == Some(c.id) => Some((accent, 1.5)),
            _ => None,
        };
        let out = egui::Area::new(Id::unique(("context_card", c.id))).order(egui::Order::Middle).fixed_pos(at).constrain_to(canvas).show(ctx, |ui| {
            let mut editor = |ui: &mut Ui| context_panel::card_editor(app, ui, c.id);
            let editor = (editing == Some(c.id)).then_some(&mut editor as &mut dyn FnMut(&mut Ui));
            card(ui, &t, c, (at, size), (&mut drag, &mut resize), editor, outline, focus == Some(c.id))
        });
        if editing == Some(c.id) {
            edited = Some(size);
        }
        focused |= focus == Some(c.id);
        if let Some(layer) = &c.layer {
            // From the header's nearest point to the layer's nearest point.
            let from = Rect::from_min_size(out.response.rect.min, vec2(size.x, PAD + HEADER_H)).clamp(layer.center());
            let to = layer.clamp(from);
            links.line_segment([from, to], Stroke::new(1.0, accent));
            links.circle_filled(to, 2.5, accent);
        }
        if let Some(a) = out.inner {
            asked = Some(a);
        }
    }
    app.ui.context.drag = drag;
    app.ui.context.resize = resize;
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
    match asked {
        Some(Act::Edit(id, size)) => context_panel::edit(app, id, if fits_editor(size) { Host::Card } else { Host::Popup }, true),
        Some(Act::Done) => context_panel::close_editor(app, ctx),
        Some(Act::Move(id, to)) => {
            let p = app.to_page(to);
            app.run("context.move", json!({"id": id, "x": p.x, "y": p.y}));
        }
        Some(Act::Resize(id, size)) => {
            app.run("context.resize", json!({"id": id, "width": size.x.round(), "height": size.y.round()}));
        }
        Some(Act::Unlink(id)) => {
            let n = list.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
            if app.run("context.unbind", json!({"id": id})).is_some() {
                app.toast(trf("{name} is no longer linked and stays on the canvas", &[("name", &n)]));
            }
        }
        Some(Act::ToRail(id)) => {
            let n = list.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
            if app.run("context.toRail", json!({"id": id})).is_some() {
                app.toast(trf("{name} is no longer on the canvas", &[("name", &n)]));
            }
        }
        Some(Act::Delete(id)) => {
            let n = list.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
            if app.run("context.remove", json!({"id": id})).is_some() {
                app.toast(trf("Deleted {name}", &[("name", &n)]));
            }
        }
        None => {}
    }
}

fn fits_editor(size: Vec2) -> bool {
    size.x >= INLINE_EDIT_MIN.x && size.y >= INLINE_EDIT_MIN.y
}

/// One card at `at` (screen), `size` large. The header drags it and names it; its menu has the rest.
/// `editor` draws the editor in place of the text.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    t: &Tokens,
    c: &Card,
    (at, size): (Pos2, Vec2),
    (drag, resize): (&mut Option<CardDrag>, &mut Option<CardResize>),
    editor: Option<&mut dyn FnMut(&mut Ui)>,
    outline: Option<(Color32, f32)>,
    take_keyboard: bool,
) -> Option<Act> {
    let mut asked = None;
    let radius = CornerRadius::same(RADIUS_PANEL);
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
        // The header: icon, name and place, the drag handle, and the menu.
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_H));
        let handle = Rect::from_min_max(rect.min, pos2(head.max.x - 24.0 - 4.0, head.max.y + GAP / 2.0));
        let hr = ui.interact(handle, Id::unique(("context_card_head", c.id)), Sense::click_and_drag());
        // The arrows move the card, not egui's focus: the filter holds from the pass the header takes
        // the keyboard (`request_focus_with_filter`) and while it keeps it.
        let keep_arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        if take_keyboard {
            ui.memory_mut(|m| m.request_focus_with_filter(hr.id, keep_arrows));
        } else if hr.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(hr.id, keep_arrows));
        }
        a11y::card_stop(&hr);
        if hr.hovered() || hr.has_focus() || hr.dragged() {
            ui.painter().rect_filled(handle, CornerRadius { nw: RADIUS_PANEL, ne: 0, sw: 0, se: 0 }, t.hover);
        }
        let tile = Rect::from_min_size(pos2(head.min.x, head.min.y + 4.0), vec2(ICON_TILE, ICON_TILE));
        ui.painter().rect_filled(tile, CornerRadius::same(RADIUS_CONTROL), t.selected_row);
        icons::paint(ui.painter(), Rect::from_center_size(tile.center(), vec2(16.0, 16.0)), c.icon, t.text);
        let x = tile.max.x + GAP;
        let room = (handle.max.x - x).max(20.0);
        let shown = widgets::elide_font(ui, &c.name, room, semibold(18.0));
        ui.painter().text(pos2(x, head.min.y + 12.0), Align2::LEFT_CENTER, shown, semibold(18.0), t.text);
        let shown = widgets::elide_font(ui, &c.place, room, regular(12.0));
        ui.painter().text(pos2(x, head.min.y + 36.0), Align2::LEFT_CENTER, shown, regular(12.0), t.text_secondary);
        a11y::named_button(&hr, &c.name);
        a11y::describe(&hr, &c.state);
        a11y::describe(&hr, tr("Enter edits it; arrow keys move it"));
        a11y::ring_around(ui, handle, &hr);
        let hr = hr.on_hover_text(c.state.as_str());
        if hr.hovered() || hr.dragged() {
            ui.ctx().set_cursor_icon(if hr.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
        drag_state(ui, &hr, c, at, drag);
        if hr.clicked() && !drag.is_some_and(|d| d.moved) && editor.is_none() {
            asked = Some(Act::Edit(c.id, size));
        }
        if hr.has_focus()
            && let Some(d) = arrows(ui)
        {
            asked = Some(Act::Move(c.id, at + d));
        }
        // The menu sits at the right end of the header.
        let more = Rect::from_min_size(pos2(head.max.x - 24.0, head.min.y + 4.0), vec2(24.0, 24.0));
        let more_resp = ui.interact(more, Id::unique(("context_card_more", c.id)), Sense::click());
        crate::anim::wash(ui, &more_resp, more, CornerRadius::same(RADIUS_CONTROL), t.hover);
        icons::paint(ui.painter(), widgets::icon_glyph_rect(more), Icon::Dots, t.icon);
        let more_resp = more_resp.tip(trf("More for {name}", &[("name", &c.name)]));
        crate::right::menu_popup(&more_resp).show(|ui| {
            if editor.is_none() && crate::right::menu_item(ui, tr("Edit"), "") {
                asked = Some(Act::Edit(c.id, size));
                ui.close();
            }
            if c.layer.is_some() && crate::right::menu_item(ui, tr("Unlink"), "") {
                asked = Some(Act::Unlink(c.id));
                ui.close();
            }
            if crate::right::menu_item(ui, tr("Remove from canvas"), "") {
                asked = Some(Act::ToRail(c.id));
                ui.close();
            }
            if crate::right::menu_item(ui, tr("Delete"), "") {
                asked = Some(Act::Delete(c.id));
                ui.close();
            }
        });
        // Edit, or Done while it is edited here, at the bottom right.
        let row = Rect::from_min_max(pos2(inner.min.x, inner.max.y - PILL_H), inner.max);
        let body = Rect::from_min_max(pos2(inner.min.x, head.max.y + GAP), pos2(inner.max.x, row.min.y - GAP));
        let mut actions = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if editor.is_some() {
            if context_panel::pill(&mut actions, tr("Done"), t.selected_row).clicked() {
                asked = Some(Act::Done);
            }
        } else {
            let er = context_panel::pill(&mut actions, tr("Edit"), t.field);
            a11y::named_button(&er, &trf("Edit {name}", &[("name", &c.name)]));
            if er.clicked() {
                asked = Some(Act::Edit(c.id, size));
            }
        }
        // Between header and button: the editor, or the text (selecting in it moves nothing).
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.expand(1.0).intersect(ui.clip_rect()));
        if let Some(editor) = editor {
            editor(&mut child);
        } else if c.text.trim().is_empty() {
            child.label(egui::RichText::new(tr("No text yet")).font(regular(12.0)).color(t.text_secondary));
        } else {
            egui::ScrollArea::vertical().id_salt(("context_card_body", c.id)).max_height(body.height()).auto_shrink([false, false]).show(
                &mut child,
                |ui| {
                    ui.set_width(body.width() - 8.0);
                    markdown::show(ui, &c.text, CARD_BLOCKS);
                },
            );
        }
        if let Some(a) = resize_handles(ui, t, c, rect, resize) {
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
fn resize_handles(ui: &mut Ui, t: &Tokens, c: &Card, rect: Rect, resize: &mut Option<CardResize>) -> Option<Act> {
    let inset = f32::from(RADIUS_PANEL);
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
        let resp = ui.interact(r, Id::unique((salt, c.id)), sense);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            *resize = Some(CardResize { id: c.id, from, start: rect.size(), size: rect.size(), axes });
        }
        if resp.dragged()
            && let Some(d) = resize.as_mut().filter(|d| d.id == c.id)
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let want = d.start + (p - d.from) * d.axes;
            let [w, h] = clamp_card_size([f64::from(want.x), f64::from(want.y)]);
            d.size = vec2(w as f32, h as f32);
        }
        if grip {
            let color = if resp.hovered() || resp.dragged() { t.text } else { t.icon_secondary };
            let end = rect.max - Vec2::splat(6.0);
            ui.painter().line_segment([pos2(end.x - 8.0, end.y), end], Stroke::new(1.5, color));
            ui.painter().line_segment([pos2(end.x, end.y - 8.0), end], Stroke::new(1.5, color));
            a11y::named_button(&resp, &trf("Resize {name}", &[("name", &c.name)]));
            a11y::describe(&resp, tr("Arrow keys change the size"));
            a11y::ring_around(ui, r, &resp);
            if resp.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() });
                });
                if let Some(d) = arrows(ui) {
                    asked = Some(Act::Resize(c.id, c.size + d));
                }
            }
        }
    }
    asked
}

/// Follow a press on the header: a drag moves the card (the drop is the caller's `Act::Move`).
fn drag_state(ui: &Ui, hr: &egui::Response, c: &Card, at: Pos2, drag: &mut Option<CardDrag>) {
    let pointer = ui.ctx().input(|i| i.pointer.interact_pos());
    if hr.drag_started()
        && let Some(p) = pointer
    {
        *drag = Some(CardDrag { id: c.id, grab: p - at, from: p, at, moved: false });
    }
    if let (Some(d), Some(p)) = (drag.as_mut().filter(|d| d.id == c.id), pointer)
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
