//! Where everything of the editor's window goes, computed in one place from what is open and how
//! wide it was asked to be: a pure function, so the arrangement is the same whatever order things
//! draw in, and tests read it without a window.
//!
//! Two rectangles are kept apart: [`Layout::background`], which the workspace paints (the page and
//! the canvas's image run under the floating panes), and [`Layout::canvas`], the free area the
//! document is fitted to, zoomed in, hit-tested and ruled.

use egui::{Rect, pos2};

use crate::theme::WORKSPACE_INSET;
use crate::{fit_panels, state::MOBILE_STRIP};

/// What the arrangement depends on.
#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// The window below the top bar.
    pub area: Rect,
    /// A right-to-left interface: the start side is on the right.
    pub mirrored: bool,
    /// Hide UI: no shell at all, the canvas takes the area.
    pub hidden: bool,
    /// A narrow window: one side panel at a time, over the whole width less the button strip.
    pub narrow: bool,
    /// The rail takes a column of its own (it doesn't while hidden or when it hides itself).
    pub rail: bool,
    /// The widths asked for the open side panels; `None`: closed.
    pub left: Option<f32>,
    pub right: Option<f32>,
    /// The dock under the canvas (the motion timeline) shows; its height follows the room.
    pub dock: bool,
}

/// The arranged window. A pane is the column a panel lives in; its visible surface is inset in it
/// (see [`crate::shell::panel`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The workspace: what its background and the canvas's image cover.
    pub background: Rect,
    pub rail: Option<Rect>,
    /// The start-side pane (Layers and the other rail tabs).
    pub left: Option<Rect>,
    /// The end-side pane (the inspector).
    pub right: Option<Rect>,
    pub dock: Option<Rect>,
    /// The free canvas area: fit, zoom, hit tests and rulers.
    pub canvas: Rect,
}

/// The column of `width` at the start (or end) side of `area`, which is shortened by it.
fn take(area: &mut Rect, width: f32, start: bool, mirrored: bool) -> Rect {
    let width = width.clamp(0.0, area.width().max(0.0));
    let mut column = *area;
    if start != mirrored {
        column.max.x = area.min.x + width;
        area.min.x = column.max.x;
    } else {
        column.min.x = area.max.x - width;
        area.max.x = column.min.x;
    }
    column
}

pub fn solve(input: &Input) -> Layout {
    let Input { area, mirrored, hidden, narrow, .. } = *input;
    if hidden {
        return Layout { background: area, rail: None, left: None, right: None, dock: None, canvas: area };
    }
    let mut rest = area;
    let rail = input.rail.then(|| take(&mut rest, crate::layers::RAIL_WIDTH, true, mirrored));
    // The gutter around the workspace: below, and on each side the rail doesn't already have it.
    let gutter = WORKSPACE_INSET;
    rest.max.y = (rest.max.y - gutter).max(rest.min.y);
    if rail.is_none() {
        take(&mut rest, gutter, true, mirrored);
    }
    take(&mut rest, gutter, false, mirrored);
    let background = rest;
    let (left_width, right_width) = if narrow {
        let w = (rest.width() - MOBILE_STRIP).max(0.0);
        (input.left.map_or(0.0, |_| w), input.right.map_or(0.0, |_| w))
    } else {
        fit_panels(rest.width(), input.left, input.right)
    };
    let left = input.left.map(|_| take(&mut rest, left_width, true, mirrored));
    let right = input.right.map(|_| take(&mut rest, right_width, false, mirrored));
    let dock = input.dock.then(|| {
        let height = crate::motion_panel::dock_height(rest.height()) + crate::motion_panel::DOCK_GAP;
        let top = (rest.max.y - height).max(rest.min.y);
        let dock = Rect::from_min_max(pos2(rest.min.x, top), rest.max);
        rest.max.y = top;
        dock
    });
    Layout { background, rail, left, right, dock, canvas: rest }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::RAIL_WIDTH;
    use egui::vec2;

    fn window(w: f32, h: f32) -> Input {
        Input {
            area: Rect::from_min_size(pos2(0.0, 40.0), vec2(w, h - 40.0)),
            mirrored: false,
            hidden: false,
            narrow: false,
            rail: true,
            left: Some(240.0),
            right: Some(272.0),
            dock: false,
        }
    }

    /// The parts of a layout that must not cover each other.
    fn parts(l: &Layout) -> Vec<Rect> {
        [l.rail, l.left, l.right, l.dock, Some(l.canvas)].into_iter().flatten().collect()
    }

    fn assert_apart(l: &Layout, why: &str) {
        let parts = parts(l);
        for (i, a) in parts.iter().enumerate() {
            for b in &parts[i + 1..] {
                let both = a.intersect(*b);
                assert!(!both.is_positive() || both.width() < 0.01 || both.height() < 0.01, "{why}: {a:?} covers {b:?}");
            }
        }
    }

    #[test]
    fn every_combination_of_open_panels_is_apart_and_inside_the_window() {
        for mirrored in [false, true] {
            for rail in [false, true] {
                for left in [None, Some(240.0)] {
                    for right in [None, Some(272.0)] {
                        for dock in [false, true] {
                            let input = Input { mirrored, rail, left, right, dock, ..window(1440.0, 900.0) };
                            let l = solve(&input);
                            let why = format!("mirrored {mirrored} rail {rail} left {left:?} right {right:?} dock {dock}");
                            assert_apart(&l, &why);
                            assert!(parts(&l).iter().all(|r| input.area.contains_rect(*r)), "{why}");
                            assert!(l.canvas.width() >= 480.0 && l.canvas.height() > 100.0, "{why}: {:?}", l.canvas);
                            assert!(l.background.contains_rect(l.canvas), "{why}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_mirrored_window_is_the_same_arrangement_seen_in_a_mirror() {
        let a = solve(&window(1440.0, 900.0));
        let b = solve(&Input { mirrored: true, ..window(1440.0, 900.0) });
        let flip = |r: Rect| Rect::from_min_max(pos2(1440.0 - r.max.x, r.min.y), pos2(1440.0 - r.min.x, r.max.y));
        assert_eq!((flip(a.canvas), a.left.map(flip), a.right.map(flip), a.rail.map(flip)), (b.canvas, b.left, b.right, b.rail));
    }

    #[test]
    fn a_narrow_window_gives_the_open_panel_all_but_the_strip() {
        let l = solve(&Input { narrow: true, right: None, ..window(500.0, 800.0) });
        let pane = l.left.expect("the panel");
        assert_eq!(pane.width(), 500.0 - RAIL_WIDTH - WORKSPACE_INSET - MOBILE_STRIP);
        assert!(l.right.is_none());
    }

    #[test]
    fn hiding_the_interface_leaves_only_the_canvas() {
        let input = Input { hidden: true, ..window(1000.0, 700.0) };
        let l = solve(&input);
        assert_eq!((l.canvas, l.rail, l.left, l.right), (input.area, None, None, None));
    }

    #[test]
    fn tiny_windows_never_make_negative_rectangles() {
        for w in [0.0, 30.0, 200.0, 400.0] {
            for h in [40.0, 60.0, 300.0] {
                let l = solve(&Input { dock: true, ..window(w, h) });
                assert!(parts(&l).iter().all(|r| r.width() >= 0.0 && r.height() >= 0.0), "{w}x{h}: {l:?}");
            }
        }
    }
}
