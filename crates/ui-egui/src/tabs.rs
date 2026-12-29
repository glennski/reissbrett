//! The desktop tab strip: home, one tab per open file, new tab. In a frameless window it is also
//! the title bar: its empty space drags the window (double-click maximises), and it carries the
//! window buttons; the window's edges resize it.

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use reissbrett_doc::NodeId;
use serde_json::json;

use crate::a11y::Tip;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::present::{PresentTab, Presenter};
use crate::theme::{Tokens, regular};
use crate::{FigApp, TitleBar};

/// The strip's height on Home and while presenting; in an editor the row of tabs in the docked
/// panel ([`EDITOR_HEIGHT`]).
pub const HEIGHT: f32 = 40.0;
/// The bar over a canvas: the docked panel and the room above and below it (RSB-74).
pub const EDITOR_HEIGHT: f32 = crate::topbar::PANEL_H + 2.0 * crate::topbar::PANEL_GAP;
/// The editor's Home button and new-tab button.
const EDITOR_BUTTON: f32 = 44.0;
/// Where the tabs start after the Home button's left end: the button, the line after it and the
/// room around the line.
const HOME_ROOM: f32 = 53.0;
/// The room the Inset title bar's traffic lights take, left of the bar's content.
const LIGHTS: f32 = 76.0;
const MIN_TAB_WIDTH: f32 = 96.0;
const OVERFLOW_WIDTH: f32 = 56.0;
/// Size of the Home, new tab and theme icons, and of a tab's file, live and play marks and the
/// overflow chevron. 20 pt is drawn at 20 pt at 100 % and 200 % display scale (`icons::paint`
/// steps the 16 pt grid by quarters).
const BAR_ICON: f32 = 20.0;
/// How far a tab's capsule is in from the tab's edge: 32 pt high in the 40 pt bar.
const TAB_INSET: f32 = 4.0;
/// A tab's capsule (full radius).
const TAB_RADIUS: CornerRadius = CornerRadius::same(16);
/// Size of the new tab and theme buttons that hold their icons.
const BAR_BUTTON: f32 = 32.0;
/// The new-tab button's place after the last tab.
const NEW_TAB_ROOM: f32 = 44.0;
/// Left free between the new-tab button and the actions, to drag the window by.
const DRAG_GAP: f32 = 24.0;
/// Size of a tab's close cross.
const CLOSE_ICON: f32 = 12.0;
/// A document tab's width when the strip has the room.
const TAB_WIDTH: f32 = 220.0;
/// The design's slots in a tab, from its ends: the title starts after the file mark and takes what
/// is left; the close target's 28 pt slot ends 4 pt in, with the live mark's own slot before it.
const TITLE_AT: f32 = 36.0;
const CLOSE_AT: f32 = 18.0;
const CLOSE_ROOM: f32 = 36.0;
const LOCK_AT: f32 = 42.0;
const LOCK_ROOM: f32 = 28.0;
const OPEN_TIME: f64 = crate::motion::CHIP_MS as f64 / 1000.0;

/// Which tabs were open last frame and when the newly opened ones appeared. It is updated in place
/// in egui's memory; it only allocates when the set of tabs changes.
#[derive(Clone, Default)]
struct TabMotion {
    initialized: bool,
    known: Vec<u64>,
    opening: Vec<(u64, f64)>,
}

impl TabMotion {
    /// Track tabs added since the previous frame and expire their animations.
    fn begin_frame(&mut self, current: impl Iterator<Item = u64> + Clone, now: f64, reduce_motion: bool) {
        if !self.known.iter().copied().eq(current.clone()) {
            if self.initialized && !reduce_motion {
                for uid in current.clone().filter(|uid| !self.known.contains(uid)) {
                    self.opening.push((uid, now));
                }
            }
            self.known = current.collect();
        }
        self.initialized = true;
        if reduce_motion {
            self.opening.clear();
        } else {
            let known = &self.known;
            self.opening.retain(|(uid, started)| known.contains(uid) && now - *started < OPEN_TIME);
        }
    }
}

/// The entering tab's progress among `opening` (from [`TabMotion`]), or 1 when it is not animating.
fn open_progress(opening: &[(u64, f64)], uid: u64, now: f64) -> f32 {
    opening.iter().find(|(u, _)| *u == uid).map_or(1.0, |(_, started)| ((now - started) / OPEN_TIME).clamp(0.0, 1.0) as f32)
}

struct TabLayout {
    first: usize,
    widths: Vec<f32>,
    overflow: bool,
}

/// Shrink open tabs before moving the excess into the overflow menu.
fn tab_layout(preferred: &[f32], available: f32, active: Option<usize>) -> TabLayout {
    let count = preferred.len();
    let overflow = count as f32 * MIN_TAB_WIDTH > available;
    let visible = if overflow { ((available - OVERFLOW_WIDTH).max(0.0) / MIN_TAB_WIDTH).floor() as usize } else { count }.min(count);
    let first = active.unwrap_or(0).saturating_sub(visible / 2).min(count - visible);
    let mut widths = preferred[first..first + visible].to_vec();
    let budget = (available - if overflow { OVERFLOW_WIDTH } else { 0.0 }).max(0.0);
    let mut excess = (widths.iter().sum::<f32>() - budget).max(0.0);
    while excess > 0.01 {
        let flexible = widths.iter().filter(|w| **w > MIN_TAB_WIDTH + 0.01).count();
        if flexible == 0 {
            break;
        }
        let share = excess / flexible as f32;
        let mut removed = 0.0;
        for width in &mut widths {
            let shrink = (*width - MIN_TAB_WIDTH).max(0.0).min(share);
            *width -= shrink;
            removed += shrink;
        }
        excess -= removed;
    }
    TabLayout { first, widths, overflow }
}

