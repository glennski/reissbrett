//! Dialogs: About, Preferences, keyboard shortcuts, find & replace, rename layers, variables,
//! export.

use std::path::Path;

use egui::{Align2, Context, CornerRadius, RichText, Sense, Stroke, vec2};
use reissbrett_color::ColorProfile;
use reissbrett_doc::{ExportFormat, ExportSetting, ExportSize, NodeId};
use reissbrett_engine::cmd::file::{export_jobs, exportable_layers};
use serde_json::{Value, json};

use crate::FigApp;
use crate::export_panel::{export_files, export_layers, save_one, suggested_name};
use crate::i18n::{tr, trf, trn};
use crate::theme::{Tokens, regular, semibold};

mod batch_rename;
mod color_profile;
mod context_copy;
mod export;
mod html_export;
mod menu_input;
mod preferences;

pub use batch_rename::BatchRenameUi;
use batch_rename::batch_rename_dialog;
#[cfg(test)]
pub(crate) use batch_rename::batch_rename_params;
pub(crate) use batch_rename::open_batch_rename;
use color_profile::color_profile_dialog;
use context_copy::copy_dialog;
use export::export_dialog;
pub(crate) use export::{fig_exported, file_saved};
use html_export::html_export_dialog;
pub use menu_input::MenuInput;
use menu_input::menu_input_dialog;
pub use preferences::PrefsTab;
pub mod branch_ui;
pub mod check_designs;
pub mod credits;
pub mod file_conflict;
pub mod fonts;
pub mod import_report;
pub mod missing_fonts;
pub mod plugins_ui;
pub mod sampled_color;
pub mod updates_ui;
pub mod variables_panel;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where a report goes.
const ISSUES: &str = "https://github.com/storytold/figcraft/issues";

/// What the desktop app says when its window couldn't open with `error` (no frame was drawn: the
/// language is the one [`crate::i18n::set`] picked from the preferences). `backend_set`: `WGPU_BACKEND`
/// named the graphics API, so the hint is to unset it rather than to try another one. `tried`: the
/// graphics APIs the app already started again with, so naming another one wouldn't help.
pub fn window_failed(error: &str, backend_set: bool, tried: Option<&str>) -> String {
    let hint = if let Some(apis) = tried {
        trf(
            "Reißbrett tried {apis}, then again with lower requirements on the power-saving GPU. Updating the graphics driver often helps.",
            &[("apis", &apis)],
        )
    } else if backend_set {
        tr("WGPU_BACKEND is set and names the graphics API to use; unsetting it lets Reißbrett choose.").to_string()
    } else if cfg!(windows) {
        // Direct3D 12 and OpenGL are both offered, but wgpu keeps the Direct3D 12 adapter it picked
        // even when its device then fails, so naming OpenGL alone can still help.
        format!(
            "{}

set WGPU_BACKEND=gl
reissbrett.exe",
            tr("Updating the graphics driver often helps. To use OpenGL only, start Reißbrett from a Command Prompt with:")
        )
    } else {
        tr("Updating the graphics driver often helps. WGPU_BACKEND (vulkan, gl, metal) names another graphics API to try.").to_string()
    };
    format!(
        "{}

{hint}

{}",
        trf("Reißbrett couldn't open its window: {error}", &[("error", &error)]),
        trf("If it keeps happening, please report it at {link} with this message.", &[("link", &ISSUES)])
    )
}

/// A dialog window, centred.
pub(crate) fn window<'a>(title: &'a str, ctx: &Context) -> egui::Window<'a> {
    floating(title, ctx).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
}

/// A dialog window whose top edge stays where it is, `offset` below the top of the screen and
/// from the centre: a window centred in both directions moves up and down whenever its content
/// changes height (a tab, a row, a prompt), and the controls a click was aimed at move away.
pub(crate) fn top_window<'a>(title: &'a str, ctx: &Context, offset: egui::Vec2) -> egui::Window<'a> {
    floating(title, ctx).anchor(Align2::CENTER_TOP, offset)
}

