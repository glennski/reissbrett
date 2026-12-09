//! The stroke's geometry as pictures instead of words: where it sits on the edge (Inside, Center,
//! Outside), the cap of an end point or of every dash (flat, round, square) and the join at a
//! corner (miter, round, bevel). Each choice draws its effect, a row of them is one control, and
//! the one that applies is told by an outline and a fill as well as by colour.
//!
//! The pictures only illustrate the three values the stroke keeps; they decide nothing about how
//! the stroke renders. Every choice has a tooltip and a name for screen readers, and is a button the
//! keyboard reaches. When the selected layers disagree the row shows no choice as the one that
//! applies, and each says so ("Mixed"). The numeric Miter angle stays a field of its own in
//! [`super::stroke`].

use egui::{Color32, CornerRadius, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use reissbrett_doc::{StrokeAlign, StrokeCap, StrokeJoin};

use super::menu::{menu_item_with, menu_popup};
use super::stroke::{CAP_ART_W, cap_art, join_label};
use super::{Id, Tokens, a11y, tr, trf};
use crate::widgets::FIELD_H;

/// Which end of a line a cap picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// The line's start, on the left.
    Start,
    /// The line's end, on the right.
    End,
    /// One dash, capped at both ends.
    Dash,
}

/// What a choice draws.
#[derive(Clone, Copy)]
enum Glyph {
    /// A shape with its stroke on, in, or out of its edge.
    Position(StrokeKind),
    /// A line whose end is capped, beside a mark at the point where the path ends.
    Cap(StrokeCap, Ends),
    /// A line turning a corner.
    Join(StrokeJoin),
    /// A line ending in an arrowhead.
    Arrow(StrokeCap, Ends),
}

/// One choice of a row: what it is called (its tooltip and accessible name) and its picture.
struct Choice {
    name: String,
    glyph: Glyph,
}

/// The gap between the choices of a row.
const GAP: f32 = 2.0;

/// "Property: value" for a tooltip or a name: the visible label, then the choice.
fn named(property: &str, value: &str) -> String {
    trf("{property}: {value}", &[("property", &property), ("value", &value)])
}

/// A cap's name: the engine's, except for the plain end (`None`), which is a flat one.
fn cap_name(cap: StrokeCap) -> &'static str {
    match cap {
        StrokeCap::None => tr("Flat"),
        other => tr(other.label()),
    }
}

