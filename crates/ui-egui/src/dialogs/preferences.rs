//! The Preferences window: the categories are tabs in the window's title bar (the tabs take the
//! place of a title, and there is no second row of them), and the active category's settings
//! scroll under it. The window keeps its name for assistive technology, and moves by its title
//! bar like the other dialogs.

use egui::{Context, CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_engine::Prefs;
use serde_json::json;

use super::{interface_size, top_window};
use crate::FigApp;
use crate::a11y::Tip;
use crate::i18n::{self, tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, semibold};

/// The categories of the Preferences window, in the order of its tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrefsTab {
    #[default]
    General,
    Editing,
    Appearance,
    Sharing,
    Agents,
    Privacy,
}

impl PrefsTab {
    pub const ALL: [PrefsTab; 6] =
        [PrefsTab::General, PrefsTab::Editing, PrefsTab::Appearance, PrefsTab::Sharing, PrefsTab::Agents, PrefsTab::Privacy];

    pub fn label(self) -> &'static str {
        match self {
            PrefsTab::General => tr("General"),
            PrefsTab::Editing => tr("Editing"),
            PrefsTab::Appearance => tr("Appearance"),
            PrefsTab::Sharing => tr("Sharing"),
            PrefsTab::Agents => tr("AI agents"),
            PrefsTab::Privacy => tr("Privacy"),
        }
    }
}

/// The window's width (the content's, inside its margins), less on a screen without the room.
const WIDTH: f32 = 480.0;
const MIN_WIDTH: f32 = 260.0;
/// The title bar's height, a tab's height in it, and a tab's padding to its label's sides.
const ROW_H: f32 = 32.0;
const TAB_H: f32 = 28.0;
const PAD: f32 = 10.0;
/// The gap between tabs, and the width of the button that holds the tabs that don't fit.
const GAP: f32 = 2.0;
const MORE_W: f32 = 28.0;

/// Draw the window when it is open: [`FigApp::ui`]'s `preferences`.
pub(super) fn show(app: &mut FigApp, ctx: &Context) {
    if !app.ui.preferences {
        return;
    }
    let t = Tokens::get(ctx);
    let title = tr("Preferences");
    let mut open = true;
    let width = WIDTH.min((ctx.content_rect().width() - 60.0).max(MIN_WIDTH));
    // The window can be taller than a small screen (the Privacy section lists every place the app
    // can reach out to): the settings scroll inside the screen instead of running off it.
    let room = (ctx.content_rect().height() - 200.0).max(200.0);
    // The top edge stays where it is when another category is shorter or longer.
    top_window(title, ctx, vec2(0.0, 72.0)).title_bar(false).show(ctx, |ui| {
        ui.set_width(width);
        title_bar(app, ui, &t, title, width, &mut open);
        ui.add_space(12.0);
        let tab = app.ui.preferences_tab;
        // The window offers only the room below its own top edge, which is little for a window
        // centred on the screen: the area asks for the height its content had, up to `room`.
        let kept = Id::unique("preferences_content_height").with(tab as u8);
        let want = ui.data(|d| d.get_temp::<f32>(kept)).unwrap_or(room).min(room);
        // Each category scrolls on its own and starts at the top the first time it is shown.
        let shown = egui::ScrollArea::vertical()
            .id_salt(("preferences_scroll", tab as u8))
            .max_height(room)
            .min_scrolled_height(want)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let prefs = app.session.prefs.clone();
                match tab {
                    PrefsTab::General => general(app, ui, &t, &prefs),
                    PrefsTab::Editing => editing(app, ui, &prefs),
                    PrefsTab::Appearance => appearance(app, ui, &t, &prefs),
                    PrefsTab::Sharing => sharing(app, ui, &t, &prefs),
                    PrefsTab::Agents => agents(app, ui),
                    PrefsTab::Privacy => crate::privacy_prefs::section(app, ui),
                }
            });
        ui.data_mut(|d| d.insert_temp(kept, shown.content_size.y));
    });
    if !open {
        app.ui.preferences = false;
    }
}

/// Which of the tabs (by index) show in `avail` pixels, given each one's width: all of them when
/// they fit, else as many as fit beside the button for the rest, and always the one in front (it
/// takes the place of the last that fits). The others are reached through that button.
fn visible_tabs(widths: &[f32], active: usize, avail: f32) -> Vec<usize> {
    let span = |tabs: &[usize]| tabs.iter().map(|&i| widths[i]).sum::<f32>() + GAP * tabs.len().saturating_sub(1) as f32;
    let all: Vec<usize> = (0..widths.len()).collect();
    if span(&all) <= avail {
        return all;
    }
    let room = avail - MORE_W - GAP;
    let mut shown: Vec<usize> = Vec::new();
    for i in 0..widths.len() {
        shown.push(i);
        if span(&shown) > room {
            shown.pop();
            break;
        }
    }
    if !shown.contains(&active) {
        while !shown.is_empty() && span(&shown) + GAP + widths[active] > room {
            shown.pop();
        }
        shown.push(active);
        shown.sort_unstable();
    }
    shown
}