/// Final document index and insertion marker for a tab dropped among the visible tabs.
fn tab_drop_position(visible: &[(usize, Rect)], from: usize, pointer_x: f32) -> Option<(usize, f32)> {
    let others: Vec<_> = visible.iter().copied().filter(|(index, _)| *index != from).collect();
    let slot = others.partition_point(|(_, rect)| rect.center().x < pointer_x);
    if let Some(&(index, rect)) = others.get(slot) {
        Some((index - usize::from(from < index), rect.min.x))
    } else {
        let &(index, rect) = others.last()?;
        Some((index + usize::from(from > index), rect.max.x))
    }
}

/// The width of one of the window buttons of a frameless window.
const WINDOW_BUTTON_W: f32 = 46.0;

/// Whether a file's canvas is in front, where the bar is the docked panel.
fn editor(app: &FigApp) -> bool {
    !app.ui.home && app.has_files() && app.ui.present.is_none()
}

/// How high the top bar is now.
pub fn height(app: &FigApp) -> f32 {
    if editor(app) { EDITOR_HEIGHT } else { HEIGHT }
}

/// The docked panel in the editor's bar `rect`: inset from the window's edges, after the traffic
/// lights of an inset title bar and before the window buttons `buttons_w` wide.
fn panel_rect(app: &FigApp, rect: Rect, buttons_w: f32) -> Rect {
    let left = if app.ui.title_bar == TitleBar::Inset { LIGHTS } else { crate::topbar::MARGIN };
    let right = if buttons_w > 0.0 { buttons_w + crate::topbar::PANEL_GAP } else { crate::topbar::MARGIN };
    Rect::from_min_max(
        pos2(rect.min.x + left, rect.min.y + crate::topbar::PANEL_GAP),
        pos2(rect.max.x - right, rect.min.y + crate::topbar::PANEL_GAP + crate::topbar::PANEL_H),
    )
}

/// Paints the bar and, over a canvas, its docked panel. Returns the row the tabs and actions are on,
/// where they start and end, and the width of the window buttons.
fn surface(app: &mut FigApp, ui: &mut Ui, t: &Tokens, editor: bool) -> (Rect, f32, f32, f32) {
    let rect = ui.max_rect();
    let band = ui.painter().add(egui::epaint::RectShape::filled(rect, 0.0, t.chrome));
    // Over a file the canvas runs behind the bar: it puts its image where the band was reserved,
    // under everything drawn after it, across the whole window. Set every pass, so a place reserved
    // before a switch to Home or a presenter is not taken up by a later one.
    app.canvas.backdrop = editor.then(|| (band, ui.ctx().content_rect()));
    let buttons_w = if app.ui.title_bar == TitleBar::Custom {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), HEIGHT));
        if editor {
            // The window's buttons keep a surface of their own over whatever the canvas shows.
            let under = Rect::from_min_max(pos2(bar.max.x - 3.0 * WINDOW_BUTTON_W, bar.min.y), bar.max);
            let corner = CornerRadius { sw: crate::theme::RADIUS_PANEL, ..CornerRadius::ZERO };
            ui.painter().rect(under, corner, t.canvas, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        }
        window_buttons(app, ui, bar)
    } else {
        0.0
    };
    if !editor {
        let x = rect.min.x + if app.ui.title_bar == TitleBar::Inset { LIGHTS } else { 8.0 };
        return (rect, x, rect.max.x - buttons_w - crate::topbar::MARGIN, buttons_w);
    }
    // F6 reaches the bar; its global actions are no longer in the Design panel.
    if !app.session.ds().is_ok_and(|d| d.view.ui_hidden) {
        crate::a11y::region(&mut app.ui.nav, ui, crate::a11y::Region::Topbar, egui::accesskit::Role::Toolbar, tr("Top bar"));
    }
    let panel = panel_rect(app, rect, buttons_w);
    ui.painter().rect(panel, CornerRadius::same(crate::theme::RADIUS_PANEL), t.canvas, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let row = Rect::from_center_size(panel.center(), vec2(panel.width(), HEIGHT));
    (row, panel.min.x + crate::topbar::PANEL_PAD, panel.max.x - crate::topbar::PANEL_PAD, buttons_w)
}

