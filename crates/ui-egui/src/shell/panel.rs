//! The panel system. A [`Panel`] is what is shown (its accessibility region, name and contents)
//! and knows nothing of where: the host puts it in a column the layout solved ([`column`]), on the
//! floating surface, and sizes it at its edge ([`resize_edge`]).

use egui::{Align, Layout, Margin, Rect, Ui, UiBuilder, accesskit::Role};

use crate::a11y::{self, Region};
use crate::motion::{self, Kind, Pivot};
use crate::state::{PANEL_DEFAULT, RIGHT_DEFAULT};
use crate::surface::{self, Material};
use crate::theme::{self, Tokens};
use crate::{FigApp, LeftTab, i18n, layers, right, widgets};

/// What a side panel shows.
#[derive(Clone, Copy)]
pub(crate) struct Panel {
    pub region: Region,
    pub label: &'static str,
    pub body: fn(&mut FigApp, &mut Ui),
}

impl Panel {
    /// The start-side panel: the rail's tab (or the version history over it).
    pub fn left(app: &FigApp) -> Panel {
        let label = match app.ui.left_tab {
            _ if app.ui.versions.open => i18n::tr("Version history"),
            LeftTab::File => i18n::tr("Layers"),
            LeftTab::Assets => i18n::tr("Assets"),
            LeftTab::Plugins => i18n::tr("Plugins"),
            LeftTab::Agent => i18n::tr("Agent"),
            LeftTab::Icons => i18n::tr("Icons"),
            LeftTab::Context => i18n::tr("Context"),
        };
        Panel { region: Region::Layers, label, body: layers::left_panel }
    }

    /// The end-side panel: the inspector's current mode.
    pub fn right(app: &FigApp) -> Panel {
        Panel { region: Region::Properties, label: crate::app::right_tab_label(app.ui.right_tab), body: inspector }
    }
}

fn inspector(app: &mut FigApp, ui: &mut Ui) {
    let doc_uid = app.session.ds().ok().map(|d| d.uid);
    let selection = app.session.selection().to_vec();
    widgets::update_selection_snapshot(ui.ctx(), doc_uid, selection);
    right::right_panel(app, ui);
}

/// A child `Ui` filling `rect`, clipped to it: the container of anything the layout places.
pub(crate) fn column(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect);
    child.expand_to_include_rect(rect);
    child
}

/// What lies around a surface: the colour and the image its rounded corners show.
#[derive(Clone, Copy)]
pub(crate) struct Under {
    pub page: egui::Color32,
    pub image: Option<(egui::TextureId, Rect)>,
}

/// Where a pane is in coming or going: `presence` 0 to 1 (see [`motion::presence`]), from and
/// to the side of the window `edge` names.
#[derive(Clone, Copy)]
pub(crate) struct Coming {
    pub presence: f32,
    pub edge: Pivot,
}

/// A pane: `add` on the panel surface that `margin` leaves of `rect`. The surface's shadow is
/// painted first and its corners are cut after the contents, which egui can only clip square. It
/// slides and fades in as `coming` says, and is shown leaving once it isn't drawn. Returns the
/// surface.
#[expect(clippy::too_many_arguments, reason = "a pane is its place, its surroundings and its contents")]
pub(crate) fn pane(
    app: &mut FigApp,
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    margin: Margin,
    under: Under,
    coming: Coming,
    add: impl FnOnce(&mut FigApp, &mut Ui),
) -> Rect {
    let t = Tokens::get(ui.ctx());
    let (opacity, travel) = Kind::Panel.tracks().sample(coming.presence, rect, coming.edge);
    let rect = travel.mul_rect(rect);
    let layer = ui.layer_id();
    let first = motion::mark(ui.ctx(), layer);
    let mut col = column(ui, id, rect);
    col.multiply_opacity(opacity);
    let surface = egui::Frame::NONE
        .inner_margin(margin)
        .show(&mut col, |ui| {
            let surface = ui.max_rect();
            ui.expand_to_include_rect(surface);
            theme::float_shadow(ui.painter(), surface, theme::RADIUS_PANEL, &t);
            ui.painter().add(surface::fill(ui.ctx(), surface, theme::RADIUS_PANEL, Material::Panel));
            add(app, ui);
            theme::round_corners_over(ui.painter(), surface, f32::from(theme::RADIUS_PANEL), under.page, under.image, Some(&t));
            surface
        })
        .inner;
    motion::keep(ui.ctx(), egui::Id::unique(("pane", id)), layer, first, rect, Kind::Panel, coming.edge);
    surface
}

