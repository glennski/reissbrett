#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum RightTab {
    Design,
    Prototype,
    Inspect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum LeftTab {
    File,
    Assets,
    /// The plugin panels docked in the sidebar (shown only while one is open).
    Plugins,
    /// The agent's conversation, filling the panel (desktop builds).
    Agent,
    /// The downloaded icon libraries (desktop builds).
    Icons,
    /// The file's Markdown context entries: the list and the editor they share.
    Context,
}

/// The window's title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TitleBar {
    /// The system draws it (and the browser): the tab strip sits below.
    #[default]
    Native,
    /// A frameless window: the tab strip is the title bar, with our own window buttons and edges.
    Custom,
    /// macOS: the system's window buttons inset at the left of the tab strip.
    Inset,
}

/// A file being encoded for auto-save: its snapshot and, once done, its bytes.
pub type AutoSaveEncoding = std::thread::JoinHandle<(reissbrett_engine::cmd::file::FileSnapshot, reissbrett_engine::Result<Vec<u8>>)>;

/// The side panels' widths: the least and most a drag of their edge gives (and what a double-click
/// on the edge puts back, [`PANEL_DEFAULT`] and [`RIGHT_DEFAULT`]), for the 0.23 floating
/// workspace: 240 by default, 200 to 420, and no wider than leaves the canvas [`CANVAS_MIN`].
pub const LEFT_PANEL: std::ops::RangeInclusive<f32> = 200.0..=420.0;

pub const RIGHT_PANEL: std::ops::RangeInclusive<f32> = 200.0..=420.0;

pub const PANEL_DEFAULT: f32 = 240.0;

/// The right panel's default width. Its content is 16 less (its surface stands in 8 on each side),
/// and a narrow panel gives the inspector's field columns less.
pub const RIGHT_DEFAULT: f32 = 240.0;

/// Windows narrower than this (logical points: phones, portrait tablets) show one side panel at a
/// time over the canvas, opened from two buttons, instead of both beside it.
pub const NARROW_WIDTH: f32 = 760.0;

/// What an open side panel leaves of a narrow window: the column of panel buttons.
pub(crate) const MOBILE_STRIP: f32 = 48.0;

/// The side panel a narrow window shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MobilePanel {
    Left,
    Right,
}

/// What the side panels leave the canvas where the window is wide enough; in a smaller one they
/// shrink to their least width first.
pub const CANVAS_MIN: f32 = 480.0;

/// Which side panels are open in a window that has (`room`) or has not the room for both at their
/// least and a canvas of [`CANVAS_MIN`], given the ones open and the one `folded` away before.
/// Without room the inspector folds, unless it is the one just asked for again: then the other
/// does. With room again the folded one comes back. Returns (open, folded).
pub fn fold_panels(room: bool, (mut left, mut right): (bool, bool), mut folded: Option<MobilePanel>) -> ((bool, bool), Option<MobilePanel>) {
    // Opened again by hand: that is the one wanted now.
    let wanted = folded.filter(|side| match side {
        MobilePanel::Left => left,
        MobilePanel::Right => right,
    });
    if wanted.is_some() {
        folded = None;
    }
    if !room && left && right {
        let away = if wanted == Some(MobilePanel::Right) { MobilePanel::Left } else { MobilePanel::Right };
        match away {
            MobilePanel::Left => left = false,
            MobilePanel::Right => right = false,
        }
        folded = Some(away);
    } else if room && let Some(side) = folded.take() {
        match side {
            MobilePanel::Left => left = true,
            MobilePanel::Right => right = true,
        }
    }
    ((left, right), folded)
}

/// The widths the side panels are drawn at in `avail` points (the window less the icon rail), from
/// the widths asked for (none while a panel is closed, which takes no room): each within its
/// limits, and narrower in a small window so the canvas keeps [`CANVAS_MIN`] (the right panel
/// gives way last).
pub fn fit_panels(avail: f32, left: Option<f32>, right: Option<f32>) -> (f32, f32) {
    let fit = |w: f32, range: &std::ops::RangeInclusive<f32>, room: f32| {
        let w = if w.is_finite() {
            w
        } else if range.end() == RIGHT_PANEL.end() {
            RIGHT_DEFAULT
        } else {
            PANEL_DEFAULT
        };
        w.clamp(*range.start(), room.clamp(*range.start(), *range.end()))
    };
    let left_min = left.map_or(0.0, |_| *LEFT_PANEL.start());
    let right = right.map_or(0.0, |r| fit(r, &RIGHT_PANEL, avail - left_min - CANVAS_MIN));
    (left.map_or(0.0, |l| fit(l, &LEFT_PANEL, avail - right - CANVAS_MIN)), right)
}
