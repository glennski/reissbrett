//! The top bar's global actions, right of the tabs (RSB-52): the inspector's toggle, zoom,
//! preview, export, share, presence, notifications and theme. They stay there whether or not the
//! inspector shows. What does not fit moves into "More"; Share, presence and the bell never do.

use egui::{Align2, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::right::{menu_check, menu_item, menu_popup};
use crate::theme::{Tokens, regular, semibold};

/// Height of an action, and the width of a round one.
const ACTION: f32 = 32.0;
const GAP: f32 = 8.0;
/// Between the last action and the window's edge (or its window buttons).
pub(crate) const MARGIN: f32 = 12.0;
const ICON: f32 = 20.0;
const ZOOM_W: f32 = 64.0;
const PLAY_W: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Inspector,
    Zoom,
    Preview,
    Export,
    Share,
    Presence,
    Bell,
    Theme,
    More,
}

/// The actions that move into More while the bar is short of room, the first to go first.
const DROPS: [Action; 5] = [Action::Theme, Action::Export, Action::Preview, Action::Zoom, Action::Inspector];

/// What the bar shows: the actions left to right with their widths, and those in More.
pub(crate) struct Plan {
    shown: Vec<(Action, f32)>,
    more: Vec<Action>,
}

impl Plan {
    /// The room the shown actions take, gaps between them included.
    pub fn width(&self) -> f32 {
        width_of(&self.shown)
    }
}

fn width_of(actions: &[(Action, f32)]) -> f32 {
    actions.iter().map(|(_, w)| w).sum::<f32>() + GAP * actions.len().saturating_sub(1) as f32
}

/// Fit `all` into `room`: actions leave for More in the order of [`DROPS`] until the rest fits.
fn fit(mut shown: Vec<(Action, f32)>, room: f32) -> Plan {
    let mut more = Vec::new();
    for drop in DROPS {
        if width_of(&shown) <= room {
            break;
        }
        let Some(at) = shown.iter().position(|(a, _)| *a == drop) else { continue };
        shown.remove(at);
        if more.is_empty() {
            shown.push((Action::More, ACTION));
        }
        more.push(drop);
    }
    Plan { shown, more }
}

fn text_width(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), semibold(11.5), egui::Color32::WHITE).size().x
}

/// The actions for `room`. `editor`: a file's canvas is in front; elsewhere only the bell and the
/// theme apply.
pub(crate) fn plan(app: &FigApp, ui: &Ui, editor: bool, room: f32) -> Plan {
    let mut all = Vec::new();
    if editor {
        all.push((Action::Inspector, text_width(ui, tr("Inspector")) + 46.0));
        all.push((Action::Zoom, ZOOM_W));
        all.push((Action::Preview, PLAY_W));
        all.push((Action::Export, text_width(ui, tr("Export")) + 28.0));
        all.push((Action::Share, (text_width(ui, tr("Share")) + 28.0).max(56.0)));
        if let Some(w) = crate::live::people_width(app, ui.ctx()) {
            all.push((Action::Presence, w));
        }
    }
    all.push((Action::Bell, ACTION));
    all.push((Action::Theme, ACTION));
    fit(all, room)
}

/// An action's round plate: outlined, filled while `selected`, washed under the pointer.
fn plate(ui: &Ui, t: &Tokens, r: Rect, resp: &Response, selected: bool) {
    let round = CornerRadius::same((ACTION / 2.0) as u8);
    if selected {
        ui.painter().rect_filled(r, round, t.tab_active);
    }
    crate::anim::wash(ui, resp, r, round, t.hover);
    ui.painter().rect_stroke(r, round, Stroke::new(1.0, t.edge), StrokeKind::Inside);
}

fn click(ui: &mut Ui, id: &str, r: Rect) -> Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
}

fn label(ui: &Ui, t: &Tokens, center: egui::Pos2, text: &str) {
    ui.painter().text(center, Align2::CENTER_CENTER, text, semibold(11.5), t.text);
}

