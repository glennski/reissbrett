//! Context cards on the canvas (RSB-115): the entries that sit free on the page or are bound to a
//! layer, drawn above the design at their place. A bound card follows its layer (a frame, a
//! component, an auto layout frame) and lies outside any layout flow, because the entries are not
//! layers: they are stored beside the layer tree. A thin line joins a bound card to its layer.
//!
//! A card shows its title and the formatted start of its text. Its header drags it (a drop is
//! `context.move`); with the keyboard on the header the arrows move it by a small step, Shift by a
//! larger one, and Enter opens the entry in the Context tab, the one editor every entry shares. F6
//! on the canvas steps through the headers (`a11y::card_stop`).
//! The card's menu unlinks, returns it to the rail or deletes it, always through the `context.*`
//! commands.

use egui::{Align2, Color32, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_doc::ContextSite;
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::context_panel::{self, CardDrag, FLASH_SECS};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::{markdown, widgets};

const CARD_W: f32 = 232.0;
const HEADER_H: f32 = 28.0;
/// The tallest the text of a card grows before it scrolls.
const BODY_MAX_H: f32 = 160.0;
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
    icon: Icon,
    /// Page coordinates of the card's top-left corner.
    x: f64,
    y: f64,
    /// The bound layer's name and its bounds on the screen.
    layer: Option<(String, Rect)>,
}