/// A side panel in its column: inset from the window's edges and the top, not on the side facing
/// the canvas, which starts at the surface's edge. `presence`: how far it is in coming.
#[expect(clippy::too_many_arguments, reason = "a panel is its place, its surroundings and its contents")]
pub(crate) fn side(
    app: &mut FigApp,
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    canvas_on_right: bool,
    panel: Panel,
    under: Under,
    presence: f32,
) -> Floating {
    let inset = theme::WORKSPACE_INSET as i8;
    let (left, right) = if canvas_on_right { (inset, 0) } else { (0, inset) };
    let margin = Margin { left, right, top: inset, bottom: inset };
    // It comes from, and leaves to, the window's edge: the side away from the canvas.
    let coming = Coming { presence, edge: Pivot::Norm(if canvas_on_right { 0.0 } else { 1.0 }, 0.5) };
    let surface = pane(app, ui, id, rect, margin, under, coming, |app, ui| {
        a11y::region(&mut app.ui.nav, ui, panel.region, Role::Pane, panel.label);
        (panel.body)(app, ui);
    });
    Floating { surface, canvas_on_right, presence }
}

/// A side panel drawn this frame, to be lifted over the canvas.
#[derive(Clone, Copy)]
pub(crate) struct Floating {
    surface: Rect,
    canvas_on_right: bool,
    presence: f32,
}

/// The floating panes' shadow over the canvas, and their outline, once the canvas has drawn. The
/// canvas starts at a surface's edge, so the shadow [`pane`] painted before it is covered on that
/// side: it is painted again, over the canvas, in the strip it spreads into.
pub(crate) fn lift(ui: &Ui, panes: &[Floating], workspace: Rect, t: &Tokens) {
    const REACH: f32 = 40.0;
    for &Floating { surface, canvas_on_right, presence } in panes {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(presence);
        let (x0, x1) = if canvas_on_right { (surface.max.x, surface.max.x + REACH) } else { (surface.min.x - REACH, surface.min.x) };
        // Down past the surface too, so the shadow follows the rounded corner instead of being cut
        // off flat at the surface's bottom edge.
        let strip = Rect::from_min_max(egui::pos2(x0, surface.min.y), egui::pos2(x1, surface.max.y + REACH)).intersect(workspace);
        theme::float_shadow(&painter.with_clip_rect(strip), surface, theme::RADIUS_PANEL, t);
        theme::float_outline(&painter, surface, theme::RADIUS_PANEL, t);
    }
}

/// A side panel's edge at `x`, facing the canvas: a drag sizes the panel (`grows` is which way a
/// drag to the right changes the width), a double click resets it. Returns the width asked for.
pub(crate) fn resize_edge(ui: &mut Ui, name: &str, x: f32, rows: egui::Rangef, width: f32, grows: f32) -> Option<f32> {
    let grab = ui.style().interaction.resize_grab_radius_side;
    let rect = Rect::from_x_y_ranges(x - grab..=x + grab, rows);
    let id = egui::Id::unique(("panel_edge", name));
    // Not focusable: an edge is a pointer target, so it must not take Tab/F6 focus from the
    // panels' controls (see `a11y::focusables`).
    let resp = ui.interact(rect, id, egui::Sense::CLICK | egui::Sense::DRAG);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        ui.painter().vline(x, rows, egui::Stroke::new(2.0, theme::MARK));
    }
    if resp.double_clicked() {
        return Some(if grows > 0.0 { PANEL_DEFAULT } else { RIGHT_DEFAULT });
    }
    // The edge stays under the pointer where it was grabbed (also back from past a limit).
    let at = resp.interact_pointer_pos().filter(|_| resp.dragged())?;
    if resp.drag_started() {
        let pressed = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        ui.data_mut(|d| d.insert_temp(id, pressed.x - x));
    }
    let grabbed: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let w = width + (at.x - grabbed - x) * grows;
    (w != width).then_some(w)
}