/// The title bar: the categories as tabs, and the close button at the end. A tab is a stop of the
/// keyboard, and the arrow keys step to the next one (and select it).
fn title_bar(app: &mut FigApp, ui: &mut Ui, t: &Tokens, title: &str, width: f32, open: &mut bool) {
    let (row, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    // The close button, 24 points with its cross 16 points like the other dialogs' buttons.
    let close = Rect::from_min_size(pos2(row.max.x - 24.0, row.center().y - 12.0), vec2(24.0, 24.0));
    let close_resp = ui.interact(close, ui.scope_id().with("preferences_close"), Sense::click()).tip(trf("Close {name}", &[("name", &title)]));
    crate::anim::wash(ui, &close_resp, close, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    if close_resp.has_focus() {
        ui.painter().rect_stroke(close, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(2.0, t.focus), StrokeKind::Inside);
    }
    icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(close), Icon::Close, t.icon);
    if close_resp.clicked() {
        *open = false;
    }

    let label = |tab: PrefsTab, active: bool| {
        let colour = if active { t.text } else { t.text_secondary };
        ui.painter().layout_no_wrap(tab.label().into(), semibold(11.0), colour)
    };
    let widths: Vec<f32> = PrefsTab::ALL.iter().map(|&tab| label(tab, false).size().x + 2.0 * PAD).collect();
    let current = app.ui.preferences_tab;
    let active = PrefsTab::ALL.iter().position(|&tab| tab == current).unwrap_or(0);
    let avail = close.min.x - 8.0 - row.min.x;
    let shown = visible_tabs(&widths, active, avail);

    let tab_id = |i: usize| ui.scope_id().with(("preferences_tab", i));
    let mut x = row.min.x;
    let mut select = None;
    let mut focus = None;
    for &i in &shown {
        let tab = PrefsTab::ALL[i];
        let rect = Rect::from_min_size(pos2(x, row.center().y - TAB_H / 2.0), vec2(widths[i], TAB_H));
        x += widths[i] + GAP;
        let selected = i == active;
        let resp = ui.interact(rect, tab_id(i), Sense::click());
        crate::a11y::tab(&resp, tab.label(), selected);
        crate::anim::wash_on(ui, &resp, selected, rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        if selected {
            // The shape says which one is selected, besides the weight and the colour of its label.
            let bar = Rect::from_min_max(pos2(rect.min.x + PAD, rect.max.y - 2.0), pos2(rect.max.x - PAD, rect.max.y));
            ui.painter().rect_filled(bar, CornerRadius::same(1), t.accent_text);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(2.0, t.focus), StrokeKind::Inside);
            // The arrow keys are the tabs': they step through the list instead of moving the focus
            // to whatever lies beside it.
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let (left, right) =
                ui.input_mut(|input| (input.consume_key(Modifiers::NONE, Key::ArrowLeft), input.consume_key(Modifiers::NONE, Key::ArrowRight)));
            let next = if right {
                Some(i + 1)
            } else if left {
                i.checked_sub(1)
            } else {
                None
            };
            if let Some(next) = next.filter(|&n| n < PrefsTab::ALL.len()) {
                select = Some(PrefsTab::ALL[next]);
                focus = shown.contains(&next).then(|| tab_id(next));
            }
        }
        let galley = label(tab, selected);
        ui.painter().galley(pos2(rect.min.x + PAD, rect.center().y - galley.size().y / 2.0), galley, t.text);
        if resp.clicked() {
            select = Some(tab);
        }
    }
    if shown.len() < PrefsTab::ALL.len() {
        let rect = Rect::from_min_size(pos2(x, row.center().y - TAB_H / 2.0), vec2(MORE_W, TAB_H));
        let resp = ui.interact(rect, ui.scope_id().with("preferences_more_tabs"), Sense::click());
        crate::a11y::menu_button(&resp, tr("More categories"), crate::a11y::menu_open(&resp));
        crate::anim::wash_on(ui, &resp, resp.has_focus(), rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        if resp.has_focus() {
            ui.painter().rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(2.0, t.focus), StrokeKind::Inside);
        }
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(12.0, 12.0)), Icon::Chevron, t.icon_secondary);
        let resp = resp.on_hover_text(tr("More categories"));
        crate::right::menu_popup(&resp).show(|ui| {
            for (i, &tab) in PrefsTab::ALL.iter().enumerate() {
                if !shown.contains(&i) && crate::right::menu_check(ui, i == active, tab.label(), "") {
                    select = Some(tab);
                    ui.close();
                }
            }
        });
    }
    if let Some(tab) = select {
        app.ui.preferences_tab = tab;
    }
    if let Some(id) = focus {
        ui.memory_mut(|m| m.request_focus(id));
    }
}

