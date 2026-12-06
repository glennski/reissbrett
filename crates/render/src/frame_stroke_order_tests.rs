//! A frame that doesn't clip its content strokes under its children, so a child laid over its edge
//! covers the border; a clipping frame strokes over them.

use reissbrett_color::{Color, Paint};
use reissbrett_doc::{Document, NodeKind, StrokeAlign};

use crate::{Pixmap, View, render_nodes_into};

/// The colour at a point on the top edge of a frame with a black 4px inside stroke, under a red
/// child laid across that edge, the frame clipping its content or not.
fn edge_pixel(clip: bool) -> (u8, u8, u8) {
    let mut d = Document::new("strokes");
    let p = d.first_page().unwrap();
    let f = d.create(p, NodeKind::Frame, "F", 100.0, 100.0, 100.0, 100.0).unwrap();
    let c = d.create(f, NodeKind::Rectangle, "C", 20.0, -10.0, 60.0, 20.0).unwrap();
    d.get_mut(c).unwrap().fills = vec![Paint::solid(Color::from_hex("FF0000").unwrap())];
    let n = d.get_mut(f).unwrap();
    (n.clip, n.strokes) = (clip, vec![Paint::solid(Color::BLACK)]);
    (n.stroke.weight, n.stroke.align) = (4.0, StrokeAlign::Inside);
    let mut pix = Pixmap::new(300, 300).unwrap();
    render_nodes_into(&d, &[f], &View { origin: (0.0, 0.0), scale: 1.0, width: 300, height: 300 }, &mut pix);
    let px = pix.pixel(150, 102).unwrap();
    (px.red(), px.green(), px.blue())
}

#[test]
fn an_unclipped_frames_children_cover_its_stroke() {
    let (r, g, b) = edge_pixel(false);
    assert!(r > 200 && g < 50 && b < 50, "the child shows over the border: {:?}", (r, g, b));
}

#[test]
fn a_clipping_frames_stroke_covers_its_children() {
    let (r, g, b) = edge_pixel(true);
    assert!(r < 50 && g < 50 && b < 50, "the border shows over the child: {:?}", (r, g, b));
}

/// A red child laid across the top edge of a 100 x 100 frame at (100, 100) with a black 4px inside
/// stroke, drawn the way the canvas draws a page (`render_view` with the preview options) on white; `child_alpha` is the child's own opacity, `frame_opacity` the frame's.
fn canvas_pixel(clip: bool, child_alpha: f32, frame_opacity: f32, at: (u32, u32)) -> (i32, i32, i32) {
    let mut d = Document::new("strokes");
    let p = d.first_page().unwrap();
    let f = d.create(p, NodeKind::Frame, "F", 100.0, 100.0, 100.0, 100.0).unwrap();
    let c = d.create(f, NodeKind::Rectangle, "C", 20.0, -10.0, 60.0, 20.0).unwrap();
    d.get_mut(c).unwrap().fills = vec![Paint::solid(Color::from_hex("FF0000").unwrap())];
    d.get_mut(c).unwrap().opacity = child_alpha;
    let n = d.get_mut(f).unwrap();
    (n.clip, n.fills, n.opacity, n.strokes) = (clip, vec![], frame_opacity, vec![Paint::solid(Color::BLACK)]);
    (n.stroke.weight, n.stroke.align) = (4.0, StrokeAlign::Inside);
    let view = View { origin: (0.0, 0.0), scale: 1.0, width: 300, height: 300 };
    let opts = crate::Options { background: Some(Color::WHITE), lod: true, ..Default::default() };
    let pix = crate::render_view(&d, p, &view, &opts).unwrap();
    let px = pix.pixel(at.0, at.1).unwrap();
    (i32::from(px.red()), i32::from(px.green()), i32::from(px.blue()))
}