/// Draw the top tab bar: Home, document and presenter tabs, new-tab and window controls,
/// open/close/reorder animation and tab closing, pausing the presenter when going Home.
pub fn tab_bar(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // Over a file's canvas the bar is a panel docked above it; elsewhere it is a strip of the
    // shell's colour.
    let editor = editor(app);
    egui::Panel::top("tab_bar").exact_size(height(app)).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| {
        let (row, mut x, right, buttons_w) = surface(app, ui, &t, editor);
        let rect = ui.max_rect();
        x += home_tab(app, ui, &t, x, row, editor);
        let document_tabs: Vec<usize> = app.session.docs.iter().enumerate().filter_map(|(i, d)| app.shows(d.uid).then_some(i)).collect();
        let now = ui.input(|input| input.time);
        let motion_id = ui.scope_id().with("tab_motion");
        let current_uids = document_tabs.iter().filter_map(|&i| app.session.docs.get(i).map(|d| d.uid));
        let reduce_motion = app.reduce_motion();
        // Cloning `opening` is free while nothing animates (an empty Vec).
        let opening = ui.ctx().data_mut(|data| {
            let motion = data.get_temp_mut_or_default::<TabMotion>(motion_id);
            motion.begin_frame(current_uids, now, reduce_motion);
            motion.opening.clone()
        });
        let preferred = vec![TAB_WIDTH; document_tabs.len()];
        let present_pref: Vec<f32> = app.ui.presents.iter().map(present_tab_width).collect();
        // The global actions take what two tabs and the new-tab button leave; then the tabs take the
        // rest, less a gap to drag the window by.
        let tabs_want = (preferred.iter().chain(&present_pref).sum::<f32>()).min(2.0 * MIN_TAB_WIDTH + OVERFLOW_WIDTH);
        let plan = crate::topbar::plan(app, ui, editor, (right - x - tabs_want - NEW_TAB_ROOM - DRAG_GAP).max(0.0));
        let actions_x = right - plan.width();
        let room = (actions_x - x - NEW_TAB_ROOM - DRAG_GAP).max(0.0);
        let present_on = app.ui.present.as_ref().and(app.ui.present_active);
        let active_present = present_on.and_then(|id| app.ui.presents.iter().position(|p| p.id == id));
        let present_layout = tab_layout(&present_pref, present_room(room, &present_pref, !document_tabs.is_empty()), active_present);
        let present_used = present_layout.widths.iter().sum::<f32>() + if present_layout.overflow { OVERFLOW_WIDTH } else { 0.0 };
        let available = (room - present_used).max(0.0);
        let active_tab = document_tabs.iter().position(|&i| i == app.session.active);
        let layout = tab_layout(&preferred, available, active_tab);
        let mut tab_rects = Vec::with_capacity(layout.widths.len());
        let mut tab_x = x;
        for &width in &layout.widths {
            tab_rects.push(Rect::from_min_size(pos2(tab_x, row.min.y), vec2(width, HEIGHT)));
            tab_x += width;
        }
        let mut switch = None;
        let mut close = None;
        // A tab dragged off the strip, or "Open in new window", moves to a window of its own.
        let mut detach = None;
        let mut dragging = None;
        let mut dropped = None;
        let several = !ui.ctx().embed_viewports();
        for (slot, &w) in layout.widths.iter().enumerate() {
            let i = document_tabs[layout.first + slot];
            let d = &app.session.docs[i];
            let active = i == app.session.active && !app.ui.home && app.ui.present.is_none();
            let name = &d.doc.name;
            // In a live session: a mark after the name says whether others get in.
            let live = live_mark(app, d.uid);
            let lost = live_lost(app, d.uid);
            let dirty = d.is_dirty();
            let r = tab_rects[slot];
            let body_r = Rect::from_min_max(r.min, pos2(r.max.x - 32.0, r.max.y));
            let close_r = Rect::from_min_max(body_r.right_top(), r.max);
            let resp = ui.interact(body_r, ui.scope_id().with(("tab", d.uid)), Sense::click_and_drag());
            let cresp = ui.interact(close_r, ui.scope_id().with(("tabclose", d.uid)), Sense::click()).tip(tr("Close tab"));
            match tab_gesture(ui, &resp, row, several) {
                Some(TabGesture::Detach(p)) => detach = Some((i, Some(p))),
                Some(TabGesture::Drop(x)) => dropped = Some((i, x)),
                Some(TabGesture::Drag(p)) => dragging = Some((i, p)),
                None => {}
            }
            if several {
                // The tab strip's own menu takes the theme like its overflow menus (the in-app
                // menus stay dark, #843): its rows read on the white popup of the light theme.
                crate::right::context_popup(&resp).show(|ui| {
                    if crate::right::menu_item(ui, tr("Open in new window"), "") {
                        detach = Some((i, None));
                        ui.close();
                    }
                });
            }
            let branch_parent =
                d.branch_of.as_ref().and_then(|(main, _)| app.session.docs.iter().find(|m| m.uid == *main)).map(|m| m.doc.name.as_str());
            let label =
                if lost { trf("{name}, disconnected from its live session", &[("name", name)]) } else { tab_label(name, branch_parent, live) };
            // A title the tab cuts short is spelled out under the pointer.
            let cut = ui.painter().layout_no_wrap(name.clone(), regular(12.0), t.text).size().x > w - TITLE_AT - CLOSE_ROOM;
            let resp = if live.is_some() || lost || branch_parent.is_some() || cut { resp.on_hover_text(&label) } else { resp };
            crate::a11y::tab(&resp, &label, active);
            let progress = open_progress(&opening, d.uid, now);
            let tab = TabPaint {
                name,
                kind: d.doc.kind,
                branch: d.branch_of.is_some(),
                rect: r,
                width: w,
                state: [active, resp.hovered(), cresp.hovered(), dirty],
                key: d.uid,
                live,
                lost,
                progress,
            };
            paint_tab(ui, &t, &tab);
            if cresp.clicked() {
                close = Some(i);
            }
            if resp.clicked() && close.is_none() {
                switch = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(i);
            }
            x += w;
        }
        let visible: Vec<(usize, Rect)> = tab_rects.iter().copied().enumerate().map(|(slot, r)| (document_tabs[layout.first + slot], r)).collect();
        if let Some((from, p)) = dragging
            && (row.min.y - 12.0..=row.max.y + 12.0).contains(&p.y)
            && let Some((_, at)) = tab_drop_position(&visible, from, p.x)
        {
            ui.painter().line_segment([pos2(at, row.min.y + 5.0), pos2(at, row.max.y - 5.0)], Stroke::new(3.0, crate::theme::MARK));
        }
        let reorder = dropped.and_then(|(from, at)| tab_drop_position(&visible, from, at).map(|(to, _)| (from, to)));
        if layout.overflow {
            let hidden = document_tabs.len() - layout.widths.len();
            let resp = overflow_button(ui, &t, pos2(x, row.min.y), "tab_overflow", tr("Open files"), hidden);
            switch = doc_overflow_menu(app, &resp, &document_tabs).or(switch);
            x += OVERFLOW_WIDTH;
        }
        // Presentations live in their own tabs. Switching back to the design keeps the player
        // state (current screen, navigation history and scroll position) for the return trip.
        let mut to_present = None;
        let mut close_present_tab = None;
        for (tab, &w) in app.ui.presents.iter().skip(present_layout.first).zip(&present_layout.widths) {
            let active = present_on == Some(tab.id);
            let (clicked, closed) = present_tab(ui, &t, tab, Rect::from_min_size(pos2(x, row.min.y), vec2(w, HEIGHT)), active);
            if clicked && !active {
                to_present = Some(tab.id);
            }
            if closed {
                close_present_tab = Some(tab.id);
            }
            x += w;
        }
        if present_layout.overflow {
            let hidden = app.ui.presents.len() - present_layout.widths.len();
            let resp = overflow_button(ui, &t, pos2(x, row.min.y), "present_overflow", tr("Open presentations"), hidden);
            to_present = present_overflow_menu(app, &resp, present_on).or(to_present);
            x += OVERFLOW_WIDTH;
        }
        // New tab.
        let size = if editor { EDITOR_BUTTON } else { BAR_BUTTON };
        let nr = Rect::from_center_size(pos2(x + 4.0 + size / 2.0, row.center().y), Vec2::splat(size));
        let nresp = ui.interact(nr, ui.scope_id().with("newtab"), Sense::click()).tip(crate::shortcuts::tip(tr("New design file"), "file.new"));
        let round = if editor { 12 } else { crate::theme::RADIUS_CONTROL };
        crate::anim::wash(ui, &nresp, nr, CornerRadius::same(round), t.hover);
        let glyph = if editor { 16.0 } else { BAR_ICON };
        icons::paint(ui.painter(), Rect::from_center_size(nr.center(), Vec2::splat(glyph)), Icon::Plus, t.icon);
        if nresp.clicked() {
            pause_present(app);
            crate::menus::invoke(app, "file.new");
            app.ui.home = false;
        }
        crate::topbar::show(app, ui, &t, row, actions_x, &plan);
        if app.ui.title_bar != TitleBar::Native {
            drag_free_space(ui, rect, "titlebar_drag", nr.max.x, actions_x);
            // The room above the docked panel drags the window too.
            if editor {
                let above = Rect::from_min_max(rect.min, pos2(rect.max.x - buttons_w, row.center().y - crate::topbar::PANEL_H / 2.0));
                drag_free_space(ui, above, "titlebar_drag_above", above.min.x, above.max.x);
            }
        }
        if let Some(i) = switch {
            pause_present(app);
            app.run("doc.switch", json!({"index": i}));
            app.ui.home = false;
        }
        if let Some(id) = close_present_tab {
            close_present(app, id);
        } else if let Some(id) = to_present {
            show_present(app, id);
        }
        if let Some((i, at)) = detach {
            detach_tab(app, ui, i, at);
        }
        if let Some((from, to)) = reorder
            && from != to
        {
            app.run("file.moveTab", json!({"from": from, "to": to}));
        }
        if let Some(i) = close {
            close_tab(app, ui, i);
        }
        if !opening.is_empty() {
            ui.ctx().request_repaint();
        }
    });
}

