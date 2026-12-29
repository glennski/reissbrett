//! The top bar's global actions, right of the tabs (RSB-52, RSB-74): zoom and preview, export and
//! share, then presence, notifications and appearance. In an editor the bar is a docked panel
//! above the canvas. What does not fit moves into "More actions"; Share never does. The
//! inspector's toggle ([`inspector_toggle`]) sits with the inspector, not here.

use egui::{Align2, CornerRadius, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::right::{menu_check, menu_item, menu_popup};
use crate::theme::{Tokens, regular};

/// An action's hit target (the design's 44 pt), and the width of an icon-only one.
pub(crate) const ACTION: f32 = 44.0;
/// Between actions of one group, and around the line between two groups.
const GAP: f32 = 4.0;
const GROUP_GAP: f32 = 8.0;
/// Between the docked panel and the window's edge, and the room above and below it.
pub(crate) const MARGIN: f32 = 12.0;
pub(crate) const PANEL_GAP: f32 = 8.0;
pub(crate) const PANEL_H: f32 = 56.0;
/// The panel's content starts and ends this far inside it.
pub(crate) const PANEL_PAD: f32 = 9.0;
const ICON: f32 = 16.0;
/// The round plate under an icon-only action, and the height of Export's and Share's buttons.
const PLATE: f32 = 32.0;
const BUTTON_H: f32 = 28.0;
const ZOOM_W: f32 = 76.0;
const PLAY_W: f32 = 56.0;
const LABEL_PAD: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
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
const DROPS: [Action; 6] = [Action::Theme, Action::Bell, Action::Presence, Action::Export, Action::Preview, Action::Zoom];

/// Which of the bar's groups an action is in: a line divides two of them. "More" stands with what
/// comes before it.
fn group(a: Action) -> Option<u8> {
    match a {
        Action::Zoom | Action::Preview => Some(0),
        Action::Export | Action::Share => Some(1),
        Action::Presence | Action::Bell | Action::Theme => Some(2),
        Action::More => None,
    }
}

/// The room between `a` and the action `b` right of it.
fn gap(a: Action, b: Action) -> f32 {
    match (group(a), group(b)) {
        (Some(x), Some(y)) if x != y => 2.0 * GROUP_GAP + 1.0,
        _ => GAP,
    }
}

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
    actions.iter().map(|(_, w)| w).sum::<f32>() + actions.windows(2).map(|p| gap(p[0].0, p[1].0)).sum::<f32>()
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
    ui.painter().layout_no_wrap(label.to_owned(), regular(12.0), egui::Color32::WHITE).size().x
}

/// The actions for `room`. `editor`: a file's canvas is in front; elsewhere only the bell and the
/// theme apply.
pub(crate) fn plan(app: &FigApp, ui: &Ui, editor: bool, room: f32) -> Plan {
    let mut all = Vec::new();
    if editor {
        all.push((Action::Zoom, ZOOM_W));
        all.push((Action::Preview, PLAY_W));
        all.push((Action::Export, text_width(ui, tr("Export")) + 2.0 * LABEL_PAD));
        all.push((Action::Share, (text_width(ui, tr("Share")) + 2.0 * LABEL_PAD).max(64.0)));
        if let Some(w) = crate::live::people_width(app, ui.ctx()) {
            all.push((Action::Presence, w));
        }
    }
    all.push((Action::Bell, ACTION));
    all.push((Action::Theme, ACTION));
    fit(all, room)
}

fn click(ui: &mut Ui, id: &str, r: Rect) -> Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
}

/// The wash under a round icon-only action.
fn round_wash(ui: &Ui, t: &Tokens, r: Rect, resp: &Response) {
    crate::anim::wash(ui, resp, Rect::from_center_size(r.center(), Vec2::splat(PLATE)), CornerRadius::same((PLATE / 2.0) as u8), t.hover);
}

fn icon_at(ui: &Ui, center: egui::Pos2, icon: Icon, color: egui::Color32) {
    icons::paint(ui.painter(), Rect::from_center_size(center, Vec2::splat(ICON)), icon, color);
}