/// A row of `choices` in a group `width` wide, the one at `on` shown as the one that applies (an
/// outline and a fill), `mixed` when the layers disagree. Returns each choice's response.
fn segmented(ui: &mut Ui, base: Id, width: f32, choices: &[Choice], on: Option<usize>, mixed: bool) -> Vec<Response> {
    let t = Tokens::get(ui.ctx());
    let (group, _) = ui.allocate_exact_size(vec2(width, FIELD_H), Sense::hover());
    ui.painter().rect_filled(group, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.field);
    let n = choices.len().max(1) as f32;
    let each = ((width - 2.0 - GAP * (n - 1.0)) / n).max(12.0);
    let mut out = Vec::with_capacity(choices.len());
    for (i, choice) in choices.iter().enumerate() {
        let min = pos2(group.min.x + 1.0 + i as f32 * (each + GAP), group.min.y + 1.0);
        let rect = Rect::from_min_size(min, vec2(each, FIELD_H - 2.0));
        let resp = ui.interact(rect, base.with(i), Sense::click()).on_hover_text(choice.name.as_str());
        a11y::radio(&resp, &choice.name, on == Some(i));
        if mixed {
            a11y::describe(&resp, tr("Mixed"));
        }
        // Each choice sits 1 pt inside the group, so its corners are concentric with the group's.
        let inner = crate::theme::concentric(crate::theme::RADIUS_CONTROL, 1.0, rect.height().min(rect.width()));
        let (fill, ink) = if on == Some(i) {
            (t.selected_row, t.accent_text)
        } else if resp.hovered() {
            (t.hover, t.icon)
        } else {
            (Color32::TRANSPARENT, t.icon)
        };
        ui.painter().rect_filled(rect, inner, fill);
        if on == Some(i) {
            ui.painter().rect_stroke(rect, inner, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
        paint(ui.painter(), rect, ink, choice.glyph);
        out.push(resp);
    }
    out
}

/// A [`segmented`] row of the values `items` (value, name, picture); `current` is what the layers
/// share (`None`: they differ). Returns the value that was pressed, unless it already applies.
fn pick<T: Copy + PartialEq>(ui: &mut Ui, base: Id, width: f32, items: &[(T, String, Glyph)], current: Option<T>) -> Option<T> {
    let choices: Vec<Choice> = items.iter().map(|(_, name, glyph)| Choice { name: name.clone(), glyph: *glyph }).collect();
    let on = current.and_then(|c| items.iter().position(|(v, ..)| *v == c));
    let responses = segmented(ui, base, width, &choices, on, current.is_none());
    let (value, ..) = items.get(responses.iter().position(Response::clicked)?)?;
    (current != Some(*value)).then_some(*value)
}

/// Stroke position: the stroke inside, centred on, or outside the layer's edge.
pub(super) fn position(ui: &mut Ui, width: f32, current: Option<StrokeAlign>) -> Option<StrokeAlign> {
    let items = [
        (StrokeAlign::Inside, tr("Stroke inside the edge").to_string(), Glyph::Position(StrokeKind::Inside)),
        (StrokeAlign::Center, tr("Stroke centered on the edge").to_string(), Glyph::Position(StrokeKind::Middle)),
        (StrokeAlign::Outside, tr("Stroke outside the edge").to_string(), Glyph::Position(StrokeKind::Outside)),
    ];
    pick(ui, Id::unique("stroke_position"), width, &items, current)
}

/// The join of a stroke's corners; `Miter angle` stays its own number field beside it.
pub(super) fn join(ui: &mut Ui, width: f32, current: Option<StrokeJoin>) -> Option<StrokeJoin> {
    let items = StrokeJoin::ALL.map(|j| (j, named(tr("Join|stroke"), join_label(j)), Glyph::Join(j)));
    pick(ui, Id::unique("stroke_join"), width, &items, current)
}

/// The cap of every dash of a dashed stroke: flat, round or square.
pub(super) fn dash_cap(ui: &mut Ui, width: f32, current: Option<StrokeCap>) -> Option<StrokeCap> {
    let items = StrokeCap::DASH.map(|c| (c, named(tr("Dash cap"), cap_name(c)), Glyph::Cap(c, Ends::Dash)));
    pick(ui, Id::unique("stroke_dash_cap"), width, &items, current)
}

/// The caps a line's end can have without an arrowhead, as the first three choices of
/// [`end_point`].
const PLAIN: [StrokeCap; 3] = StrokeCap::DASH;

/// The cap at the start (`start`) or end of an open path: flat, round and square as choices, and a
/// fourth that opens the arrowheads (the choice that applies while one is set).
pub(super) fn end_point(ui: &mut Ui, width: f32, start: bool, current: Option<StrokeCap>) -> Option<StrokeCap> {
    let label = if start { tr("Start point") } else { tr("End point") };
    let ends = if start { Ends::Start } else { Ends::End };
    let mut choices: Vec<Choice> = PLAIN.iter().map(|&c| Choice { name: named(label, cap_name(c)), glyph: Glyph::Cap(c, ends) }).collect();
    let arrow = current.filter(|c| c.is_arrow());
    let shown = arrow.unwrap_or(StrokeCap::TriangleArrow);
    let arrows_name = named(label, if arrow.is_some() { tr(shown.label()) } else { tr("Arrowheads") });
    choices.push(Choice { name: arrows_name.clone(), glyph: Glyph::Arrow(shown, ends) });
    let on = current.map(|c| PLAIN.iter().position(|p| *p == c).unwrap_or(PLAIN.len()));
    let responses = segmented(ui, Id::unique(("stroke_end_point", start)), width, &choices, on, current.is_none());
    let mut picked =
        responses.iter().take(PLAIN.len()).position(Response::clicked).and_then(|i| PLAIN.get(i).copied()).filter(|c| current != Some(*c));
    if let Some(more) = responses.get(PLAIN.len()) {
        a11y::menu_button(more, &arrows_name, a11y::menu_open(more));
        menu_popup(more).show(|ui| {
            for c in StrokeCap::ALL.into_iter().filter(|c| c.is_arrow()) {
                if menu_item_with(ui, tr(c.label()), "", CAP_ART_W, |p, r, col| cap_art(p, r, col, c, start)) {
                    picked = Some(c);
                    ui.close();
                }
            }
        });
    }
    picked
}

/// Draw `glyph` in `rect` (a choice's button), in `ink`.
fn paint(p: &Painter, rect: Rect, ink: Color32, glyph: Glyph) {
    match glyph {
        Glyph::Position(kind) => position_glyph(p, rect, ink, kind),
        Glyph::Cap(cap, ends) => cap_glyph(p, rect, ink, cap, ends),
        Glyph::Join(join) => join_glyph(p, rect, ink, join),
        Glyph::Arrow(cap, ends) => arrow_glyph(p, rect, ink, cap, ends == Ends::Start),
    }
}

/// A shape (tinted) with a 2.5 pt stroke on its edge: inside the shape, across the edge, or outside
/// it, so the stroke is seen against the boundary it is measured from.
fn position_glyph(p: &Painter, r: Rect, ink: Color32, kind: StrokeKind) {
    let shape = Rect::from_center_size(r.center(), vec2(12.0, 9.0));
    p.rect_filled(shape, 0.0, ink.gamma_multiply(0.3));
    p.rect_stroke(shape, 0.0, Stroke::new(2.5, ink), kind);
}

/// A line 6 pt thick with the cap `cap` at the end the picture shows, and a hairline across the
/// line where the path itself ends, so a round or square cap is seen reaching past it and a flat
/// one stopping at it.
fn cap_glyph(p: &Painter, r: Rect, ink: Color32, cap: StrokeCap, ends: Ends) {
    const HALF: f32 = 3.0;
    let y = r.center().y;
    let (left, right, cap_left, cap_right) = match ends {
        Ends::End => (r.min.x + 2.0, r.max.x - 6.0, false, true),
        Ends::Start => (r.min.x + 6.0, r.max.x - 2.0, true, false),
        Ends::Dash => (r.min.x + 6.0, r.max.x - 6.0, true, true),
    };
    p.rect_filled(Rect::from_min_max(pos2(left, y - HALF), pos2(right, y + HALF)), 0.0, ink);
    for (x, outward, capped) in [(left, -1.0_f32, cap_left), (right, 1.0, cap_right)] {
        if !capped {
            continue;
        }
        match cap.shape() {
            StrokeCap::Round => {
                p.circle_filled(pos2(x, y), HALF, ink);
            }
            StrokeCap::Square => {
                let (a, b) = (x.min(x + outward * HALF), x.max(x + outward * HALF));
                p.rect_filled(Rect::from_min_max(pos2(a, y - HALF), pos2(b, y + HALF)), 0.0, ink);
            }
            _ => {}
        }
        p.line_segment([pos2(x, y - 7.0), pos2(x, y + 7.0)], Stroke::new(1.0, ink.gamma_multiply(0.55)));
    }
}

/// A small arrowhead on the line's end (its start when `start`), as the menu shows it.
fn arrow_glyph(p: &Painter, r: Rect, ink: Color32, cap: StrokeCap, start: bool) {
    let y = r.center().y;
    let (tail, tip, d) = if start { (r.max.x - 3.0, r.min.x + 3.0, -1.0_f32) } else { (r.min.x + 3.0, r.max.x - 3.0, 1.0) };
    let at = |back: f32, dy: f32| pos2(tip - d * back, y + dy);
    let line = |to: f32| {
        p.line_segment([pos2(tail, y), at(to, 0.0)], Stroke::new(1.5, ink));
    };
    let fill = |pts: Vec<egui::Pos2>| {
        p.add(egui::Shape::convex_polygon(pts, ink, Stroke::NONE));
    };
    match cap {
        StrokeCap::LineArrow => {
            line(0.0);
            p.add(egui::Shape::line(vec![at(4.5, -4.5), at(0.0, 0.0), at(4.5, 4.5)], Stroke::new(1.5, ink)));
        }
        StrokeCap::ReversedTriangle => {
            line(6.0);
            fill(vec![at(6.0, 0.0), at(0.0, -3.5), at(0.0, 3.5)]);
        }
        StrokeCap::CircleFilled => {
            line(3.5);
            p.circle_filled(at(3.5, 0.0), 3.5, ink);
        }
        StrokeCap::DiamondFilled => {
            line(4.0);
            fill(vec![at(0.0, 0.0), at(4.0, -4.0), at(8.0, 0.0), at(4.0, 4.0)]);
        }
        _ => {
            line(5.0);
            fill(vec![at(0.0, 0.0), at(6.0, -3.5), at(6.0, 3.5)]);
        }
    }
}

/// A 4.5 pt line turning a corner at its top, with the corner joined as `join` says: a point, a
/// flat cut, or a rounding.
fn join_glyph(p: &Painter, r: Rect, ink: Color32, join: StrokeJoin) {
    const HALF: f32 = 2.25;
    let apex = pos2(r.center().x, r.center().y - 2.0);
    let (a, b) = (apex + vec2(-5.0, 8.0), apex + vec2(5.0, 8.0));
    let (d1, d2) = ((apex - a).normalized(), (b - apex).normalized());
    // The side of each leg that faces away from the other one: the outside of the corner.
    let outer = |d: Vec2, other: Vec2| {
        let n = vec2(-d.y, d.x);
        if n.dot(other) > 0.0 { -n } else { n }
    };
    let (o1, o2) = (outer(d1, b - apex), outer(d2, a - apex));
    for (from, to, n) in [(a, apex, o1), (apex, b, o2)] {
        let off = n * HALF;
        p.add(egui::Shape::convex_polygon(vec![from + off, to + off, to - off, from - off], ink, Stroke::NONE));
    }
    match join {
        StrokeJoin::Round => {
            p.circle_filled(apex, HALF, ink);
        }
        StrokeJoin::Bevel => {
            p.add(egui::Shape::convex_polygon(vec![apex, apex + o1 * HALF, apex + o2 * HALF], ink, Stroke::NONE));
        }
        StrokeJoin::Miter => {
            let tip = apex + (o1 + o2) * HALF / (1.0 + o1.dot(o2));
            p.add(egui::Shape::convex_polygon(vec![apex, apex + o1 * HALF, tip, apex + o2 * HALF], ink, Stroke::NONE));
        }
    }
}