/// Check boxes for on/off settings, each `(label, on, command)`; the commands run once all are drawn.
fn toggles(app: &mut FigApp, ui: &mut Ui, rows: &[(&str, bool, &str)]) {
    let mut run = Vec::new();
    for &(label, on, command) in rows {
        if crate::widgets::checkbox(ui, on, label) {
            run.push(command);
        }
    }
    for command in run {
        app.run(command, json!({}));
    }
}

/// General: saving and starting, who you are, the language.
fn general(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    // The browser has no files to save to.
    if !cfg!(target_arch = "wasm32") {
        toggles(
            app,
            ui,
            &[
                (tr("Save files automatically"), prefs.auto_save, "pref.autoSave"),
                (tr("Start on the Home screen"), prefs.start_on_home, "pref.startOnHome"),
            ],
        );
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        ui.label(tr("Your name"));
        crate::live::name_field(app, ui, egui::Id::unique("pref_user_name"), 160.0);
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(tr("Language"));
        // Each language by its own name; System follows the OS (the browser on the web).
        let langs = || {
            [("system", tr("System"))].into_iter().chain(i18n::languages().iter().filter(|l| crate::cjk::can_show(l.code)).map(|l| (l.code, l.name)))
        };
        let on = |code: &str| app.session.prefs.language.eq_ignore_ascii_case(code);
        let selected = langs().find(|(code, _)| on(code)).map_or(tr("System"), |(_, name)| name);
        let resp = crate::widgets::dropdown(ui, selected, 220.0, None);
        let mut pick = None;
        // Vertical-only fallback: keep the menu anchored to the dropdown's start edge.
        let alt = if ui.style().right_to_left { &[egui::RectAlign::TOP_END] } else { &[egui::RectAlign::TOP_START] };
        crate::right::menu_popup(&resp).align_alternatives(alt).show(|ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (code, name) in langs() {
                    if crate::right::menu_check(ui, on(code), name, "") {
                        pick = Some(code);
                        ui.close();
                    }
                }
            });
        });
        if let Some(code) = pick {
            app.run("pref.language", json!({"language": code}));
            ui.ctx().request_repaint();
        }
    });
    if let Some(lang) = i18n::current().filter(|l| l.draft) {
        let note = trf("{language}: draft translation, waiting for a native speaker's review.", &[("language", &lang.name)]);
        crate::widgets::label(ui, &note, t.text_secondary);
    }
}

/// Editing: how tools and the canvas behave, and the nudge amount.
fn editing(app: &mut FigApp, ui: &mut Ui, prefs: &Prefs) {
    toggles(
        app,
        ui,
        &[
            (tr("Keep tool selected after use"), prefs.keep_tool, "pref.keepTool"),
            (tr("Highlight layers on hover"), prefs.highlight_on_hover, "pref.highlightHover"),
            (tr("Rename duplicated layers"), prefs.rename_duplicates, "pref.renameDuplicates"),
            (tr("Show dimensions on objects"), prefs.show_dimensions, "pref.showDimensions"),
            (tr("Use number keys for opacity"), prefs.number_keys_opacity, "pref.numberKeysOpacity"),
            (tr("Scroll wheel zoom"), prefs.scroll_wheel_zoom, "pref.scrollWheelZoom"),
            (tr("Invert zoom direction"), prefs.invert_zoom, "pref.invertZoom"),
            (tr("Scroll wheel changes number fields"), prefs.wheel_steps_fields, "pref.wheelStepsFields"),
        ],
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(tr("Nudge amount"));
        let mut small = prefs.nudge_small;
        let mut big = prefs.nudge_big;
        let a = ui.add(egui::DragValue::new(&mut small).range(0.1..=100.0));
        let b = ui.add(egui::DragValue::new(&mut big).range(1.0..=1000.0));
        if a.changed() || b.changed() {
            app.run("pref.nudge", json!({"small": small, "big": big}));
        }
    });
}

/// Appearance: theme, size, motion, and the grids behind the canvas.
fn appearance(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    ui.horizontal(|ui| {
        ui.label(tr("Theme"));
        for (l, c) in [
            (crate::i18n::tr_noop("Light"), "view.themeLight"),
            (crate::i18n::tr_noop("Dark"), "view.themeDark"),
            (crate::i18n::tr_noop("System"), "view.themeSystem"),
        ] {
            if ui.selectable_label(app.session.prefs.theme.eq_ignore_ascii_case(l), tr(l)).clicked() {
                app.run(c, json!({}));
            }
        }
    });
    ui.add_space(8.0);
    interface_size(app, ui, prefs.ui_scale);
    ui.add_space(8.0);
    toggles(
        app,
        ui,
        &[
            (tr("Show dot grid"), prefs.canvas_dots, "pref.canvasDots"),
            (tr("Light dots near the pointer"), prefs.dot_highlight, "pref.dotHighlight"),
            (tr("Reduce motion"), prefs.reduce_motion, "pref.reduceMotion"),
        ],
    );
    if app.services.reduce_motion() {
        crate::widgets::label(ui, tr("Your system asks for reduced motion: animations stay off."), t.text_secondary);
    }
    ui.add_space(8.0);
    crate::board_bar::grid_settings(app, ui);
}