/// The button at `at` that opens a menu of the tabs that did not fit: how many there are.
fn overflow_button(ui: &mut Ui, t: &Tokens, at: egui::Pos2, salt: &str, label: &'static str, hidden: usize) -> egui::Response {
    let r = Rect::from_min_size(at, vec2(OVERFLOW_WIDTH, HEIGHT));
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).tip(label);
    crate::a11y::menu_button(&resp, label, crate::a11y::menu_open(&resp));
    crate::anim::wash(ui, &resp, r.shrink(TAB_INSET), TAB_RADIUS, t.hover);
    ui.painter().text(pos2(r.center().x - 8.0, r.center().y), Align2::CENTER_CENTER, format!("+{hidden}"), regular(12.0), t.text);
    let chevron = Rect::from_center_size(pos2(r.center().x + 13.0, r.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), chevron, Icon::Chevron, t.icon_secondary);
    resp
}

/// Only the free space between `from_x` and `to_x` drags the window (a full-bar drag target would
/// steal tab drags); double click maximizes.
fn drag_free_space(ui: &mut Ui, rect: Rect, salt: &str, from_x: f32, to_x: f32) {
    if from_x >= to_x {
        return;
    }
    let free = Rect::from_min_max(pos2(from_x, rect.min.y), pos2(to_x, rect.max.y));
    // For the pointer alone: nothing here can be done from the keyboard, so Tab passes it by.
    let drag = ui.interact(free, ui.scope_id().with(salt), Sense::CLICK | Sense::DRAG);
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
}

/// Closes tab `i`: with unsaved changes it asks first (Don't Save / Cancel / Save), and Alt held
/// drops them without asking.
fn close_tab(app: &mut FigApp, ui: &Ui, i: usize) {
    // A branch tab's edits live on in its main file: closing it loses nothing.
    let dirty = app.session.docs.get(i).is_some_and(|d| d.is_dirty() && d.branch_of.is_none());
    if dirty && ui.input(|inp| inp.modifiers.alt) {
        app.run("file.close", json!({"index": i, "force": true}));
    } else {
        crate::windows::ask_close_tab(app, i);
    }
}

/// The Home tab at `x` on `row`; returns its width. In the editor's panel it is a 44 pt button
/// with a line before the tabs; elsewhere it is the rail's own width, so its icon sits on the
/// rail's centre line like the icons below it.
fn home_tab(app: &mut FigApp, ui: &mut Ui, t: &Tokens, x: f32, row: Rect, editor: bool) -> f32 {
    let (w, hr) = if editor {
        (HOME_ROOM, Rect::from_min_size(pos2(x, row.center().y - EDITOR_BUTTON / 2.0), Vec2::splat(EDITOR_BUTTON)))
    } else if app.ui.title_bar == TitleBar::Inset || app.ui.mirrored {
        (44.0, Rect::from_min_size(pos2(x, row.min.y), vec2(44.0, HEIGHT)))
    } else {
        (row.min.x + crate::layers::RAIL_WIDTH - x, Rect::from_min_size(row.min, vec2(crate::layers::RAIL_WIDTH, HEIGHT)))
    };
    let hresp = ui.interact(hr, ui.scope_id().with("home"), Sense::click()).tip(tr("Home"));
    let home_active = (app.ui.home || !app.has_files()) && app.ui.present.is_none();
    crate::a11y::tab(&hresp, tr("Home"), home_active);
    let (plate, round, glyph) = if editor { (hr, CornerRadius::same(12), 16.0) } else { (hr.shrink(TAB_INSET), TAB_RADIUS, BAR_ICON) };
    crate::anim::state_wash(ui, &hresp, home_active, plate, round, t.tab_active, t.hover);
    icons::paint(ui.painter(), Rect::from_center_size(hr.center(), Vec2::splat(glyph)), Icon::Home, t.icon);
    if editor {
        let at = hr.max.x + 4.0;
        ui.painter().line_segment([pos2(at, row.center().y - 10.0), pos2(at, row.center().y + 10.0)], Stroke::new(1.0, t.separator));
    }
    if hresp.clicked() {
        pause_present(app);
        app.ui.home = true;
    }
    w
}