#[test]
fn the_canvas_draws_the_stroke_under_an_unclipped_frames_children_and_over_a_clipping_frames() {
    // On the border, under the child.
    let (r, g, b) = canvas_pixel(false, 1.0, 1.0, (150, 102));
    assert!(r > 200 && g < 50 && b < 50, "the child covers the border: {:?}", (r, g, b));
    let (r, g, b) = canvas_pixel(true, 1.0, 1.0, (150, 102));
    assert!(r < 50 && g < 50 && b < 50, "the border covers the child: {:?}", (r, g, b));
    // Along the border away from the child it shows either way.
    for clip in [false, true] {
        let (r, g, b) = canvas_pixel(clip, 1.0, 1.0, (110, 102));
        assert!(r < 50 && g < 50 && b < 50, "the border shows beside the child (clip {clip}): {:?}", (r, g, b));
    }
}

#[test]
fn a_see_through_child_shows_the_border_through_it_only_when_the_frame_does_not_clip() {
    // The red at half strength over the border (unclipped) is dark red; under it (clipped) the
    // border is black, and the child's red is hidden. How much redder than grey the pixel is says
    // which was on top.
    let redness = |(r, g, _): (i32, i32, i32)| r - g;
    let unclipped = redness(canvas_pixel(false, 0.5, 1.0, (150, 102)));
    let clipped = redness(canvas_pixel(true, 0.5, 1.0, (150, 102)));
    assert!(unclipped > clipped + 60, "the child is on top without clipping ({unclipped} against {clipped})");
}

#[test]
fn the_order_holds_inside_a_see_through_frame() {
    // A frame at half opacity is drawn on a layer of its own, then laid over the page: the order
    // inside the layer is the same.
    let redness = |(r, g, _): (i32, i32, i32)| r - g;
    let unclipped = redness(canvas_pixel(false, 1.0, 0.5, (150, 102)));
    let clipped = redness(canvas_pixel(true, 1.0, 0.5, (150, 102)));
    assert!(unclipped > clipped + 40, "the child is on top without clipping ({unclipped} against {clipped})");
}

#[test]
fn nested_frames_each_follow_their_own_clipping() {
    // An outer frame that doesn't clip, black stroke, a red child across its top edge; inside it a
    // clipping frame with a green stroke and a blue child laid across its left edge.
    let mut d = Document::new("nested");
    let p = d.first_page().unwrap();
    let outer = d.create(p, NodeKind::Frame, "O", 100.0, 100.0, 200.0, 200.0).unwrap();
    let red = d.create(outer, NodeKind::Rectangle, "R", 20.0, -10.0, 60.0, 20.0).unwrap();
    let inner = d.create(outer, NodeKind::Frame, "I", 100.0, 100.0, 80.0, 80.0).unwrap();
    let blue = d.create(inner, NodeKind::Rectangle, "B", -10.0, 20.0, 20.0, 20.0).unwrap();
    d.get_mut(red).unwrap().fills = vec![Paint::solid(Color::from_hex("FF0000").unwrap())];
    d.get_mut(blue).unwrap().fills = vec![Paint::solid(Color::from_hex("0000FF").unwrap())];
    for (id, clip, stroke) in [(outer, false, Color::BLACK), (inner, true, Color::from_hex("00FF00").unwrap())] {
        let n = d.get_mut(id).unwrap();
        (n.clip, n.fills, n.strokes) = (clip, vec![], vec![Paint::solid(stroke)]);
        (n.stroke.weight, n.stroke.align) = (4.0, StrokeAlign::Inside);
    }
    let mut pix = Pixmap::new(400, 400).unwrap();
    render_nodes_into(&d, &[outer], &View { origin: (0.0, 0.0), scale: 1.0, width: 400, height: 400 }, &mut pix);
    let at = |x, y| {
        let px = pix.pixel(x, y).unwrap();
        (px.red(), px.green(), px.blue())
    };
    let (r, g, b) = at(150, 102);
    assert!(r > 200 && g < 50 && b < 50, "outer: the red child covers the outer border: {:?}", (r, g, b));
    let (r, g, b) = at(202, 230);
    assert!(g > 200 && r < 50 && b < 50, "inner: the green border covers the blue child: {:?}", (r, g, b));
    let (r, g, b) = at(207, 230);
    assert!(b > 200 && r < 50 && g < 50, "inner: the blue child shows inside the border: {:?}", (r, g, b));
}