/// Where the Fonts window and the Missing fonts window sit: side by side, the Missing fonts window
/// (480 pt wide with its margins) left of the centre and the Fonts window (560 pt) right of it,
/// with a gap between, so that when both are open neither covers the other's title. On a screen
/// too narrow for both they overlap; the Fonts window then starts 72 pt lower, below the other's
/// title.
pub(crate) const FONTS_AT: egui::Vec2 = vec2(290.0, 120.0);
pub(crate) const MISSING_FONTS_AT: egui::Vec2 = vec2(-250.0, 48.0);

/// When the keyboard moves into one of `windows` (Tab, Shift+Tab, a command that asks for it), that
/// window comes to the front: a control with the keyboard behind another window is hidden and
/// Enter on it opens a popup nobody sees. Only a move raises it, so a click on the window in
/// front is not undone while the keyboard stays in the one behind.
pub(crate) fn raise_window_with_keyboard(ctx: &Context, windows: &[egui::Id]) {
    let key = egui::Id::unique("raise_window_with_keyboard");
    let now = ctx.memory(|m| m.focused());
    let before = ctx.data_mut(|d| d.get_temp::<Option<egui::Id>>(key).unwrap_or_default());
    if now == before {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, now));
    let layer = now.and_then(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.layer_id)));
    if let Some(layer) = layer.filter(|l| l.order == egui::Order::Middle && windows.contains(&l.id)) {
        ctx.move_to_top(layer);
    }
}

/// A window styled like the dialogs that the user can move: the dialog material (95 % of the panel
/// colour; egui cannot blur what is behind it), R20 and 24 pt of outer space.
pub(crate) fn floating<'a>(title: &'a str, ctx: &Context) -> egui::Window<'a> {
    let t = Tokens::get(ctx);
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .frame(egui::Frame::window(&ctx.global_style()).fill(t.glass_dialog).inner_margin(egui::Margin::same(24)))
}

/// The height of a dialog's header row.
const HEADER_H: f32 = 48.0;
/// The space a dialog keeps left, right and below its content.
const DIALOG_PAD: i8 = 24;

/// A dialog's header, drawn in `row`: the title on the left (12 pt, semibold), a round close
/// button on the right, no rule under it. True when the close button was pressed. The close
/// button is named "Close {title}".
fn header(ui: &mut egui::Ui, row: egui::Rect, title: &str) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.painter().text(egui::pos2(row.min.x + f32::from(DIALOG_PAD), row.center().y), Align2::LEFT_CENTER, title, semibold(12.0), t.text);
    let close = egui::Rect::from_center_size(egui::pos2(row.max.x - 32.0, row.center().y), vec2(32.0, 32.0));
    close_circle(ui, close, title)
}

/// The round close button of a dialog or popover header in `rect` (32 pt): named "Close {title}".
/// True when pressed.
pub(crate) fn close_circle(ui: &mut egui::Ui, rect: egui::Rect, title: &str) -> bool {
    let t = Tokens::get(ui.ctx());
    let resp = ui.interact(rect, ui.scope_id().with(("dialog_close", title)), Sense::click());
    crate::a11y::named_button(&resp, &trf("Close {name}", &[("name", &title)]));
    ui.painter().circle_filled(rect.center(), 16.0, t.field);
    crate::anim::wash(ui, &resp, rect, CornerRadius::same(16), t.hover);
    crate::icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(rect), crate::icons::Icon::Close, t.icon);
    resp.on_hover_text(tr("Close")).clicked()
}

/// A window shown as a dialog: the shared header (see [`header`]) instead of egui's title bar,
/// content inset 24 on the left, right and below. `open` goes false when the header's close
/// button is pressed (Escape is handled by [`keys`], for the dialogs it lists).
pub(crate) trait DialogExt<'a> {
    fn show_dialog<R>(
        self,
        ctx: &Context,
        title: &str,
        open: &mut bool,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>>;
}

