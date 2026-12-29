//! The editor's window below the top bar. [`layout`] says where everything goes, [`panel`] hosts
//! what goes there, `surface` paints the glass, and the canvas takes what is left. See
//! `docs/ui-architecture.md`.

pub(crate) mod layout;
pub(crate) mod panel;

use egui::{Id, Rect, Ui, Vec2, accesskit::Role, pos2};

use crate::motion::{self, Timing};
use crate::state::{MOBILE_STRIP, MobilePanel};
use crate::theme::{self, Tokens};
use crate::{FigApp, RightTab, a11y, canvas, i18n, layers, motion_panel, toolbar, topbar};

/// What of the interface shows this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Visible {
    /// Hide UI: the canvas takes the whole window.
    pub hidden: bool,
    pub narrow: bool,
    /// Minimized: no rail, no start-side panel.
    pub minimized: bool,
    pub right_open: bool,
    /// The one panel a narrow window shows.
    pub mobile: Option<MobilePanel>,
}

impl FigApp {
    /// The widths asked for the open side panels; the layout fits them to the window.
    fn panel_widths_asked(&self, left_open: bool, right_open: bool) -> (Option<f32>, Option<f32>) {
        // The Agent's chat is 360 pt wide where the other panels are 240 (RSB-150).
        // There is no chat in the browser build.
        #[cfg(not(target_arch = "wasm32"))]
        let left = if self.ui.left_tab == crate::LeftTab::Agent && !self.ui.versions.open {
            crate::chat::pane_width(self.ui.left_width)
        } else {
            self.ui.left_width
        };
        #[cfg(target_arch = "wasm32")]
        let left = self.ui.left_width;
        // Developer Mode's inspector is at least its own width: it holds code and specs.
        let right =
            if self.ui.right_tab == RightTab::Inspect { self.ui.right_width.max(crate::dev_mode::INSPECTOR_WIDTH) } else { self.ui.right_width };
        (left_open.then_some(left), right_open.then_some(right))
    }
}