/// What a drag on a document tab is doing.
enum TabGesture {
    /// Released far off the strip: the tab moves to a window of its own, at this point.
    Detach(egui::Pos2),
    /// Released on the strip, at this x.
    Drop(f32),
    /// Still dragging, at this point.
    Drag(egui::Pos2),
}

/// The drag on a tab body `resp` in the tab bar `rect`, if any.
fn tab_gesture(ui: &Ui, resp: &egui::Response, rect: Rect, several: bool) -> Option<TabGesture> {
    if !(resp.dragged() || resp.drag_stopped()) {
        return None;
    }
    let p = ui.input(|inp| inp.pointer.latest_pos())?;
    if !resp.drag_stopped() {
        return Some(TabGesture::Drag(p));
    }
    if several && (p.y - rect.center().y).abs() > HEIGHT * 2.0 {
        Some(TabGesture::Detach(p))
    } else if (rect.min.y - 12.0..=rect.max.y + 12.0).contains(&p.y) {
        Some(TabGesture::Drop(p.x))
    } else {
        None
    }
}

/// The menu of document tabs that did not fit: the one picked.
fn doc_overflow_menu(app: &FigApp, resp: &egui::Response, document_tabs: &[usize]) -> Option<usize> {
    let mut switch = None;
    crate::right::menu_popup(resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for &i in document_tabs {
                let Some(d) = app.session.docs.get(i) else { continue };
                let on = i == app.session.active && !app.ui.home && app.ui.present.is_none();
                let label = if d.is_dirty() { format!("{} •", d.doc.name) } else { d.doc.name.clone() };
                if crate::right::menu_check(ui, on, &label, "") {
                    switch = Some(i);
                    ui.close();
                }
            }
        });
    });
    switch
}

/// The menu of presentation tabs that did not fit: the one picked (not the one already shown).
fn present_overflow_menu(app: &FigApp, resp: &egui::Response, present_on: Option<u64>) -> Option<u64> {
    let mut to_present = None;
    crate::right::menu_popup(resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for tab in &app.ui.presents {
                let on = present_on == Some(tab.id);
                if crate::right::menu_check(ui, on, &present_tab_name(tab), "") {
                    if !on {
                        to_present = Some(tab.id);
                    }
                    ui.close();
                }
            }
        });
    });
    to_present
}

/// Moves tab `i` to a window of its own; `at` is where the pointer let go, in the tab bar.
fn detach_tab(app: &mut FigApp, ui: &Ui, i: usize, at: Option<egui::Pos2>) {
    // Where the pointer let go, on the screen.
    let at = at.and_then(|p| ui.input(|inp| inp.viewport().inner_rect).map(|r| r.min + p.to_vec2() - vec2(60.0, HEIGHT / 2.0)));
    if let Err(e) = crate::windows::open(app, ui.ctx(), Some(i), None, at) {
        app.toast(e);
    }
}

/// A tab's accessible name: `name`, its main file when a branch, and in a live session whether
/// others get in.
fn tab_label(name: &str, branch_of: Option<&str>, live: Option<bool>) -> String {
    let base = match branch_of {
        Some(file) => trf("{name}, branch of {file}", &[("name", &name), ("file", &file)]),
        None => name.to_string(),
    };
    match live {
        Some(true) => trf("{name}, in a live session", &[("name", &base)]),
        Some(false) => trf("{name}, online, open only to you", &[("name", &base)]),
        None => base,
    }
}

/// What to draw for one document tab.
struct TabPaint<'a> {
    name: &'a str,
    kind: reissbrett_doc::FileKind,
    branch: bool,
    rect: Rect,
    width: f32,
    /// [active, body hovered, close hovered, unsaved changes].
    state: [bool; 4],
    /// What the tab's own fades are keyed by (its file).
    key: u64,
    /// In a live session: whether others get in.
    live: Option<bool>,
    /// Disconnected from its live session.
    lost: bool,
    /// How far the opening animation is (0..=1).
    progress: f32,
}