impl DialogExt<'_> for egui::Window<'_> {
    fn show_dialog<R>(
        self,
        ctx: &Context,
        title: &str,
        open: &mut bool,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>> {
        let t = Tokens::get(ctx);
        let style = ctx.global_style();
        // The glass is painted by the content (over the blurred canvas), so the frame has none.
        let frame = egui::Frame::window(&style).fill(egui::Color32::TRANSPARENT).inner_margin(egui::Margin::ZERO);
        let radius = style.visuals.window_corner_radius.nw;
        let mut close = false;
        let shown = self.title_bar(false).frame(frame).show(ctx, |ui| {
            let glass = ui.painter().add(egui::Shape::Noop);
            // The header is drawn once the content has said how wide the dialog is.
            let top = ui.cursor().min;
            let title_w = ui.painter().layout_no_wrap(title.to_string(), semibold(12.0), t.text).size().x;
            ui.set_min_width(title_w + 2.0 * f32::from(DIALOG_PAD) + 64.0);
            ui.add_space(HEADER_H);
            let out =
                egui::Frame::NONE.inner_margin(egui::Margin { left: DIALOG_PAD, right: DIALOG_PAD, top: 0, bottom: DIALOG_PAD }).show(ui, add).inner;
            let row = egui::Rect::from_min_max(top, egui::pos2(ui.min_rect().max.x, top.y + HEADER_H));
            let surface = ui.min_rect();
            let painter = ui.painter().clone();
            let mut shapes: Vec<egui::Shape> = crate::canvas::published_frost_shape(ui.ctx(), surface, radius).into_iter().collect();
            shapes.push(egui::Shape::rect_filled(surface, CornerRadius::same(radius), t.glass_dialog));
            // The frame's own outline lies under the glass, so it is drawn again over it.
            shapes.push(egui::Shape::rect_stroke(surface, CornerRadius::same(radius), style.visuals.window_stroke, egui::StrokeKind::Inside));
            painter.set(glass, egui::Shape::Vec(shapes));
            close = header(ui, row, title);
            out
        });
        if close {
            *open = false;
        }
        shown
    }
}

/// A box of its own inside a dialog (a prompt, a confirmation, one family's details): the field
/// colour and the control radius, as wide as the room. Returns what `add` returns.
pub(crate) fn inset_box<R>(ui: &mut egui::Ui, t: &Tokens, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(t.field)
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The About window's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AboutTab {
    #[default]
    About,
    Contributors,
    Models,
}

impl AboutTab {
    pub const ALL: [AboutTab; 3] = [AboutTab::About, AboutTab::Contributors, AboutTab::Models];

    pub fn label(self) -> &'static str {
        match self {
            AboutTab::About => tr("About"),
            AboutTab::Contributors => tr("Contributors"),
            AboutTab::Models => tr("Models"),
        }
    }
}

/// The About window's width, the same on every tab (the Contributors table needs the room).
pub const ABOUT_WIDTH: f32 = 660.0;

/// The About window's tab row, drawn like the Design / Prototype tabs of the right panel.
/// A row of tabs (the About window's, the shortcuts panel's): the current one highlighted.
///
/// Tabs are as tall as a control; a row too long for the window wraps to a second line, so none
/// is out of reach. The current tab has a bar under its label, besides its colour.
pub(crate) fn tab_strip<T: Copy + PartialEq>(ui: &mut egui::Ui, t: &Tokens, tabs: &[T], label: fn(T) -> &'static str, current: &mut T) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for &tab in tabs {
            let label = label(tab);
            let active = *current == tab;
            let galley = ui.painter().layout_no_wrap(label.into(), semibold(11.0), if active { t.text } else { t.text_secondary });
            let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, crate::widgets::FIELD_H), Sense::click());
            crate::a11y::tab(&resp, label, active);
            crate::anim::wash_on(ui, &resp, active, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
            if active {
                let bar = egui::Rect::from_min_max(egui::pos2(r.min.x + 8.0, r.max.y - 3.0), egui::pos2(r.max.x - 8.0, r.max.y - 1.0));
                ui.painter().rect_filled(bar, CornerRadius::same(1), t.accent_text);
            }
            crate::a11y::ring_around(ui, r, &resp);
            ui.painter().galley(egui::pos2(r.min.x + 8.0, r.center().y - galley.size().y / 2.0 - 1.0), galley, t.text);
            if resp.clicked() {
                *current = tab;
            }
        }
    });
}