/// Draw `plan` with its left end at `x`, centred in the bar `rect`.
pub(crate) fn show(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect, mut x: f32, plan: &Plan) {
    for &(action, w) in &plan.shown {
        let r = Rect::from_min_size(pos2(x, rect.center().y - ACTION / 2.0), vec2(w, ACTION));
        x = r.max.x + GAP;
        match action {
            Action::Inspector => inspector(app, ui, t, r),
            Action::Zoom => zoom(app, ui, t, r),
            Action::Preview => preview(app, ui, t, r),
            Action::Export => {
                let resp = click(ui, "export", r).tip(crate::shortcuts::tip(tr("Export"), "file.export"));
                a11y::button(&resp, tr("Export"));
                plate(ui, t, r, &resp, false);
                label(ui, t, r.center(), tr("Export"));
                if resp.clicked() {
                    crate::menus::invoke(app, "file.export");
                }
            }
            Action::Share => {
                let resp = click(ui, "share", r).tip(tr("Share: live session, export"));
                a11y::button(&resp, tr("Share"));
                plate(ui, t, r, &resp, false);
                label(ui, t, r.center(), tr("Share"));
                crate::live::share_popover(app, &resp);
            }
            Action::Presence => crate::live::people_bar(app, ui, r),
            Action::Bell => {
                crate::notices::bell(app, ui, t, r.center(), ACTION, ICON);
            }
            Action::Theme => {
                let resp = click(ui, "theme", r).tip(tr("Toggle light/dark theme"));
                a11y::button(&resp, tr("Toggle light/dark theme"));
                crate::anim::wash(ui, &resp, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
                let icon = if app.ui.dark { Icon::Sun } else { Icon::Moon };
                icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(ICON)), icon, t.icon);
                if resp.clicked() {
                    toggle_theme(app);
                }
            }
            Action::More => more(app, ui, t, r, &plan.more),
        }
    }
}

fn toggle_theme(app: &mut FigApp) {
    let cmd = if app.ui.dark { "view.themeLight" } else { "view.themeDark" };
    app.run(cmd, json!({}));
}

fn inspector(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let on = app.inspector_shown();
    let resp = click(ui, "inspector_toggle", r).tip(tr("Show/Hide right sidebar"));
    a11y::toggle(&resp, tr("Inspector"), on);
    plate(ui, t, r, &resp, on);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), Vec2::splat(16.0)), Icon::Adjust, t.icon);
    ui.painter().text(pos2(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, tr("Inspector"), semibold(11.5), t.text);
    if resp.clicked() {
        app.run("view.rightSidebar", json!({}));
    }
}

fn zoom(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let zoom = app.session.ds().map(|d| d.view.zoom).unwrap_or(1.0);
    let shown = format!("{}%", (zoom * 100.0).round());
    let resp = click(ui, "zoommenu", r);
    // The value is only spelled out while a screen reader reads the tree.
    let value = if a11y::active(&resp.ctx) { shown.clone() } else { String::new() };
    a11y::combo(&resp, tr("Zoom"), &value, a11y::menu_open(&resp));
    plate(ui, t, r, &resp, false);
    ui.painter().text(pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, shown, regular(11.5), t.text);
    let chevron = Rect::from_center_size(pos2(r.max.x - 13.0, r.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), chevron, Icon::Chevron, t.icon_secondary);
    menu_popup(&resp).width(200.0).show(|ui| zoom_menu(app, ui));
}

fn zoom_menu(app: &mut FigApp, ui: &mut Ui) {
    for (label, cmd) in [
        (tr("Zoom in"), "view.zoomIn"),
        (tr("Zoom out"), "view.zoomOut"),
        (tr("Zoom to fit"), "view.zoomFit"),
        (tr("Zoom to 50%"), "view.zoom50"),
        (tr("Zoom to 100%"), "view.zoom100"),
        (tr("Zoom to 200%"), "view.zoom200"),
        (tr("Zoom to selection"), "view.zoomSelection"),
        (tr("Zoom to previous frame"), "view.prevFrame"),
        (tr("Zoom to next frame"), "view.nextFrame"),
    ] {
        if menu_item(ui, label, crate::shortcuts::shortcut(cmd).unwrap_or("")) {
            app.run(cmd, json!({}));
            ui.close();
        }
    }
    ui.separator();
    let Ok(v) = app.session.ds().map(|d| d.view.clone()) else { return };
    for (label, scale) in [(tr("Pixel preview 1x"), 1u8), (tr("Pixel preview 2x"), 2)] {
        let on = v.pixel_preview && v.pixel_scale == scale;
        if menu_check(ui, on, label, "") {
            app.run("view.pixelPreview", json!({"on": !on, "scale": scale}));
            ui.close();
        }
    }
    let toggles: [(&str, &str, bool); 5] = [
        (tr("Pixel grid"), "view.pixelGrid", v.pixel_grid),
        (tr("Snap to pixel grid"), "view.snapPixel", v.snap_pixel),
        (tr("Layout grids"), "view.layoutGrids", v.layout_grids),
        (tr("Rulers"), "view.rulers", v.rulers),
        (tr("Outlines"), "view.outlines", v.outlines),
    ];
    for (label, cmd, on) in toggles {
        if menu_check(ui, on, label, crate::shortcuts::shortcut(cmd).unwrap_or("")) {
            app.run(cmd, json!({}));
            ui.close();
        }
    }
}