/// Draws a document tab: background, icon, name, live mark, unsaved dot and close button.
fn paint_tab(ui: &Ui, t: &Tokens, tab: &TabPaint) {
    let TabPaint { name, kind, branch, rect: r, width: w, state: [active, hovered, close_hovered, dirty], key, live, lost, progress } = *tab;
    let lock_w = if live.is_some() || lost { LOCK_ROOM } else { 0.0 };
    let dot_w = if dirty { 12.0 } else { 0.0 };
    let paint_r = r.translate(vec2(-28.0 * (1.0 - progress).powi(2), 0.0));
    let painter = ui.painter().with_clip_rect(r);
    // The design's capsule: 32 pt high inside the 40 pt bar, 4 pt in on every side.
    let pill = paint_r.shrink(TAB_INSET);
    // The capsule fades between rest, hover and active rather than switching.
    let ctx = ui.ctx();
    let on = crate::anim::fade(ctx, egui::Id::unique(("tab-on", key)), active, crate::anim::TOGGLE_MS);
    let over = crate::anim::fade(
        ctx,
        egui::Id::unique(("tab-hover", key)),
        hovered || close_hovered,
        if hovered || close_hovered { crate::anim::HOVER_MS } else { crate::anim::EXIT_MS },
    );
    if on > 0.0 || over > 0.0 {
        let fill = crate::anim::mix(t.hover.gamma_multiply(over), t.tab_active, on);
        painter.rect_filled(pill, TAB_RADIUS, fill.linear_multiply(progress));
    }
    icons::paint(
        &painter,
        Rect::from_center_size(pos2(paint_r.min.x + 18.0, paint_r.center().y), Vec2::splat(BAR_ICON)),
        if branch { Icon::Branch } else { icons::file_mark(kind) },
        crate::theme::MARK.linear_multiply(progress),
    );
    // The unsaved-changes dot follows the name on screen, whichever way the name reads.
    let shown = crate::bidi::paint_name(
        &painter,
        pos2(paint_r.min.x + TITLE_AT, paint_r.center().y),
        name,
        regular(12.0),
        t.text.linear_multiply(progress),
        (w - TITLE_AT - CLOSE_ROOM - lock_w - dot_w).max(0.0),
    );
    let at = Rect::from_center_size(pos2(paint_r.max.x - LOCK_AT, paint_r.center().y), Vec2::splat(BAR_ICON));
    if lost {
        icons::paint(&painter, at, Icon::LiveDisconnected, t.danger.linear_multiply(progress));
    } else if let Some(shared) = live {
        // A padlock while others can't get in.
        let (mark, color) = if shared { (crate::online::mark(shared), t.success) } else { (Icon::Lock, t.icon_secondary) };
        icons::paint(&painter, at, mark, color.linear_multiply(progress));
    }
    if dirty {
        painter.text(pos2(shown.max.x + 4.0, paint_r.center().y), Align2::LEFT_CENTER, "•", regular(12.0), t.text.linear_multiply(progress));
    }
    let cr = Rect::from_center_size(pos2(paint_r.max.x - CLOSE_AT, paint_r.center().y), Vec2::splat(24.0));
    // The close target never overlaps the draggable body, including on inactive tabs.
    if hovered || close_hovered || active {
        let close_over = crate::anim::fade(
            ctx,
            egui::Id::unique(("tab-close", key)),
            close_hovered,
            if close_hovered { crate::anim::HOVER_MS } else { crate::anim::EXIT_MS },
        );
        if close_over > 0.0 {
            painter.rect_filled(cr, CornerRadius::same(12), t.pressed.gamma_multiply(close_over).linear_multiply(progress));
        }
        icons::paint(&painter, Rect::from_center_size(cr.center(), Vec2::splat(CLOSE_ICON)), Icon::Close, t.icon_secondary.linear_multiply(progress));
    }
}

/// One presentation tab in `r`: whether it was clicked and whether it was closed (its X or a
/// middle click).
fn present_tab(ui: &mut Ui, t: &Tokens, tab: &PresentTab, r: Rect, active: bool) -> (bool, bool) {
    let label = present_tab_name(tab);
    let body_r = Rect::from_min_max(r.min, pos2(r.max.x - 32.0, r.max.y));
    let close_r = Rect::from_min_max(body_r.right_top(), r.max);
    let resp = ui.interact(body_r, ui.scope_id().with(("presentation_tab", tab.id)), Sense::click()).tip(tr("Present"));
    let cresp = ui.interact(close_r, ui.scope_id().with(("presentation_close", tab.id)), Sense::click()).tip(tr("Close preview"));
    crate::a11y::tab(&resp, &label, active);
    let hovered = resp.hovered() || cresp.hovered();
    let on = crate::anim::fade(ui.ctx(), resp.id.with("anim-on"), active, crate::anim::TOGGLE_MS);
    let over = crate::anim::fade(ui.ctx(), resp.id.with("anim-over"), hovered, if hovered { crate::anim::HOVER_MS } else { crate::anim::EXIT_MS });
    if on > 0.0 || over > 0.0 {
        ui.painter().rect_filled(r.shrink(TAB_INSET), TAB_RADIUS, crate::anim::mix(t.hover.gamma_multiply(over), t.tab_active, on));
    }
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), Vec2::splat(BAR_ICON)), Icon::Play, t.icon);
    crate::bidi::paint_name(ui.painter(), pos2(r.min.x + 40.0, r.center().y), &label, regular(12.0), t.text, r.width() - 72.0);
    if hovered || active {
        let cr = Rect::from_center_size(close_r.center() - vec2(4.0, 0.0), Vec2::splat(24.0));
        crate::anim::wash(ui, &cresp, cr, CornerRadius::same(12), t.pressed);
        icons::paint(ui.painter(), Rect::from_center_size(cr.center(), Vec2::splat(CLOSE_ICON)), Icon::Close, t.icon_secondary);
    }
    let closed = cresp.clicked() || resp.middle_clicked() || cresp.middle_clicked();
    (resp.clicked(), closed)
}

/// The part of the strip's free `room` the presentation tabs may use: all they want, but at most
/// half of it while file tabs share the strip, so they shrink or overflow before covering controls.
fn present_room(room: f32, preferred: &[f32], files: bool) -> f32 {
    preferred.iter().sum::<f32>().min(if files { room / 2.0 } else { room })
}

fn present_tab_width(tab: &PresentTab) -> f32 {
    (regular(12.0).size * 0.6 * present_tab_name(tab).chars().count() as f32 + 64.0).clamp(140.0, 260.0)
}

/// "file - page", or the file alone when the page has no name.
fn present_tab_name(tab: &PresentTab) -> String {
    if tab.page_name.is_empty() { tab.file.clone() } else { format!("{} - {}", tab.file, tab.page_name) }
}

/// The presentation tabs for `ui.inspect`: each one's name and whether it is on screen.
pub fn present_tabs_inspect(app: &FigApp) -> serde_json::Value {
    let on_screen = |id| app.ui.present.is_some() && app.ui.present_active == Some(id);
    app.ui.presents.iter().map(|t| json!({"name": present_tab_name(t), "active": on_screen(t.id)})).collect()
}