/// About ▸ About: the logo, version, blurb and links.
fn about_body(ui: &mut egui::Ui, t: &Tokens) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        crate::theme::paint_app_icon(ui, r);
        ui.vertical(|ui| {
            let (wordmark, _) = ui.allocate_exact_size(vec2(130.0, 23.0), Sense::hover());
            crate::theme::paint_wordmark(ui.painter(), egui::pos2(wordmark.min.x, wordmark.center().y), 18.0, t);
            let version = crate::channel::version();
            ui.label(RichText::new(trf("Version {version}", &[("version", &version)])).color(t.text_secondary));
            // Which channel this is, and where to report a problem with it: a Nightly is not the
            // stable app, and its reports need the commit it was built from.
            if crate::channel::is_nightly() {
                let build = crate::channel::describe();
                ui.label(RichText::new(build).color(t.text_secondary).font(regular(11.0)));
                ui.hyperlink_to("Report a problem", "https://github.com/storytold/figcraft/issues/new/choose");
            }
        });
    });
    ui.add_space(12.0);
    ui.label(tr(
        "Interface design and prototyping. A free, open-source, clean-room design tool written from scratch in Rust, part of the ArtCraft Crafting Apps.",
    ));
    ui.add_space(8.0);
    ui.hyperlink_to("getartcraft.com/apps/reissbrett", "https://getartcraft.com/apps/reissbrett");
    ui.hyperlink_to(tr("Join us on Discord"), "https://discord.gg/artcraft");
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr("Dual-licensed MIT OR Apache-2.0. Made by the ArtCraft team and community.")).color(t.text_secondary).font(regular(11.0)),
    );
}

/// Escape closes the topmost simple dialog (one without menus of its own), before the canvas's
/// shortcuts see it (it doesn't deselect), like a system dialog: from one of its fields too. A menu
/// open over the dialog (Preferences ▸ Interface size) takes the first Escape and closes alone.
pub fn keys(app: &mut FigApp, ctx: &Context) {
    crate::variables_panel::clipboard_keys(app, ctx);
    // The context editor is an egui modal, which closes on Escape itself.
    if !app.ui.fig_import_retries.is_empty() || egui::Popup::is_any_open(ctx) || app.ui.context.popup_open() {
        return;
    }
    if !open(&app.ui) || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        return;
    }
    // The Fonts and Missing fonts windows may both be open: Escape closes the one in front.
    if app.ui.fonts.is_some() && app.ui.missing_fonts.is_some() && fonts_in_front(ctx) {
        app.ui.fonts = None;
        return;
    }
    let u = &mut app.ui;
    if u.menu_input.take().is_some()
        || u.color_profile.take().is_some()
        || u.find.take().is_some()
        || u.batch_rename.take().is_some()
        || u.import_report.take().is_some()
        || u.missing_fonts.take().is_some()
        || u.context.copy.take().is_some()
        || u.file_conflict.take().is_some()
        || u.shortcuts_import.take().is_some()
        || u.plugins_manage.confirm.take().is_some()
        || u.plugin_form.take().is_some()
    {
        return;
    }
    if u.fonts.take().is_some() {
        return;
    }
    if matches!(u.close_tab, Some(crate::windows::TabClose::Ask(_))) {
        u.close_tab = None;
        return;
    }
    for flag in [
        &mut u.confirm_close,
        &mut u.export_preview,
        &mut u.html_export,
        &mut u.shortcuts_panel,
        &mut u.preferences,
        &mut u.about,
        &mut u.plugins_window,
    ] {
        if std::mem::take(flag) {
            return;
        }
    }
}

/// Whether the Fonts window is drawn over the Missing fonts window (the last one shown or
/// raised is on top).
fn fonts_in_front(ctx: &Context) -> bool {
    let (fonts, missing) = (fonts::window_id(), missing_fonts::window_id());
    let order: Vec<egui::Id> = ctx.memory(|m| m.layer_ids().map(|l| l.id).filter(|id| *id == fonts || *id == missing).collect());
    order.last() == Some(&fonts)
}

/// Whether one of the dialogs Escape closes ([`keys`]) is open.
pub(crate) fn open(u: &crate::UiState) -> bool {
    u.fonts.is_some()
        || u.color_profile.is_some()
        || u.menu_input.is_some()
        || u.find.is_some()
        || u.batch_rename.is_some()
        || u.import_report.is_some()
        || !u.fig_import_retries.is_empty()
        || u.missing_fonts.is_some()
        || u.context.copy.is_some()
        || u.context.popup_open()
        || u.file_conflict.is_some()
        || u.shortcuts_import.is_some()
        || u.plugins_manage.confirm.is_some()
        || u.plugin_form.is_some()
        || u.plugins_window
        || u.confirm_close
        || matches!(u.close_tab, Some(crate::windows::TabClose::Ask(_)))
        || u.export_preview
        || u.html_export
        || u.shortcuts_panel
        || u.preferences
        || u.about
}