fn present_keys() -> String {
    crate::toolbar::pretty_shortcut(crate::shortcuts::shortcut("proto.present").unwrap_or(""))
}

/// Play presents; its chevron opens the play menu (present, or preview in a pane).
fn preview(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let split = r.max.x - 18.0;
    let play = Rect::from_min_max(r.min, pos2(split, r.max.y));
    let keys = present_keys();
    let presp = click(ui, "play", play).tip(format!("{}  {keys}", tr("Present")));
    a11y::button(&presp, tr("Present"));
    let mresp = click(ui, "play_menu", Rect::from_min_max(pos2(split, r.min.y), r.max)).tip(tr("Present or preview"));
    a11y::menu_button(&mresp, tr("Present or preview"), a11y::menu_open(&mresp));
    let round = CornerRadius::same((ACTION / 2.0) as u8);
    crate::anim::wash_on(ui, &mresp, presp.hovered(), r, round, t.hover);
    ui.painter().rect_stroke(r, round, Stroke::new(1.0, t.edge), StrokeKind::Inside);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(play.center().x + 2.0, play.center().y), Vec2::splat(18.0)), Icon::Play, t.icon);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(split + 6.0, r.center().y), Vec2::splat(12.0)), Icon::Chevron, t.icon_secondary);
    if presp.clicked() {
        app.run("proto.present", json!({}));
    }
    menu_popup(&mresp).width(200.0).show(|ui| {
        if menu_item(ui, tr("Present"), &keys) {
            app.run("proto.present", json!({}));
            ui.close();
        }
        preview_item(app, ui);
    });
}

fn preview_item(app: &mut FigApp, ui: &mut Ui) {
    let (label, cmd) = if app.ui.preview.is_some() { (tr("Close preview"), "proto.closePreview") } else { (tr("Preview"), "proto.preview") };
    if menu_item(ui, label, "") {
        app.run(cmd, json!({}));
        ui.close();
    }
}

/// What did not fit, as a menu.
fn more(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect, dropped: &[Action]) {
    let resp = click(ui, "topbar_more", r).tip(tr("More"));
    a11y::menu_button(&resp, tr("More"), a11y::menu_open(&resp));
    crate::anim::wash(ui, &resp, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(ICON)), Icon::Dots, t.icon);
    menu_popup(&resp).width(220.0).show(|ui| {
        let has = |a: Action| dropped.contains(&a);
        if has(Action::Inspector) && menu_check(ui, app.inspector_shown(), tr("Inspector"), "") {
            app.run("view.rightSidebar", json!({}));
            ui.close();
        }
        if has(Action::Preview) {
            if menu_item(ui, tr("Present"), &present_keys()) {
                app.run("proto.present", json!({}));
                ui.close();
            }
            preview_item(app, ui);
        }
        if has(Action::Export) && menu_item(ui, tr("Export"), crate::shortcuts::shortcut("file.export").unwrap_or("")) {
            crate::menus::invoke(app, "file.export");
            ui.close();
        }
        if has(Action::Theme) && menu_item(ui, tr("Toggle light/dark theme"), "") {
            toggle_theme(app);
            ui.close();
        }
        if has(Action::Zoom) {
            ui.separator();
            zoom_menu(app, ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(Action, f32)> {
        use Action::*;
        vec![(Inspector, 100.0), (Zoom, 64.0), (Preview, 48.0), (Export, 70.0), (Share, 60.0), (Bell, 32.0), (Theme, 32.0)]
    }

    #[test]
    fn actions_leave_for_more_by_priority_and_share_and_the_bell_stay() {
        let wide = fit(all(), 1000.0);
        assert_eq!((wide.shown.len(), wide.more.len()), (7, 0));
        let narrow = fit(all(), 0.0);
        assert_eq!(narrow.more, DROPS);
        let shown: Vec<Action> = narrow.shown.iter().map(|(a, _)| *a).collect();
        assert_eq!(shown, [Action::Share, Action::Bell, Action::More]);
        // Every width shows each action once, on the bar or in More, and keeps to its room where
        // it can.
        for room in (150..600).step_by(10) {
            let p = fit(all(), room as f32);
            let on_bar = p.shown.iter().filter(|(a, _)| *a != Action::More).count();
            assert_eq!(on_bar + p.more.len(), 7, "{room}");
            assert!(p.width() <= room as f32 || p.more == DROPS, "{room}: {}", p.width());
        }
    }
}