/// Draw `plan` with its left end at `x`, centred on the bar's `row`.
pub(crate) fn show(app: &mut FigApp, ui: &mut Ui, t: &Tokens, row: Rect, mut x: f32, plan: &Plan) {
    let mut before = None;
    for &(action, w) in &plan.shown {
        if let Some(a) = before {
            let g = gap(a, action);
            if g > GAP {
                let at = x + GROUP_GAP + 0.5;
                ui.painter().line_segment([pos2(at, row.center().y - 10.0), pos2(at, row.center().y + 10.0)], Stroke::new(1.0, t.separator));
            }
            x += g;
        }
        before = Some(action);
        let r = Rect::from_min_size(pos2(x, row.center().y - ACTION / 2.0), vec2(w, ACTION));
        x = r.max.x;
        match action {
            Action::Zoom => zoom(app, ui, t, r),
            Action::Preview => preview(app, ui, t, r),
            Action::Export => {
                let resp = click(ui, "export", r).tip(crate::shortcuts::tip(tr("Export"), "file.export"));
                a11y::button(&resp, tr("Export"));
                let plate = Rect::from_center_size(r.center(), vec2(w, BUTTON_H));
                crate::anim::wash(ui, &resp, plate, CornerRadius::same(8), t.hover);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Export"), regular(12.0), t.text);
                if resp.clicked() {
                    crate::menus::invoke(app, "file.export");
                }
            }
            Action::Share => {
                let resp = click(ui, "share", r).tip(tr("Share: live session, export"));
                a11y::button(&resp, tr("Share"));
                let plate = Rect::from_center_size(r.center(), vec2(w, BUTTON_H));
                ui.painter().rect_filled(plate, CornerRadius::same(8), t.accent);
                crate::anim::wash(ui, &resp, plate, CornerRadius::same(8), t.accent_hover);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Share"), regular(12.0), t.accent_on);
                crate::live::share_popover(app, &resp);
            }
            Action::Presence => crate::live::people_bar(app, ui, r),
            Action::Bell => {
                crate::notices::bell(app, ui, t, r.center(), ACTION, ICON);
            }
            Action::Theme => {
                let resp = click(ui, "theme", r).tip(tr("Toggle light/dark theme"));
                a11y::button(&resp, tr("Toggle light/dark theme"));
                round_wash(ui, t, r, &resp);
                icon_at(ui, r.center(), if app.ui.dark { Icon::Sun } else { Icon::Moon }, t.icon);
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

/// The inspector's toggle (RSB-74): the panel icon in a 44 pt target `r`, at the end of the
/// inspector's header, or with `alone` on a compact surface of its own while the inspector is
/// closed. Both are the same control, so the keyboard stays on it when it moves.
pub(crate) fn inspector_toggle(app: &mut FigApp, ui: &mut Ui, r: Rect, alone: bool) {
    let t = Tokens::get(ui.ctx());
    let on = app.inspector_shown();
    let name = if on { tr("Collapse inspector") } else { tr("Show inspector") };
    let resp = ui.interact(r, egui::Id::unique("inspector_toggle"), Sense::click()).tip(name);
    a11y::toggle(&resp, name, on);
    let round = CornerRadius::same(12);
    if alone {
        ui.painter().rect(r, round, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    }
    crate::anim::wash(ui, &resp, r.shrink(if alone { 0.0 } else { 6.0 }), round, t.hover);
    icon_at(ui, r.center(), Icon::Panels, t.icon);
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
    crate::anim::wash(ui, &resp, r, CornerRadius::same(12), t.hover);
    ui.painter().text(pos2(r.min.x + 9.0, r.center().y), Align2::LEFT_CENTER, shown, regular(13.0), t.text);
    icon_at(ui, pos2(r.max.x - 16.0, r.center().y), Icon::Chevron, t.icon_secondary);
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
    let split = r.min.x + 30.0;
    let play = Rect::from_min_max(r.min, pos2(split, r.max.y));
    let keys = present_keys();
    let presp = click(ui, "play", play).tip(format!("{}  {keys}", tr("Present")));
    a11y::button(&presp, tr("Present"));
    let mresp = click(ui, "play_menu", Rect::from_min_max(pos2(split, r.min.y), r.max)).tip(tr("Present or preview"));
    a11y::menu_button(&mresp, tr("Present or preview"), a11y::menu_open(&mresp));
    crate::anim::wash_on(ui, &mresp, presp.hovered(), r, CornerRadius::same(12), t.hover);
    icon_at(ui, pos2(r.min.x + 20.0, r.center().y), Icon::Play, t.icon);
    icon_at(ui, pos2(r.min.x + 38.0, r.center().y), Icon::Chevron, t.icon_secondary);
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
    let has = |a: Action| dropped.contains(&a);
    let unread = if has(Action::Bell) { app.ui.notices.unread() } else { 0 };
    let mut name = tr("More actions").to_owned();
    if unread > 0 {
        name = format!("{name} · {}", trf("Notifications, {n} unread", &[("n", &unread)]));
    }
    let resp = click(ui, "topbar_more", r).tip(name.as_str());
    a11y::menu_button(&resp, &name, a11y::menu_open(&resp));
    crate::anim::wash(ui, &resp, r, CornerRadius::same(12), t.hover);
    icon_at(ui, r.center(), Icon::Dots, t.icon);
    if unread > 0 {
        ui.painter().circle(r.center() + vec2(8.0, -7.0), 3.5, t.accent_text, Stroke::new(1.5, t.canvas));
    }
    menu_popup(&resp).width(220.0).show(|ui| {
        if has(Action::Export) && menu_item(ui, tr("Export"), crate::shortcuts::shortcut("file.export").unwrap_or("")) {
            crate::menus::invoke(app, "file.export");
            ui.close();
        }
        if has(Action::Presence) {
            crate::live::people_rows(app, ui);
        }
        if has(Action::Bell) {
            let label = if unread == 0 { tr("Notifications").to_owned() } else { trf("Notifications, {n} unread", &[("n", &unread)]) };
            if menu_item(ui, &label, "") {
                app.ui.notices.set_open(true);
                ui.close();
            }
        }
        if has(Action::Theme) && menu_item(ui, tr("Toggle light/dark theme"), "") {
            toggle_theme(app);
            ui.close();
        }
        if has(Action::Preview) {
            ui.separator();
            if menu_item(ui, tr("Present"), &present_keys()) {
                app.run("proto.present", json!({}));
                ui.close();
            }
            preview_item(app, ui);
        }
        if has(Action::Zoom) {
            ui.separator();
            zoom_menu(app, ui);
        }
    });
    // Without the bell on the bar its list hangs from here.
    if has(Action::Bell) {
        if app.ui.notices.is_open() {
            a11y::popup(&mut app.ui.nav, resp.id, crate::notices::list_id());
        }
        crate::notices::list(app, ui.ctx(), t, r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(Action, f32)> {
        use Action::*;
        vec![(Zoom, 76.0), (Preview, 56.0), (Export, 92.0), (Share, 64.0), (Presence, 104.0), (Bell, 44.0), (Theme, 44.0)]
    }

    #[test]
    fn actions_leave_for_more_by_priority_and_share_stays() {
        let wide = fit(all(), 1000.0);
        assert_eq!((wide.shown.len(), wide.more.len()), (7, 0));
        // The design's widths: two lines between the three groups.
        assert_eq!(wide.width(), 480.0 + 4.0 * GAP + 2.0 * (2.0 * GROUP_GAP + 1.0));
        let narrow = fit(all(), 0.0);
        assert_eq!(narrow.more, DROPS);
        let shown: Vec<Action> = narrow.shown.iter().map(|(a, _)| *a).collect();
        assert_eq!(shown, [Action::Share, Action::More]);
        // The compact bar of the design: zoom, preview, share and the rest in More.
        let compact = fit(all(), 270.0);
        let shown: Vec<Action> = compact.shown.iter().map(|(a, _)| *a).collect();
        assert_eq!(shown, [Action::Zoom, Action::Preview, Action::Share, Action::More]);
        // Every width shows each action once, on the bar or in More, and keeps to its room where
        // it can.
        for room in (100..700).step_by(10) {
            let p = fit(all(), room as f32);
            let on_bar = p.shown.iter().filter(|(a, _)| *a != Action::More).count();
            assert_eq!(on_bar + p.more.len(), 7, "{room}");
            assert!(p.width() <= room as f32 || p.more == DROPS, "{room}: {}", p.width());
        }
    }
}