/// Draw the app's dialogs and cards: pending opens/imports/missing fonts, About,
/// Preferences, shortcuts, find/replace, batch rename, menu input, variables, dev compare,
/// branch, export preview, colour profile, plugin, live join/publish, online dialogs and
/// close confirmation.
pub fn show(app: &mut FigApp, ctx: &Context) {
    // Dropped files waiting to open: their card, then (once it has shown) the files.
    crate::pending_open::pending_opens(app, ctx);
    crate::import_report::show(app, ctx);
    crate::missing_fonts::show(app, ctx);
    crate::dialogs::fonts::show(app, ctx);
    raise_window_with_keyboard(ctx, &[crate::missing_fonts::window_id(), crate::dialogs::fonts::window_id()]);
    crate::sampled_color::show(app, ctx);
    let t = Tokens::get(ctx);
    if app.ui.about {
        let mut open = true;
        let id = egui::Id::unique("about_window");
        // Never wider than the screen leaves room for (the dialog's margins and a gap at each side).
        let width = ABOUT_WIDTH.min((ctx.content_rect().width() - 96.0).max(320.0));
        window(tr("About Reißbrett"), ctx).id(id).show_dialog(ctx, tr("About Reißbrett"), &mut open, |ui| {
            ui.set_width(width);
            tab_strip(ui, &t, &AboutTab::ALL, AboutTab::label, &mut app.ui.about_tab);
            ui.add_space(12.0);
            match app.ui.about_tab {
                AboutTab::About => about_body(ui, &t),
                AboutTab::Contributors => crate::credits::contributors_ui(ui),
                AboutTab::Models => crate::credits::models_ui(ui),
            }
        });
        if !open {
            app.ui.about = false;
        }
    }
    preferences::show(app, ctx);
    crate::context_panel::popup(app, ctx);
    crate::shortcuts_panel::show(app, ctx);
    if let Some((mut find, mut replace)) = app.ui.find.clone() {
        let mut open = true;
        let mut action = None;
        let id = egui::Id::unique("Find and replace");
        floating(tr("Find and replace"), ctx).id(id).anchor(Align2::LEFT_TOP, vec2(260.0, 120.0)).show_dialog(
            ctx,
            tr("Find and replace"),
            &mut open,
            |ui| {
                ui.set_width(300.0);
                let r = crate::widgets::text_input(ui, egui::Id::unique("find_text"), &mut find, 300.0, tr("Find"));
                crate::a11y::text(&r, tr("Find"), &find);
                crate::widgets::select_all_on_focus(ui, &r, &find);
                ui.add_space(6.0);
                let r = crate::widgets::text_input(ui, egui::Id::unique("find_replace_text"), &mut replace, 300.0, tr("Replace with"));
                crate::a11y::text(&r, tr("Replace with"), &replace);
                crate::widgets::select_all_on_focus(ui, &r, &replace);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if crate::widgets::button(ui, tr("Find"), false, true).clicked() {
                        action = Some(false);
                    }
                    if crate::widgets::button(ui, tr("Replace all"), true, true).clicked() {
                        action = Some(true);
                    }
                });
            },
        );
        if let Some(rep) = action
            && !find.is_empty()
        {
            let r = if rep {
                app.run("edit.findReplace", json!({"find": find, "replace": replace, "layerNames": false}))
            } else {
                app.run("edit.findReplace", json!({"find": find, "layerNames": true}))
            };
            if let Some(v) = r {
                let n = v["matches"].as_array().map(|a| a.len()).unwrap_or(0);
                app.toast(trn("{n} matches", n, &[]));
            }
        }
        app.ui.find = if open { Some((find, replace)) } else { None };
    }
    batch_rename_dialog(app, ctx);
    menu_input_dialog(app, ctx);
    crate::variables_panel::show(app, ctx);
    crate::check_designs::show(app, ctx);
    crate::dev_compare::show(app, ctx);
    crate::branch_ui::show(app, ctx);
    crate::file_conflict::show(app, ctx);
    if app.ui.export_preview {
        export_dialog(app, ctx);
    }
    if app.ui.html_export {
        html_export_dialog(app, ctx);
    }
    copy_dialog(app, ctx);
    color_profile_dialog(app, ctx);
    crate::plugins_ui::show(app, ctx);
    crate::live::share_account::dialog(app, ctx);
    crate::live::join_dialog(app, ctx);
    crate::live::publish_dialog(app, ctx);
    crate::online::dialogs(app, ctx);
    crate::home::account::dialogs(app, ctx);
    crate::windows::confirm_close(app, ctx);
    crate::windows::confirm_close_tab(app, ctx);
    crate::import_report::show_retry(app, ctx);
}