/// The presenter on screen, else the paused one of the active presentation tab.
pub fn shown_or_paused(app: &FigApp) -> Option<&Presenter> {
    app.ui.present.as_ref().or_else(|| {
        let id = app.ui.present_active?;
        app.ui.presents.iter().find(|t| t.id == id)?.pres.as_ref()
    })
}

/// The index of the open file with `uid`, when a file tab shows it.
fn owner(app: &FigApp, uid: u64) -> Option<usize> {
    app.session.docs.iter().position(|d| d.uid == uid && app.shows(uid))
}

/// The presentation on screen plays the file in front (or no tab holds it). Only then may it read
/// and change that file.
pub fn present_owner_active(app: &FigApp) -> bool {
    let Some(tab) = app.ui.present_active.and_then(|id| app.ui.presents.iter().find(|t| t.id == id)) else { return true };
    owner(app, tab.doc_uid).is_some_and(|i| i == app.session.active)
}

/// Puts the presenter on screen back into its tab, where it keeps its state.
pub(crate) fn pause_present(app: &mut FigApp) {
    let Some(p) = app.ui.present.take() else { return };
    let id = app.ui.present_active;
    if let Some(t) = app.ui.presents.iter_mut().find(|t| Some(t.id) == id) {
        t.pres = Some(p);
    }
}

/// Presents from `start`: the tab of its page in this file shows again (from `start` when that
/// changed), else a new tab opens.
pub fn open_present(app: &mut FigApp, start: NodeId) {
    let Ok(ds) = app.session.ds() else { return };
    let (uid, path) = (ds.uid, ds.path.clone());
    let page = ds.doc.page_of(start).unwrap_or(ds.page);
    let file = ds.doc.name.clone();
    let page_name = ds.doc.node(page).map(|n| n.name.clone()).unwrap_or_default();
    let mut pres = Presenter::new(start);
    pres.view = app.ui.present_view;
    let same = |t: &&PresentTab| t.page == page && (t.doc_uid == uid || (path.is_some() && t.path == path));
    if let Some(id) = app.ui.presents.iter().find(same).map(|t| t.id) {
        show_present(app, id);
        if app.ui.present.as_ref().is_some_and(|p| p.start() != start) {
            app.ui.present = Some(pres);
        }
        return;
    }
    pause_present(app);
    let id = app.ui.present_next;
    app.ui.present_next += 1;
    app.ui.presents.push(PresentTab { id, pres: None, doc_uid: uid, path, page, file, page_name });
    app.ui.present = Some(pres);
    app.ui.present_active = Some(id);
    app.ui.home = false;
}

/// Brings tab `id` to the front and its file too, when that file is open.
fn show_present(app: &mut FigApp, id: u64) {
    app.ui.home = false;
    if app.ui.present.is_some() && app.ui.present_active == Some(id) {
        return;
    }
    pause_present(app);
    let Some(tab) = app.ui.presents.iter_mut().find(|t| t.id == id) else { return };
    let Some(p) = tab.pres.take() else { return };
    let uid = tab.doc_uid;
    if let Some(i) = owner(app, uid).filter(|i| *i != app.session.active) {
        app.run("doc.switch", json!({"index": i}));
    }
    app.ui.present = Some(p);
    app.ui.present_active = Some(id);
}

/// Closes tab `id`. If it was on screen, its file comes to the front, or Home when it is closed.
pub fn close_present(app: &mut FigApp, id: u64) {
    let Some(k) = app.ui.presents.iter().position(|t| t.id == id) else { return };
    let tab = app.ui.presents.remove(k);
    if app.ui.present_active != Some(id) {
        return;
    }
    app.ui.present_active = None;
    if app.ui.present.take().is_none() {
        return;
    }
    match owner(app, tab.doc_uid) {
        Some(i) => {
            if i != app.session.active {
                app.run("doc.switch", json!({"index": i}));
            }
            app.ui.home = false;
        }
        None => app.ui.home = true,
    }
}

/// A file that opens again has a new uid. Find it by its path to give its tabs back.
pub fn relink_presents(app: &mut FigApp) {
    let docs = &app.session.docs;
    for t in &mut app.ui.presents {
        let found = docs.iter().find(|d| d.uid == t.doc_uid).or_else(|| docs.iter().find(|d| t.path.is_some() && d.path == t.path));
        if let Some(d) = found {
            t.doc_uid = d.uid;
            t.path = d.path.clone();
            t.file = d.doc.name.clone();
            if let Some(n) = d.doc.node(t.page) {
                t.page_name = n.name.clone();
            }
        }
    }
}

/// What the tab of document `uid` says about its live session: others get in (`true`: a session
/// this app hosts or joined, a file shared online), only you do (`false`: a file of yours on a
/// server, not shared now), or it has none.
pub fn live_mark(app: &FigApp, uid: u64) -> Option<bool> {
    let live = app.session.live_of(uid);
    live.shared().filter(|_| live.doc_uid == Some(uid))
}

/// Document `uid` is a live session's whose connection is gone: what happens in it reaches no one.
pub fn live_lost(app: &FigApp, uid: u64) -> bool {
    let live = app.session.live_of(uid);
    live.disconnected() && live.doc_uid == Some(uid)
}