/// What a card asked for.
enum Act {
    Open(u64),
    Move(u64, Pos2),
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
                icon: context_panel::state_icon(doc.context_site(e)),
                x,
                y,
                layer: target.and_then(|t| {
                    let b = doc.world_bounds(t)?;
                    let (a, z) = (app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1));
                    Some((doc.node(t).map(|n| n.name.clone()).unwrap_or_default(), Rect::from_two_pos(a, z)))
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
    if list.is_empty() {
        app.ui.context.drag = None;
        app.ui.context.card_focus = None;
        return;
    }
    let t = Tokens::get(ctx);
    let now = ctx.input(|i| i.time);
    let uid = app.session.ds().map_or(0, |d| d.uid);
    let selected = app.ui.context.selected(uid);
    let flash = app.ui.context.flash;
    let mut drag = app.ui.context.drag;
    let focus = app.ui.context.card_focus;
    let mut focused = false;
    let links = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::unique("context_links"))).with_clip_rect(canvas);
    let accent = crate::theme::canvas_accent(ctx);
    let mut asked: Option<Act> = None;
    for c in &list {
        let dragged = drag.filter(|d| d.id == c.id && d.moved);
        let at = dragged.map_or_else(|| app.to_screen(c.x, c.y), |d| d.at);
        // Far outside the canvas: not drawn. One that is drawn is held inside the canvas (below):
        // a card is a layer above the panels, so one straddling the edge would cover them.
        let away = at.x > canvas.max.x || at.y > canvas.max.y || at.x + CARD_W < canvas.min.x || at.y + BODY_MAX_H + HEADER_H + 40.0 < canvas.min.y;
        if away && dragged.is_none() {
            continue;
        }
        let outline = match flash {
            Some((id, since)) if id == c.id && now - since < FLASH_SECS => Some((accent, 3.0)),
            _ if selected == Some(c.id) => Some((accent, 1.5)),
            _ => None,
        };
        let out = egui::Area::new(Id::unique(("context_card", c.id)))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .constrain_to(canvas)
            .show(ctx, |ui| card(ui, &t, c, at, &mut drag, outline, focus == Some(c.id)));
        focused |= focus == Some(c.id);
        if let Some((_, layer)) = &c.layer {
            // From the header's nearest point to the layer's nearest point.
            let from = Rect::from_min_size(out.response.rect.min, vec2(CARD_W, HEADER_H)).clamp(layer.center());
            let to = layer.clamp(from);
            links.line_segment([from, to], Stroke::new(1.0, accent));
            links.circle_filled(to, 2.5, accent);
        }
        if let Some(a) = out.inner {
            asked = Some(a);
        }
    }
    app.ui.context.drag = drag;
    // Kept until the card is drawn (a page switch takes a frame); dropped when no card of this page is it.
    if focused || focus.is_some_and(|id| !list.iter().any(|c| c.id == id)) {
        app.ui.context.card_focus = None;
    }
    match asked {
        Some(Act::Open(id)) => context_panel::open_editor(app, id),
        Some(Act::Move(id, to)) => {
            let p = app.to_page(to);
            app.run("context.move", json!({"id": id, "x": p.x, "y": p.y}));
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
                app.toast(trf("{name} is back in the rail", &[("name", &n)]));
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

/// One card at `at` (screen). The header drags it and names it; its menu has the rest.
fn card(
    ui: &mut Ui,
    t: &Tokens,
    c: &Card,
    at: Pos2,
    drag: &mut Option<CardDrag>,
    outline: Option<(Color32, f32)>,
    take_keyboard: bool,
) -> Option<Act> {
    let mut asked = None;
    let frame = egui::Frame::NONE
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border_strong))
        .corner_radius(CornerRadius::same(8))
        .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: t.shadow });
    let shown = frame.show(ui, |ui| {
        ui.set_width(CARD_W);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        a11y::container(ui, egui::accesskit::Role::Group, &trf("Context card {name}", &[("name", &c.name)]));
        // The header: icon and name, the drag handle, and the buttons.
        let (head, _) = ui.allocate_exact_size(vec2(CARD_W, HEADER_H), Sense::hover());
        let handle = Rect::from_min_max(head.min, pos2(head.max.x - 2.0 * 24.0 - 6.0, head.max.y));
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
        let hover = hr.hovered() || hr.has_focus() || hr.dragged();
        if hover {
            ui.painter().rect_filled(handle, CornerRadius { nw: 8, ne: 0, sw: 0, se: 0 }, t.hover);
        }
        let icon = Rect::from_center_size(pos2(head.min.x + 16.0, head.center().y), vec2(16.0, 16.0));
        icons::paint(ui.painter(), icon, c.icon, t.icon);
        let room = (handle.width() - 34.0).max(20.0);
        let shown = widgets::elide_font(ui, &c.name, room, semibold(12.0));
        ui.painter().text(pos2(head.min.x + 30.0, head.center().y), Align2::LEFT_CENTER, shown, semibold(12.0), t.text);
        a11y::named_button(&hr, &c.name);
        a11y::describe(&hr, &c.state);
        a11y::describe(&hr, tr("Enter opens it in the Context tab; arrow keys move it"));
        a11y::ring_around(ui, handle, &hr);
        let hr = hr.on_hover_text(c.state.as_str());
        if hr.hovered() || hr.dragged() {
            ui.ctx().set_cursor_icon(if hr.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        drag_state(ui, &hr, c, at, drag);
        if hr.clicked() && !drag.is_some_and(|d| d.moved) {
            asked = Some(Act::Open(c.id));
        }
        if hr.has_focus()
            && let Some(to) = arrow_move(ui, at)
        {
            asked = Some(Act::Move(c.id, to));
        }
        // The buttons sit at the right end of the header.
        let edit = Rect::from_min_size(pos2(head.max.x - 48.0, head.min.y + 2.0), vec2(24.0, 24.0));
        let more = Rect::from_min_size(pos2(head.max.x - 24.0, head.min.y + 2.0), vec2(24.0, 24.0));
        if widgets::icon_button_at(
            ui,
            Id::unique(("context_card_edit", c.id)),
            edit,
            Icon::Pencil,
            &trf("Edit {name} in the Context tab", &[("name", &c.name)]),
        ) {
            asked = Some(Act::Open(c.id));
        }
        let more_resp = ui.interact(more, Id::unique(("context_card_more", c.id)), Sense::click());
        if more_resp.hovered() {
            ui.painter().rect_filled(more, CornerRadius::same(5), t.hover);
        }
        icons::paint(ui.painter(), widgets::icon_glyph_rect(more), Icon::Dots, t.icon);
        let more_resp = more_resp.tip(trf("More for {name}", &[("name", &c.name)]));
        crate::right::menu_popup(&more_resp).show(|ui| {
            if crate::right::menu_item(ui, tr("Edit in the Context tab"), "") {
                asked = Some(Act::Open(c.id));
                ui.close();
            }
            if c.layer.is_some() && crate::right::menu_item(ui, tr("Unlink"), "") {
                asked = Some(Act::Unlink(c.id));
                ui.close();
            }
            if crate::right::menu_item(ui, tr("Return to rail"), "") {
                asked = Some(Act::ToRail(c.id));
                ui.close();
            }
            if crate::right::menu_item(ui, tr("Delete"), "") {
                asked = Some(Act::Delete(c.id));
                ui.close();
            }
        });
        ui.painter().line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0, t.border));
        // The text.
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(CARD_W - 20.0);
            if c.text.trim().is_empty() {
                ui.label(egui::RichText::new(tr("No text yet")).font(regular(11.0)).color(t.text_secondary));
            } else {
                egui::ScrollArea::vertical().id_salt(("context_card_body", c.id)).max_height(BODY_MAX_H).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(CARD_W - 28.0);
                    markdown::show(ui, &c.text, CARD_BLOCKS);
                });
            }
            if let Some((layer, _)) = &c.layer {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(trf("Follows {layer}", &[("layer", layer)])).font(regular(10.5)).color(t.text_secondary))
                        .truncate(),
                );
            }
        });
    });
    if let Some((color, width)) = outline {
        ui.painter().rect_stroke(shown.response.rect, CornerRadius::same(8), Stroke::new(width, color), StrokeKind::Outside);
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

/// The card's new top-left corner when an arrow key is pressed with the keyboard on its header.
fn arrow_move(ui: &Ui, at: Pos2) -> Option<Pos2> {
    let step = if ui.input(|i| i.modifiers.shift) { BIG_STEP } else { STEP };
    let mut d = vec2(0.0, 0.0);
    ui.input_mut(|i| {
        for (key, v) in [
            (Key::ArrowLeft, vec2(-step, 0.0)),
            (Key::ArrowRight, vec2(step, 0.0)),
            (Key::ArrowUp, vec2(0.0, -step)),
            (Key::ArrowDown, vec2(0.0, step)),
        ] {
            // With or without Shift: both move the card.
            if i.consume_key(Modifiers::NONE, key) || i.consume_key(Modifiers::SHIFT, key) {
                d += v;
            }
        }
    });
    (d != vec2(0.0, 0.0)).then_some(at + d)
}

/// The end of a drag: the card's drop point, once the button is up.
pub fn finish_drag(app: &mut FigApp, ctx: &egui::Context) {
    let Some(d) = app.ui.context.drag else { return };
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    app.ui.context.drag = None;
    if d.moved {
        let p = app.to_page(d.at);
        app.run("context.move", json!({"id": d.id, "x": p.x, "y": p.y}));
    }
}
