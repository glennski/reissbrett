//! A frame that doesn't clip its content exports its stroke before its children, as the renderer
//! paints it; one that clips strokes over them.

use reissbrett_color::{Color, Paint};
use reissbrett_doc::{Document, NodeKind, StrokeAlign};

use crate::{SvgOptions, export_svg};

/// Where the frame's black stroke and its red child's fill start in the SVG of a frame, clipping
/// its content or not.
fn order(clip: bool) -> (usize, usize) {
    let mut d = Document::new("stroke order");
    let p = d.first_page().unwrap();
    let f = d.create(p, NodeKind::Frame, "F", 0.0, 0.0, 100.0, 100.0).unwrap();
    let c = d.create(f, NodeKind::Rectangle, "C", 20.0, -10.0, 60.0, 20.0).unwrap();
    d.get_mut(c).unwrap().fills = vec![Paint::solid(Color::from_hex("FF0000").unwrap())];
    let n = d.get_mut(f).unwrap();
    (n.clip, n.fills, n.strokes) = (clip, vec![], vec![Paint::solid(Color::from_hex("00AA00").unwrap())]);
    (n.stroke.weight, n.stroke.align) = (4.0, StrokeAlign::Inside);
    let svg = export_svg(&d, &[f], &SvgOptions::default()).unwrap().to_lowercase();
    (svg.find("#00aa00").expect(&svg), svg.find("#ff0000").expect(&svg))
}

#[test]
fn an_unclipped_frames_stroke_is_written_before_its_children() {
    let (stroke, child) = order(false);
    assert!(stroke < child);
}

#[test]
fn a_clipping_frames_stroke_is_written_after_its_children() {
    let (stroke, child) = order(true);
    assert!(child < stroke);
}

/// An outer frame with a green stroke and a red child, around a frame with a blue stroke and an
/// orange child; `outer_clip` and `inner_clip` say which of the two clip their content, and
/// `opacity` is the outer frame's. Where each colour first appears in the SVG: the outer stroke,
/// the red child, the orange child and the inner stroke.
fn nested(outer_clip: bool, inner_clip: bool, opacity: f32) -> [usize; 4] {
    let mut d = Document::new("nested stroke order");
    let p = d.first_page().unwrap();
    let outer = d.create(p, NodeKind::Frame, "O", 0.0, 0.0, 200.0, 200.0).unwrap();
    let red = d.create(outer, NodeKind::Rectangle, "R", 20.0, -10.0, 60.0, 20.0).unwrap();
    let inner = d.create(outer, NodeKind::Frame, "I", 100.0, 100.0, 80.0, 80.0).unwrap();
    let orange = d.create(inner, NodeKind::Rectangle, "B", -10.0, 20.0, 20.0, 20.0).unwrap();
    d.get_mut(red).unwrap().fills = vec![Paint::solid(Color::from_hex("FF0000").unwrap())];
    d.get_mut(orange).unwrap().fills = vec![Paint::solid(Color::from_hex("FFAA00").unwrap())];
    for (id, clip, stroke) in [(outer, outer_clip, "00AA00"), (inner, inner_clip, "0000CC")] {
        let n = d.get_mut(id).unwrap();
        (n.clip, n.fills, n.strokes) = (clip, vec![], vec![Paint::solid(Color::from_hex(stroke).unwrap())]);
        (n.stroke.weight, n.stroke.align) = (4.0, StrokeAlign::Inside);
    }
    d.get_mut(outer).unwrap().opacity = opacity;
    let svg = export_svg(&d, &[outer], &SvgOptions::default()).unwrap().to_lowercase();
    ["#00aa00", "#ff0000", "#ffaa00", "#0000cc"].map(|c| svg.find(c).unwrap_or_else(|| panic!("{c} in {svg}")))
}

#[test]
fn nested_frames_write_each_stroke_by_their_own_clipping() {
    // The outer frame doesn't clip: its stroke comes before everything inside it. The inner one
    // does: its stroke comes after its own child.
    let [outer_stroke, red, orange, inner_stroke] = nested(false, true, 1.0);
    assert!(outer_stroke < red && outer_stroke < orange, "the outer stroke is under what is inside");
    assert!(orange < inner_stroke, "the inner stroke is over its child");
    // The other way round: the outer stroke over everything, the inner one under its child.
    let [outer_stroke, red, orange, inner_stroke] = nested(true, false, 1.0);
    assert!(red < outer_stroke && inner_stroke < orange && orange < outer_stroke);
}

#[test]
fn a_see_through_frame_keeps_the_order() {
    let [outer_stroke, red, ..] = nested(false, false, 0.5);
    assert!(outer_stroke < red, "under its children, in its own group");
    let [outer_stroke, red, ..] = nested(true, false, 0.5);
    assert!(red < outer_stroke, "over its children, in its own group");
}