/// Minimise, maximise/restore and close at the right end of the title bar; returns their width.
fn window_buttons(app: &mut FigApp, ui: &mut Ui, bar: Rect) -> f32 {
    const W: f32 = WINDOW_BUTTON_W;
    let t = Tokens::get(ui.ctx());
    let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    let buttons = [
        (Icon::WinMinimize, tr("Minimize"), egui::ViewportCommand::Minimized(true)),
        (
            if max { Icon::WinRestore } else { Icon::WinMaximize },
            if max { tr("Restore") } else { tr("Maximize") },
            egui::ViewportCommand::Maximized(!max),
        ),
        (Icon::Close, tr("Close"), egui::ViewportCommand::Close),
    ];
    for (k, (icon, tip, cmd)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(bar.max.x - W * (3 - k) as f32, bar.min.y), vec2(W, bar.height()));
        let resp = ui.interact(r, ui.scope_id().with(("window_button", k)), Sense::click()).tip(tip);
        let close = k == 2;
        let mut col = t.icon;
        if resp.hovered() {
            // Closing turns the button red, the others take the hover tint.
            let fill = if close { Color32::from_rgb(0xE8, 0x11, 0x23) } else { t.hover };
            ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
            if close {
                col = Color32::WHITE;
            }
        }
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), icon, col);
        if resp.clicked() {
            if close {
                crate::windows::request_close(app, ui.ctx());
            } else {
                ui.ctx().send_viewport_cmd(cmd);
            }
        }
    }
    let all = Rect::from_min_max(pos2(bar.max.x - W * 3.0, bar.min.y), bar.max);
    ui.ctx().data_mut(|d| d.insert_temp(crate::dialogs::window_buttons_id(), all));
    W * 3.0
}

/// Invisible strips along a frameless window's edges and corners that resize it.
pub fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as D};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    const E: f32 = 5.0;
    let s = ctx.content_rect();
    let (x0, y0, x1, y1) = (s.min.x, s.min.y, s.max.x, s.max.y);
    let zones = [
        (Rect::from_min_max(pos2(x0 + E, y0), pos2(x1 - E, y0 + E)), D::North, CursorIcon::ResizeNorth),
        (Rect::from_min_max(pos2(x0 + E, y1 - E), pos2(x1 - E, y1)), D::South, CursorIcon::ResizeSouth),
        (Rect::from_min_max(pos2(x0, y0 + E), pos2(x0 + E, y1 - E)), D::West, CursorIcon::ResizeWest),
        (Rect::from_min_max(pos2(x1 - E, y0 + E), pos2(x1, y1 - E)), D::East, CursorIcon::ResizeEast),
        (Rect::from_min_max(pos2(x0, y0), pos2(x0 + E, y0 + E)), D::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(x1 - E, y0), pos2(x1, y0 + E)), D::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(x0, y1 - E), pos2(x0 + E, y1)), D::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(pos2(x1 - E, y1 - E), pos2(x1, y1)), D::SouthEast, CursorIcon::ResizeSouthEast),
    ];
    egui::Area::new(egui::Id::unique("window_resize_edges")).order(egui::Order::Foreground).fixed_pos(s.min).interactable(true).show(ctx, |ui| {
        for (k, (r, dir, cursor)) in zones.into_iter().enumerate() {
            let resp = ui.interact(r, egui::Id::unique(("window_edge", k)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    });
}

#[cfg(test)]
mod layout_tests {
    use super::{MIN_TAB_WIDTH, OPEN_TIME, OVERFLOW_WIDTH, TabMotion, open_progress, present_room, tab_drop_position, tab_layout};
    use egui::{Rect, pos2};

    #[test]
    fn many_presentation_tabs_stay_inside_their_share_of_the_strip() {
        let preferred = vec![260.0; 8];
        let room = 900.0;
        let layout = tab_layout(&preferred, present_room(room, &preferred, true), Some(7));
        assert!(layout.overflow);
        assert!(layout.first <= 7 && 7 < layout.first + layout.widths.len());
        assert!(layout.widths.iter().all(|&width| width >= MIN_TAB_WIDTH));
        assert!(layout.widths.iter().sum::<f32>() + OVERFLOW_WIDTH <= room / 2.0 + 0.01);
        assert_eq!(present_room(room, &preferred, false), room);
        assert_eq!(present_room(room, &[200.0], true), 200.0);
    }

    #[test]
    fn tabs_shrink_to_fit_before_overflowing() {
        let preferred = vec![120.0; 10];
        let layout = tab_layout(&preferred, 1100.0, Some(5));
        assert!(!layout.overflow);
        assert_eq!(layout.first, 0);
        assert_eq!(layout.widths.len(), preferred.len());
        assert!(layout.widths.iter().all(|&width| (width - 110.0).abs() < 0.01));
    }

    #[test]
    fn excess_tabs_leave_room_for_overflow_and_keep_the_active_tab_visible() {
        let preferred = vec![120.0; 24];
        let available = 1100.0;
        let layout = tab_layout(&preferred, available, Some(23));
        assert!(layout.overflow);
        assert!(layout.first <= 23 && 23 < layout.first + layout.widths.len());
        assert!(layout.widths.iter().all(|&width| width >= MIN_TAB_WIDTH));
        assert!(layout.widths.iter().sum::<f32>() + OVERFLOW_WIDTH <= available + 0.01);
    }

    #[test]
    fn drop_position_places_a_tab_between_its_neighbors() {
        let visible = (0..4)
            .map(|index| (index, Rect::from_min_max(pos2(index as f32 * 120.0, 0.0), pos2((index + 1) as f32 * 120.0, 40.0))))
            .collect::<Vec<_>>();
        assert_eq!(tab_drop_position(&visible, 0, 330.0).map(|(to, _)| to), Some(2));
        assert_eq!(tab_drop_position(&visible, 3, 30.0).map(|(to, _)| to), Some(0));
    }

    #[test]
    fn new_tabs_animate_unless_motion_is_reduced() {
        let mut motion = TabMotion::default();
        motion.begin_frame([1].into_iter(), 0.0, false);
        assert!(motion.opening.is_empty(), "the tabs open at start-up don't animate");
        motion.begin_frame([1, 2].into_iter(), 1.0, false);
        assert_eq!(open_progress(&motion.opening, 2, 1.0), 0.0);
        assert_eq!(open_progress(&motion.opening, 1, 1.0), 1.0);
        motion.begin_frame([1, 2].into_iter(), 1.0 + 2.0 * OPEN_TIME, false);
        assert!(motion.opening.is_empty(), "the animation ends");
        motion.begin_frame([1, 2, 3].into_iter(), 2.0, true);
        assert!(motion.opening.is_empty(), "Reduce motion opens tabs at once");
    }
}