/// Sharing: the server files are shared through, and the account on it.
fn sharing(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    // Where the app registers itself as the opener of invite links (Windows).
    if let Some(on) = app.session.invite_links_on() {
        if crate::widgets::checkbox(ui, on, tr("Open invite links in Reißbrett")) {
            app.run("collab.registerLinks", json!({"on": !on}));
        }
        crate::widgets::label(ui, tr("figcraft:// links from a browser, chat or email open this app and join the session."), t.text_secondary);
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        ui.label(tr("Server for online sharing"));
        // Where Share ▸ Online keeps files and join codes are asked; no key here
        // (preferences are saved as text).
        let name = tr("Server for online sharing");
        if let Some(url) = crate::widgets::text_field_named(ui, egui::Id::unique("pref_publish_server"), &prefs.publish_server, 220.0, name) {
            app.run("pref.publishServer", json!({"url": url}));
        }
        let usual = prefs.publish_server == reissbrett_engine::live::DEFAULT_SERVER;
        if crate::widgets::button(ui, tr("Reset"), false, !usual).on_hover_text(tr("Back to the Reißbrett server")).clicked() {
            app.run("pref.publishServer", json!({}));
        }
    });
    if prefs.publish_server.is_empty() {
        crate::widgets::label(ui, tr("Online sharing is off: files are shared on the local network only."), t.text_secondary);
    }
    // The browser build has no refresh token to keep and no browser to open.
    if !cfg!(target_arch = "wasm32") {
        ui.add_space(8.0);
        crate::server_account::section(app, ui);
    }
}

/// AI agents: how they show on the canvas.
fn agents(app: &mut FigApp, ui: &mut Ui) {
    // The cursors that glide to where an AI agent or another person changes the file.
    let kept = app.session.prefs.view.get("view.agentCursors").copied().unwrap_or(true);
    let cursors = reissbrett_engine::cmd::view::checked(&app.session, "view.agentCursors").unwrap_or(kept);
    if crate::widgets::checkbox(ui, cursors, tr("Show agent cursors")) {
        if app.session.ds().is_ok() {
            app.run("view.agentCursors", json!({}));
        } else {
            // No file open: the preference alone changes, for the files opened later.
            app.session.prefs.view.insert("view.agentCursors".into(), !cursors);
            app.session.prefs_unsaved = true;
        }
    }
    let preview = app.session.prefs.agent_preview;
    toggles(app, ui, &[(tr("Preview agent changes"), preview, "pref.agentPreview")]);
    ui.add_enabled_ui(preview, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Longest build-up per screen"));
            let mut seconds = app.session.prefs.agent_preview_seconds;
            let (lo, hi) = (reissbrett_engine::MIN_AGENT_PREVIEW_SECONDS, reissbrett_engine::MAX_AGENT_PREVIEW_SECONDS);
            let r = ui.add(egui::DragValue::new(&mut seconds).range(lo..=hi).suffix(" s"));
            if r.changed() {
                app.run("pref.agentPreviewSeconds", json!({"seconds": seconds}));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six tabs of the widths the labels have, in a window wide enough and in ones that aren't.
    fn widths() -> Vec<f32> {
        vec![60.0, 56.0, 80.0, 62.0, 70.0, 60.0]
    }

    #[test]
    fn every_tab_shows_when_they_fit() {
        assert_eq!(visible_tabs(&widths(), 0, 1000.0), vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_narrow_window_keeps_the_tab_in_front_and_what_fits() {
        let w = widths();
        for avail in [120.0, 200.0, 260.0, 330.0] {
            for active in 0..w.len() {
                let shown = visible_tabs(&w, active, avail);
                assert!(shown.contains(&active), "{avail}: the tab in front shows ({shown:?})");
                assert!(shown.len() < w.len(), "{avail}: some tabs are left to the menu");
                let span = shown.iter().map(|&i| w[i]).sum::<f32>() + GAP * (shown.len() - 1) as f32;
                assert!(span + GAP + MORE_W <= avail || shown == vec![active], "{avail}: {shown:?} fit beside the menu button");
                assert!(shown.windows(2).all(|p| p[0] < p[1]), "{shown:?} keep their order");
            }
        }
    }
}