/// Preferences ▸ Interface size: a size relative to the system's display scale (100 % is the
/// system's own), as a drop-down that takes effect at once. The browser has its own zoom, so there
/// the row only says so.
fn interface_size(app: &mut FigApp, ui: &mut egui::Ui, chosen: f64) {
    let t = Tokens::get(ui.ctx());
    if cfg!(target_arch = "wasm32") {
        ui.label(tr("Interface size"));
        crate::widgets::label(ui, tr("Use your browser's zoom to change the interface size."), t.text_secondary);
        return;
    }
    let percent = |size: f64| trf("{percent}%", &[("percent", &crate::ui_scale::percent(size as f32))]);
    let shown = percent(chosen);
    ui.horizontal(|ui| {
        ui.label(tr("Interface size"));
        let resp = crate::widgets::dropdown(ui, &shown, 120.0, None);
        crate::a11y::combo(&resp, tr("Interface size"), &shown, crate::a11y::menu_open(&resp));
        crate::right::menu_popup(&resp).show(|ui| {
            let focused = ui.memory(|memory| memory.focused());
            let step = ui.input(|input| {
                if input.key_pressed(egui::Key::ArrowDown) || (input.key_pressed(egui::Key::Tab) && !input.modifiers.shift) {
                    1
                } else if input.key_pressed(egui::Key::ArrowUp) || (input.key_pressed(egui::Key::Tab) && input.modifiers.shift) {
                    -1
                } else {
                    0
                }
            });
            let mut rows = Vec::with_capacity(crate::ui_scale::SIZES.len());
            for size in crate::ui_scale::SIZES {
                let label = percent(size);
                let selected = (chosen - size).abs() < 1e-6;
                let row = crate::right::menu_row(ui, &format!("{}{label}", if selected { "✓ " } else { "    " }), "", 0.0, |_, _, _| {});
                crate::a11y::menu_item(&row, &label, "", Some(selected));
                if row.has_focus() {
                    ui.memory_mut(|memory| memory.set_focus_lock_filter(row.id, egui::EventFilter { tab: true, ..Default::default() }));
                }
                rows.push(row.id);
                if row.clicked() {
                    app.run("pref.uiScale", json!({"scale": size}));
                    ui.close();
                }
            }
            // Spatial focus can jump to a control behind the popup when the menu overlaps the
            // Preferences window. Once an item is focused, walk the menu's own rows instead.
            if step != 0
                && let Some(index) = rows.iter().position(|id| Some(*id) == focused)
            {
                let next = index.saturating_add_signed(step).min(rows.len() - 1);
                ui.memory_mut(|memory| {
                    memory.request_focus(rows[next]);
                    memory.move_focus(egui::FocusDirection::None);
                });
            }
        });
    });
    crate::widgets::label(
        ui,
        tr("Relative to your system's display scaling (100% is the system's own size). Document zoom is separate."),
        t.text_secondary,
    );
    // Said in words, not only by the menu's value: the window is too small for the size chosen.
    if app.ui.ui_scale.limited {
        let note = trf(
            "The window is too small for {size}%, so the interface is drawn at {drawn}%. Make the window larger to use {size}%.",
            &[("size", &crate::ui_scale::percent(chosen as f32)), ("drawn", &crate::ui_scale::percent(app.ui.ui_scale.zoom))],
        );
        crate::widgets::label(ui, &note, t.text_secondary);
    }
}