/// Draw the rail, the panels, the dock and the canvas with its toolbar. Returns whether the
/// start-side panel is open.
pub(crate) fn show(app: &mut FigApp, ui: &mut Ui, v: Visible) -> bool {
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let Visible { hidden, narrow, minimized, right_open, mobile } = v;
    // A right-to-left UI language mirrors the window: the "left" rail and panel go on the
    // right, the "right" (Design) panel on the left. Their ids and widths stay as they are.
    let mirrored = app.ui.mirrored;
    let area = ui.available_rect_before_wrap();
    let rail_shown = !hidden && !minimized && (!narrow || mobile == Some(MobilePanel::Left));
    let auto_hide = app.session.prefs.nav_bar_auto_hide;
    if rail_shown && auto_hide {
        app.nav_bar_peek(&ctx, area, mirrored);
    } else {
        app.ui.nav_bar_out = false;
    }
    let left_open = !hidden && !minimized && if narrow { mobile == Some(MobilePanel::Left) } else { !app.ui.left_collapsed };
    let (left, right) = app.panel_widths_asked(left_open, right_open);
    let at = layout::solve(&layout::Input {
        area,
        mirrored,
        hidden,
        narrow,
        rail: (rail_shown && !auto_hide).then(|| layers::rail_width(app, &ctx)),
        left,
        right,
        dock: motion_panel::wanted(app, !hidden && !minimized && mobile.is_none()),
    });

    // The page's own background under the whole window below the top bar: the floating rail and
    // panes hover over one canvas. The gaps between them hold no copy of what it shows, which is
    // blurred only inside their glass (RSB-82).
    let page = canvas::page_background(app, &ctx, &t);
    if !hidden {
        ui.painter().rect_filled(area, 0.0, page);
    }
    // For the surfaces drawn before the canvas: what it showed last.
    canvas::publish_frost(app, &ctx);
    let under = panel::Under { page };
    if let Some(rect) = at.rail {
        let mut col = panel::column(ui, "left_rail", rect);
        a11y::region(&mut app.ui.nav, &col, a11y::Region::Layers, Role::Navigation, i18n::tr("Sidebar"));
        layers::rail(app, &mut col);
    }
    // How far each pane is in coming, asked every frame so that opening one moves it.
    let moves = motion::spatial(&ctx);
    let presence = |id: &'static str, open: bool| {
        let shown = motion::presence(&ctx, Id::unique(("pane-presence", id)), open, Timing::PANEL);
        if moves { shown } else { f32::from(u8::from(open)) }
    };
    let (left_there, right_there, dock_there) =
        (presence("left", at.left.is_some()), presence("right", at.right.is_some()), presence("dock", at.dock.is_some()));

    let mut panes: Vec<panel::Floating> = Vec::new();
    if let Some(rect) = at.left {
        let content = panel::Panel::left(app);
        panes.push(panel::side(app, ui, "left_panel", rect, !mirrored, content, under, left_there));
    }
    app.ui.right_panel_rect = None;
    // Set again only by a Design panel that draws the button, so another tab or mode dismisses.
    app.ui.layout_settings_button = None;
    if let Some(rect) = at.right {
        let content = panel::Panel::right(app);
        panes.push(panel::side(app, ui, "right_panel", rect, mirrored, content, under, right_there));
    }
    // The motion timeline at the bottom, under the canvas; ends playback and the preview when it
    // can't show. Before the canvas draws, so the canvas gets this frame's playhead.
    motion_panel::show(app, ui, at.dock, under, dock_there);
    canvas_area(app, ui, at.canvas, !hidden && mobile.is_none());

    // The floating panes' outlines over the canvas (the design's `UI/edge`).
    if !hidden {
        panel::lift(ui, &panes, &t);
    }
    // With the inspector closed its toggle stays where it was in the header, on a surface of its
    // own at the canvas's edge (a narrow window has it in its strip).
    if !hidden && !narrow && !right_open {
        // It stays clear of the rulers: the top one, and in a mirrored window the left one too.
        let ruler = if app.session.ds().is_ok_and(|d| d.view.rulers) { canvas::RULER } else { 0.0 };
        let x = if mirrored { at.canvas.min.x + ruler + TOGGLE_INSET } else { at.canvas.max.x - TOGGLE_INSET - topbar::ACTION };
        // The header's row is 40 pt high at the top of the inset surface.
        let y = at.canvas.min.y + ruler + theme::WORKSPACE_INSET + 20.0 - topbar::ACTION / 2.0;
        topbar::inspector_toggle(app, ui, Rect::from_min_size(pos2(x, y), Vec2::splat(topbar::ACTION)), true);
    }
    // The window is used up, as far as egui's own pointer bookkeeping goes.
    ui.advance_cursor_after_rect(area);

    let rows = area.y_range();
    if narrow {
        // In the strip beside the open panel; with none open, on the Design panel's side.
        let at_right = (mobile == Some(MobilePanel::Left)) != mirrored;
        let x = if at_right { ctx.content_rect().max.x - MOBILE_STRIP + 2.0 } else { ctx.content_rect().min.x + 2.0 };
        app.mobile_buttons(&ctx, pos2(x, rows.min + 8.0));
    } else {
        if minimized {
            // Where the navigation bar was: on the right in a mirrored window.
            let x = if mirrored { ctx.content_rect().max.x - 40.0 } else { ctx.content_rect().min.x + 8.0 };
            app.expand_button(&ctx, pos2(x, rows.min + 8.0));
        }
        // The panels' edges, over the canvas and the panels (drawn after them: they take the press).
        for (name, column, start) in [("left", at.left, true), ("right", at.right, false)] {
            let Some(column) = column else { continue };
            // A drag to the right widens a panel on the window's left side, narrows one on its right.
            let (x, grows) = if start != mirrored { (column.max.x, 1.0) } else { (column.min.x, -1.0) };
            if let Some(w) = panel::resize_edge(ui, name, x, rows, column.width(), grows) {
                let (l, r) = if start { (w, app.ui.right_width) } else { (app.ui.left_width, w) };
                app.set_panel_widths(l, r);
                app.panels_unsaved = true;
            }
        }
    }
    left_open
}

/// The closed inspector's toggle is this far from the window's edge.
const TOGGLE_INSET: f32 = 14.0;

/// The canvas in what the layout left free, with the floating toolbar over it.
fn canvas_area(app: &mut FigApp, ui: &mut Ui, rect: Rect, with_toolbar: bool) {
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let mut area = panel::column(ui, "canvas_area", rect);
    area.painter().rect_filled(rect, 0.0, t.canvas);
    let worker = app.worker.take();
    let mut worker = worker.unwrap_or_else(|| crate::render_worker::Worker::new(ctx.clone()));
    canvas::show(app, &mut area, &mut worker);
    // The strip the floating bottom toolbar covers, for Zoom to selection (0 when it's hidden).
    let inset = if with_toolbar { f64::from(app.canvas.rect.max.y - toolbar::pill_rect(app.canvas.rect, 0.0).min.y) } else { 0.0 };
    if let Ok(ds) = app.session.ds_mut() {
        ds.view.bottom_inset = inset;
    }
    app.worker = Some(worker);
    if with_toolbar {
        area.scope_builder(egui::UiBuilder::new().id_salt("toolbar"), |ui| {
            a11y::container(ui, Role::Toolbar, i18n::tr("Tools"));
            toolbar::show(app, ui);
        });
    }
}
