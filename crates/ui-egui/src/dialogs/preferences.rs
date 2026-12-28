//! The Preferences window (RSB-65): one size whatever its category holds. A fixed header, the
//! categories on the left (in a narrow window: in a menu in the header), and the category in front
//! scrolling on its own. A short category leaves room free; the window never follows its content.
//!
//! It is modal like the other dialogs (RSB-38): the window behind it is dimmed and takes nothing.

use egui::{Context, CornerRadius, Id, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use reissbrett_engine::Prefs;
use serde_json::json;

use super::{backdrop, close_circle, keep_modal, window};
use crate::FigApp;
use crate::a11y;
use crate::i18n::{self, tr, trf};
use crate::icons::{self, Icon};
use crate::surface::Material;
use crate::theme::{RADIUS_CONTROL, Tokens, regular, semibold};
use crate::widgets;

/// The categories of the Preferences window, in the order of its navigation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrefsTab {
    #[default]
    General,
    Editing,
    Appearance,
    Sharing,
    Privacy,
    Agents,
}

impl PrefsTab {
    pub const ALL: [PrefsTab; 6] =
        [PrefsTab::General, PrefsTab::Editing, PrefsTab::Appearance, PrefsTab::Sharing, PrefsTab::Privacy, PrefsTab::Agents];

    pub fn label(self) -> &'static str {
        match self {
            PrefsTab::General => tr("General"),
            PrefsTab::Editing => tr("Editing"),
            PrefsTab::Appearance => tr("Appearance"),
            PrefsTab::Sharing => tr("Sharing"),
            PrefsTab::Privacy => tr("Privacy"),
            PrefsTab::Agents => tr("AI agents"),
        }
    }

    /// The heading of the category's page, and the line under it.
    fn heading(self) -> (&'static str, &'static str) {
        match self {
            PrefsTab::General => (tr("Your workspace"), tr("Saving, starting, your name and the language.")),
            PrefsTab::Editing => (tr("Tools and input"), tr("Set up behaviour and input the way you like to work.")),
            PrefsTab::Appearance => (tr("Calm, clear, your style"), tr("Adjust appearance, grids and motion.")),
            PrefsTab::Sharing => (tr("Working together"), tr("Manage the server and connection for online files.")),
            PrefsTab::Privacy => (
                tr("Privacy"),
                tr(
                    "Reißbrett has no telemetry and contacts no server until you ask it to. These are all the places it can reach, and what you can switch off.",
                ),
            ),
            PrefsTab::Agents => (tr("AI agents at work"), tr("How connected agents show while they change your file.")),
        }
    }
}

/// The window at its largest, and the size a small screen still gives it when it can (points).
const MAX_SIZE: Vec2 = vec2(984.0, 760.0);
const COMPACT_SIZE: Vec2 = vec2(420.0, 600.0);
/// The room kept around the window, and the least kept on a screen smaller than [`COMPACT_SIZE`].
const MARGIN: f32 = 40.0;
const EDGE: f32 = 8.0;
/// Narrower than this, the categories are a menu in the header instead of a column.
const NARROW: f32 = 640.0;
const HEADER_H: f32 = 64.0;
const NAV_W: f32 = 224.0;
const CATEGORY_H: f32 = 36.0;
/// A control beside its label; in a page narrower than [`STACKED`] it goes under it.
const CONTROL_W: f32 = 208.0;
const STACKED: f32 = 420.0;
const PAGE_W: f32 = 760.0;

/// The window's size on a screen of `screen` points: only the screen decides it.
pub(crate) fn dialog_size(screen: Vec2) -> Vec2 {
    let side = |screen: f32, max: f32, compact: f32| max.min((screen - 2.0 * MARGIN).max(compact.min(screen - 2.0 * EDGE))).max(0.0);
    vec2(side(screen.x, MAX_SIZE.x, COMPACT_SIZE.x), side(screen.y, MAX_SIZE.y, COMPACT_SIZE.y))
}

/// Set when a category was picked: its heading takes the keyboard once it is drawn.
fn focus_heading_id() -> Id {
    Id::unique("preferences_focus_heading")
}

/// Show the category the person picked: its page, with the keyboard on its heading.
fn open_category(app: &mut FigApp, ctx: &Context, tab: PrefsTab) {
    app.ui.preferences_tab = tab;
    ctx.data_mut(|d| d.insert_temp(focus_heading_id(), true));
}

/// Draw the window when it is open: [`FigApp::ui`]'s `preferences`.
pub(super) fn show(app: &mut FigApp, ctx: &Context) {
    if !app.ui.preferences {
        return;
    }
    let t = Tokens::get(ctx);
    let title = tr("Preferences");
    let size = dialog_size(ctx.content_rect().size());
    let style = ctx.global_style();
    let radius = style.visuals.window_corner_radius.nw;
    // The glass and its edge are painted by the content, over the blurred canvas.
    let frame = egui::Frame::window(&style).fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE).inner_margin(egui::Margin::ZERO);
    let mut open = true;
    let popup = egui::Popup::is_any_open(ctx);
    let shown = window(title, ctx).title_bar(false).frame(frame).show(ctx, |ui| {
        backdrop(ui);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let surface = crate::surface::fill(ui.ctx(), rect, radius, Material::Dialog);
        ui.painter().add(surface);
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), style.visuals.window_stroke, StrokeKind::Inside);
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(rect));
        ui.shrink_clip_rect(rect);
        let narrow = rect.width() < NARROW;
        header(app, ui, &t, title, rect, narrow, &mut open);
        let mut body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + HEADER_H), rect.max);
        if !narrow {
            let rtl = widgets::rtl(ui);
            let nav = widgets::flip_rect(rtl, body, Rect::from_min_size(body.min, vec2(NAV_W, body.height())));
            categories(app, ui, &t, nav);
            let line = widgets::flip_x(rtl, body, body.min.x + NAV_W + 0.5);
            ui.painter().vline(line, body.y_range(), Stroke::new(1.0, t.edge));
            body = widgets::flip_rect(rtl, body, Rect::from_min_max(pos2(body.min.x + NAV_W + 1.0, body.min.y), body.max));
        }
        page(app, ui, &t, body, narrow);
    });
    if let Some(shown) = shown {
        keep_modal(ctx, shown.response.layer_id, popup, &mut open);
        crate::motion::dialog(&shown.response);
    }
    if !open {
        app.ui.preferences = false;
    }
}

/// The title, the close button and, in a narrow window, the menu of categories.
fn header(app: &mut FigApp, ui: &mut Ui, t: &Tokens, title: &str, window: Rect, narrow: bool, open: &mut bool) {
    let rtl = widgets::rtl(ui);
    let row = Rect::from_min_size(window.min, vec2(window.width(), HEADER_H));
    let pad = if narrow { 16.0 } else { 24.0 };
    let galley = ui.painter().layout_no_wrap(title.to_string(), semibold(18.0), t.text);
    let title_rect = widgets::flip_rect(rtl, row, Rect::from_min_size(pos2(row.min.x + pad, row.center().y - galley.size().y / 2.0), galley.size()));
    ui.painter().galley(title_rect.min, galley, t.text);
    let close = widgets::flip_rect(rtl, row, Rect::from_center_size(pos2(row.max.x - pad - 16.0, row.center().y), vec2(32.0, 32.0)));
    if narrow {
        let start = pad + title_rect.width() + 12.0;
        let room = row.width() - start - pad - 32.0 - 8.0;
        category_menu(app, ui, t, row, start, room);
    }
    if close_circle(ui, close, title) {
        *open = false;
    }
}

/// The narrow window's categories: a button showing the one in front, opening a menu of all.
fn category_menu(app: &mut FigApp, ui: &mut Ui, t: &Tokens, row: Rect, start: f32, room: f32) {
    let current = app.ui.preferences_tab;
    let rtl = widgets::rtl(ui);
    let font = regular(13.0);
    let full = ui.painter().layout_no_wrap(current.label().into(), font.clone(), t.text).size().x;
    let width = (full + 40.0).min(room).max(40.0);
    let rect = widgets::flip_rect(rtl, row, Rect::from_min_size(pos2(row.min.x + start, row.center().y - 16.0), vec2(width, 32.0)));
    let resp = ui.interact(rect, Id::unique("preferences_category"), Sense::click());
    let open = a11y::menu_open(&resp);
    a11y::combo(&resp, tr("Category"), current.label(), open);
    crate::anim::wash_on(ui, &resp, open, rect, CornerRadius::same(RADIUS_CONTROL), t.hover);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(RADIUS_CONTROL), Stroke::new(2.0, t.focus), StrokeKind::Inside);
    }
    let label = widgets::elide_font(ui, current.label(), width - 36.0, font.clone());
    let galley = ui.painter().layout_no_wrap(label, font, t.text);
    let text = widgets::flip_rect(rtl, rect, Rect::from_min_size(pos2(rect.min.x + 12.0, rect.center().y - galley.size().y / 2.0), galley.size()));
    ui.painter().galley(text.min, galley, t.text);
    let chevron = widgets::flip_rect(rtl, rect, Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), vec2(12.0, 12.0)));
    icons::paint(ui.painter(), chevron, Icon::Chevron, t.icon_secondary);
    let mut pick = None;
    crate::right::menu_popup(&resp).show(|ui| {
        for tab in PrefsTab::ALL {
            if crate::right::menu_check(ui, tab == current, tab.label(), "") {
                pick = Some(tab);
                ui.close();
            }
        }
    });
    if let Some(tab) = pick {
        open_category(app, ui.ctx(), tab);
    }
}

/// The column of categories: a vertical list of tabs. The arrow keys step through them (and select),
/// a click or Enter also moves the keyboard on to the page's heading.
fn categories(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let mut area = ui.new_child(UiBuilder::new().max_rect(rect));
    area.shrink_clip_rect(rect);
    let current = app.ui.preferences_tab;
    let rtl = widgets::rtl(ui);
    let tab_id = |i: usize| Id::unique(("preferences_tab", i));
    let mut picked = None;
    let mut stepped = None;
    egui::ScrollArea::vertical().id_salt("preferences_categories").auto_shrink(false).max_height(rect.height()).show(&mut area, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(16.0);
        for (i, tab) in PrefsTab::ALL.into_iter().enumerate() {
            let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), CATEGORY_H), Sense::hover());
            let row = slot.shrink2(vec2(16.0, 0.0));
            let selected = tab == current;
            let resp = ui.interact(row, tab_id(i), Sense::click());
            a11y::tab(&resp, tab.label(), selected);
            if selected {
                ui.painter().rect_filled(row, CornerRadius::same(RADIUS_CONTROL), t.selected_row);
            } else {
                crate::anim::wash(ui, &resp, row, CornerRadius::same(RADIUS_CONTROL), t.hover);
            }
            if resp.gained_focus() {
                resp.scroll_to_me(None);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(row, CornerRadius::same(RADIUS_CONTROL), Stroke::new(2.0, t.focus), StrokeKind::Inside);
                // The arrow keys are the list's, instead of moving the focus to whatever lies beside it.
                let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, filter));
                let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
                let back = if rtl { Key::ArrowRight } else { Key::ArrowLeft };
                let next = ui.input_mut(|input| {
                    let mut next = None;
                    for (key, to) in
                        [(Key::ArrowUp, i.checked_sub(1)), (back, i.checked_sub(1)), (Key::ArrowDown, Some(i + 1)), (forward, Some(i + 1))]
                    {
                        if input.consume_key(Modifiers::NONE, key) {
                            next = to;
                        }
                    }
                    next
                });
                stepped = next.filter(|&n| n < PrefsTab::ALL.len()).or(stepped);
            }
            let galley = ui.painter().layout_no_wrap(tab.label().into(), regular(13.0), t.text);
            let text =
                widgets::flip_rect(rtl, row, Rect::from_min_size(pos2(row.min.x + 12.0, row.center().y - galley.size().y / 2.0), galley.size()));
            ui.painter().galley(text.min, galley, t.text);
            if resp.clicked() {
                picked = Some(tab);
            }
        }
    });
    if let Some(i) = stepped {
        app.ui.preferences_tab = PrefsTab::ALL[i];
        ui.memory_mut(|m| m.request_focus(tab_id(i)));
    }
    if let Some(tab) = picked {
        open_category(app, ui.ctx(), tab);
    }
}

/// The category in front, scrolling in `rect`. Each keeps its own scroll position.
fn page(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect, narrow: bool) {
    let tab = app.ui.preferences_tab;
    let mut area = ui.new_child(UiBuilder::new().max_rect(rect));
    area.shrink_clip_rect(rect);
    egui::ScrollArea::vertical().id_salt(("preferences_scroll", tab as u8)).auto_shrink(false).max_height(rect.height()).show(&mut area, |ui| {
        let pad = if narrow { 16 } else { 24 };
        egui::Frame::NONE.inner_margin(egui::Margin { left: pad, right: pad, top: 16, bottom: 32 }).show(ui, |ui| {
            // Each category's controls have ids of their own: a check box must not fade out of the
            // state another category's box was in.
            ui.push_id(tab as u8, |ui| {
                ui.set_width(ui.available_width().min(PAGE_W));
                page_heading(ui, t, tab);
                let prefs = app.session.prefs.clone();
                match tab {
                    PrefsTab::General => general(app, ui, t, &prefs),
                    PrefsTab::Editing => editing(app, ui, t, &prefs),
                    PrefsTab::Appearance => appearance(app, ui, t, &prefs),
                    PrefsTab::Sharing => sharing(app, ui, t, &prefs),
                    PrefsTab::Privacy => crate::privacy_prefs::section(app, ui),
                    PrefsTab::Agents => agents(app, ui, t),
                }
            });
        });
    });
}

fn page_heading(ui: &mut Ui, t: &Tokens, tab: PrefsTab) {
    let (title, line) = tab.heading();
    let galley = ui.painter().layout(title.to_string(), semibold(24.0), t.text, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    let id = Id::unique(("preferences_heading", tab as u8));
    let wanted = ui.data_mut(|d| d.remove_temp::<bool>(focus_heading_id())).unwrap_or(false);
    // A tab stop only while it has the keyboard: it was given it, Tab does not visit it.
    let sense = if wanted || ui.memory(|m| m.has_focus(id)) { Sense::focusable_noninteractive() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    a11y::heading(&resp, title, 1);
    if wanted {
        resp.request_focus();
        resp.scroll_to_me(Some(egui::Align::Min));
    }
    a11y::own_focus(&resp);
    let at = if widgets::rtl(ui) { pos2(rect.max.x - galley.size().x, rect.min.y) } else { rect.min };
    ui.painter().galley(at, galley, t.text);
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(line).font(regular(12.0)).color(t.text_secondary)).wrap());
}

/// A titled group of settings in a card.
pub(crate) fn group(ui: &mut Ui, t: &Tokens, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(18.0);
    let head = ui.add(egui::Label::new(RichText::new(title).font(semibold(13.0)).color(t.text)).wrap());
    a11y::heading(&head, title, 2);
    ui.add_space(4.0);
    card(ui, t, add);
}

/// The rounded box a group of settings sits in.
pub(crate) fn card(ui: &mut Ui, t: &Tokens, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// A part of a card with its own room around it.
pub(crate) fn padded(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;
        add(ui);
    });
}

fn hint_label(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(regular(12.0)).color(t.text_secondary)).wrap());
}

/// A setting with its control: beside the label and `control_w` wide, or under it in a narrow page.
fn value_row(ui: &mut Ui, t: &Tokens, label: &str, hint: &str, control_w: f32, control: impl FnOnce(&mut Ui)) {
    padded(ui, |ui| {
        let width = ui.available_width();
        let texts = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(label).font(semibold(13.0)).color(t.text)).wrap());
            if !hint.is_empty() {
                hint_label(ui, t, hint);
            }
        };
        if width < STACKED {
            texts(ui);
            ui.horizontal_wrapped(control);
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let text_w = (width - control_w - 16.0).max(80.0);
            let column = ui.allocate_ui_with_layout(vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(text_w);
                texts(ui);
            });
            // The control sits at the card's right edge, centred on its two lines of text. Its width
            // is the one it had last frame.
            let id = Id::unique(("preferences_control_width", label));
            let used = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(control_w);
            ui.add_space(16.0 + (control_w - used).max(0.0));
            ui.spacing_mut().item_spacing.x = 8.0;
            let slot = vec2(used, column.response.rect.height());
            let drawn = ui.allocate_ui_with_layout(slot, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                // A number to drag or type reads as a field.
                ui.visuals_mut().widgets.inactive.weak_bg_fill = t.field;
                control(ui);
            });
            let width = drawn.response.rect.width();
            if (width - used).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(id, width));
                ui.ctx().request_repaint();
            }
        });
    });
}

/// An on/off setting: the label and what it does, the box at the end of the row. The whole row is
/// the check box. True when it was pressed.
fn toggle_row(ui: &mut Ui, t: &Tokens, label: &str, hint: &str, on: bool) -> bool {
    let rtl = widgets::rtl(ui);
    let width = ui.available_width();
    let text_w = (width - 16.0 - 12.0 - 28.0 - 16.0).max(40.0);
    let head = ui.painter().layout(label.to_string(), semibold(13.0), t.text, text_w);
    let sub = ui.painter().layout(hint.to_string(), regular(12.0), t.text_secondary, text_w);
    let text_h = head.size().y + 2.0 + sub.size().y;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, (text_h + 20.0).max(48.0)), Sense::click());
    a11y::checkbox(&resp, label, on);
    resp.ctx.accesskit_node_builder(resp.id, |n| n.set_description(hint));
    crate::anim::wash(ui, &resp, rect.shrink(4.0), CornerRadius::same(12), t.hover);
    if crate::anim::keyboard_focus(ui, &resp) {
        crate::anim::focus_ring(ui.painter(), rect.shrink(4.0), 12, t.focus);
    }
    let place = |size: Vec2, y: f32| widgets::flip_rect(rtl, rect, Rect::from_min_size(pos2(rect.min.x + 16.0, y), size)).min;
    let top = rect.center().y - text_h / 2.0;
    let head_h = head.size().y;
    ui.painter().galley(place(head.size(), top), head, t.text);
    ui.painter().galley(place(sub.size(), top + head_h + 2.0), sub, t.text_secondary);
    let slot = widgets::flip_rect(rtl, rect, Rect::from_center_size(pos2(rect.max.x - 16.0 - 14.0, rect.center().y), vec2(14.0, 14.0)));
    widgets::check_box(ui, resp.id, slot, Some(on));
    resp.clicked()
}

/// On/off settings in a card, each `(label, hint, on, command)`; the commands run once all are
/// drawn.
fn toggles(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rows: &[(&str, &str, bool, &str)]) {
    let mut run = Vec::new();
    for &(label, hint, on, command) in rows {
        if toggle_row(ui, t, label, hint, on) {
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
        group(ui, t, tr("Files and startup"), |ui| {
            toggles(
                app,
                ui,
                t,
                &[
                    (
                        tr("Save files automatically"),
                        tr("Files that are already saved are written again shortly after a change."),
                        prefs.auto_save,
                        "pref.autoSave",
                    ),
                    (tr("Start on the Home screen"), tr("Open Home when Reißbrett starts."), prefs.start_on_home, "pref.startOnHome"),
                ],
            );
        });
    }
    group(ui, t, tr("Personal"), |ui| {
        value_row(ui, t, tr("Your name"), tr("Visible to others in shared files."), CONTROL_W, |ui| {
            crate::live::name_field(app, ui, Id::unique("pref_user_name"), CONTROL_W);
        });
        value_row(ui, t, tr("Language"), tr("The language of the interface."), CONTROL_W, |ui| language(app, ui));
        if let Some(lang) = i18n::current().filter(|l| l.draft) {
            let note = trf("{language}: draft translation, waiting for a native speaker's review.", &[("language", &lang.name)]);
            padded(ui, |ui| hint_label(ui, t, &note));
        }
    });
}

fn language(app: &mut FigApp, ui: &mut Ui) {
    // Each language by its own name; System follows the OS (the browser on the web).
    let langs =
        || [("system", tr("System"))].into_iter().chain(i18n::languages().iter().filter(|l| crate::cjk::can_show(l.code)).map(|l| (l.code, l.name)));
    let on = |code: &str| app.session.prefs.language.eq_ignore_ascii_case(code);
    let selected = langs().find(|(code, _)| on(code)).map_or(tr("System"), |(_, name)| name);
    let resp = widgets::dropdown(ui, selected, CONTROL_W, None);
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
}

/// Editing: how tools and the canvas behave, and the nudge amount.
fn editing(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    group(ui, t, tr("Tools and layers"), |ui| {
        toggles(
            app,
            ui,
            t,
            &[
                (tr("Keep tool selected after use"), tr("Keep working with the same tool after drawing."), prefs.keep_tool, "pref.keepTool"),
                (tr("Highlight layers on hover"), tr("Shows the layer under the pointer."), prefs.highlight_on_hover, "pref.highlightHover"),
                (tr("Rename duplicated layers"), tr("Copies get a name of their own."), prefs.rename_duplicates, "pref.renameDuplicates"),
                (tr("Show dimensions on objects"), tr("Show sizes next to selected objects."), prefs.show_dimensions, "pref.showDimensions"),
                (
                    tr("Use number keys for opacity"),
                    tr("Change the opacity of a selection with 1–9."),
                    prefs.number_keys_opacity,
                    "pref.numberKeysOpacity",
                ),
            ],
        );
    });
    group(ui, t, tr("Navigation and input"), |ui| {
        toggles(
            app,
            ui,
            t,
            &[
                (tr("Scroll wheel zoom"), tr("The mouse wheel zooms instead of scrolling."), prefs.scroll_wheel_zoom, "pref.scrollWheelZoom"),
                (tr("Invert zoom direction"), tr("Reverse the direction of zooming."), prefs.invert_zoom, "pref.invertZoom"),
                (
                    tr("Scroll wheel changes number fields"),
                    tr("Adjust a number field by scrolling over it."),
                    prefs.wheel_steps_fields,
                    "pref.wheelStepsFields",
                ),
            ],
        );
        value_row(ui, t, tr("Nudge amount"), tr("Pixels moved by the arrow keys, without and with Shift."), CONTROL_W, |ui| {
            let mut small = prefs.nudge_small;
            let mut big = prefs.nudge_big;
            let a = ui.add(egui::DragValue::new(&mut small).range(0.1..=100.0));
            let b = ui.add(egui::DragValue::new(&mut big).range(1.0..=1000.0));
            if a.changed() || b.changed() {
                app.run("pref.nudge", json!({"small": small, "big": big}));
            }
        });
    });
}

/// Appearance: theme, size, motion, and the grids behind the canvas.
fn appearance(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    group(ui, t, tr("Interface"), |ui| {
        value_row(ui, t, tr("Theme"), "", CONTROL_W, |ui| {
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
        interface_size(app, ui, t, prefs.ui_scale);
        toggles(
            app,
            ui,
            t,
            &[(tr("Reduce motion"), tr("Shorten small animations and avoid moving transitions."), prefs.reduce_motion, "pref.reduceMotion")],
        );
        if app.services.reduce_motion() {
            padded(ui, |ui| hint_label(ui, t, tr("Your system asks for reduced motion: animations stay off.")));
        }
    });
    group(ui, t, tr("Canvas and board"), |ui| {
        toggles(
            app,
            ui,
            t,
            &[
                (tr("Show dot grid"), tr("Make the background grid visible in the editor."), prefs.canvas_dots, "pref.canvasDots"),
                (tr("Light dots near the pointer"), "", prefs.dot_highlight, "pref.dotHighlight"),
            ],
        );
        padded(ui, |ui| crate::board_bar::grid_settings(app, ui));
    });
}

/// Preferences ▸ Interface size: a size relative to the system's display scale (100 % is the
/// system's own), as a drop-down that takes effect at once. The browser has its own zoom, so there
/// the row only says so.
fn interface_size(app: &mut FigApp, ui: &mut Ui, t: &Tokens, chosen: f64) {
    if cfg!(target_arch = "wasm32") {
        value_row(ui, t, tr("Interface size"), tr("Use your browser's zoom to change the interface size."), 0.0, |_| {});
        return;
    }
    let percent = |size: f64| trf("{percent}%", &[("percent", &crate::ui_scale::percent(size as f32))]);
    let shown = percent(chosen);
    let hint = tr("Relative to your system's display scaling (100% is the system's own size). Document zoom is separate.");
    value_row(ui, t, tr("Interface size"), hint, CONTROL_W, |ui| {
        let resp = widgets::dropdown(ui, &shown, CONTROL_W, None);
        a11y::combo(&resp, tr("Interface size"), &shown, a11y::menu_open(&resp));
        crate::right::menu_popup(&resp).show(|ui| {
            let focused = ui.memory(|memory| memory.focused());
            let step = ui.input(|input| {
                if input.key_pressed(Key::ArrowDown) || (input.key_pressed(Key::Tab) && !input.modifiers.shift) {
                    1
                } else if input.key_pressed(Key::ArrowUp) || (input.key_pressed(Key::Tab) && input.modifiers.shift) {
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
                a11y::menu_item(&row, &label, "", Some(selected));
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
    // Said in words, not only by the menu's value: the window is too small for the size chosen.
    if app.ui.ui_scale.limited {
        let note = trf(
            "The window is too small for {size}%, so the interface is drawn at {drawn}%. Make the window larger to use {size}%.",
            &[("size", &crate::ui_scale::percent(chosen as f32)), ("drawn", &crate::ui_scale::percent(app.ui.ui_scale.zoom))],
        );
        padded(ui, |ui| hint_label(ui, t, &note));
    }
}

/// Sharing: the server files are shared through, and the account on it.
fn sharing(app: &mut FigApp, ui: &mut Ui, t: &Tokens, prefs: &Prefs) {
    group(ui, t, tr("Online sharing"), |ui| {
        // Where the app registers itself as the opener of invite links (Windows).
        if let Some(on) = app.session.invite_links_on()
            && toggle_row(
                ui,
                t,
                tr("Open invite links in Reißbrett"),
                tr("figcraft:// links from a browser, chat or email open this app and join the session."),
                on,
            )
        {
            app.run("collab.registerLinks", json!({"on": !on}));
        }
        // Where Share ▸ Online keeps files and join codes are asked; no key here (preferences are
        // saved as text).
        let name = tr("Server for online sharing");
        value_row(ui, t, name, tr("Used when you share or open an online file."), CONTROL_W + 72.0, |ui| {
            if let Some(url) = widgets::text_field_named(ui, Id::unique("pref_publish_server"), &prefs.publish_server, CONTROL_W, name) {
                app.run("pref.publishServer", json!({"url": url}));
            }
            let usual = prefs.publish_server == reissbrett_engine::live::DEFAULT_SERVER;
            if widgets::button(ui, tr("Reset"), false, !usual).on_hover_text(tr("Back to the Reißbrett server")).clicked() {
                app.run("pref.publishServer", json!({}));
            }
        });
        if prefs.publish_server.is_empty() {
            padded(ui, |ui| hint_label(ui, t, tr("Online sharing is off: files are shared on the local network only.")));
        }
    });
    // The browser build has no refresh token to keep and no browser to open.
    if !cfg!(target_arch = "wasm32") {
        group(ui, t, tr("Server account"), |ui| padded(ui, |ui| crate::server_account::section(app, ui)));
    }
}

/// AI agents: how they show on the canvas.
fn agents(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    group(ui, t, tr("Working together with agents"), |ui| {
        // The cursors that glide to where an AI agent or another person changes the file.
        let kept = app.session.prefs.view.get("view.agentCursors").copied().unwrap_or(true);
        let cursors = reissbrett_engine::cmd::view::checked(&app.session, "view.agentCursors").unwrap_or(kept);
        if toggle_row(ui, t, tr("Show agent cursors"), tr("Shows where connected agents are working in the document."), cursors) {
            if app.session.ds().is_ok() {
                app.run("view.agentCursors", json!({}));
            } else {
                // No file open: the preference alone changes, for the files opened later.
                app.session.prefs.view.insert("view.agentCursors".into(), !cursors);
                app.session.prefs_unsaved = true;
            }
        }
        let preview = app.session.prefs.agent_preview;
        toggles(
            app,
            ui,
            t,
            &[(tr("Preview agent changes"), tr("Changes appear where the agent's cursor draws them."), preview, "pref.agentPreview")],
        );
        ui.add_enabled_ui(preview, |ui| {
            value_row(ui, t, tr("Longest build-up per screen"), "", CONTROL_W, |ui| {
                let mut seconds = app.session.prefs.agent_preview_seconds;
                let (lo, hi) = (reissbrett_engine::MIN_AGENT_PREVIEW_SECONDS, reissbrett_engine::MAX_AGENT_PREVIEW_SECONDS);
                let r = ui.add(egui::DragValue::new(&mut seconds).range(lo..=hi).suffix(" s"));
                if r.changed() {
                    app.run("pref.agentPreviewSeconds", json!({"seconds": seconds}));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_follows_the_screen_and_nothing_else() {
        assert_eq!(dialog_size(vec2(1920.0, 1080.0)), MAX_SIZE);
        assert_eq!(dialog_size(vec2(1064.0, 840.0)), MAX_SIZE);
        // The design's narrow screen: 40 points around the compact window.
        assert_eq!(dialog_size(vec2(500.0, 680.0)), COMPACT_SIZE);
        // Smaller still: it takes what there is, less a small edge.
        assert_eq!(dialog_size(vec2(360.0, 400.0)), vec2(344.0, 384.0));
        for w in [200.0, 420.0, 640.0, 1000.0, 3000.0] {
            for h in [200.0, 500.0, 700.0, 900.0] {
                let s = dialog_size(vec2(w, h));
                assert!(s.x <= w && s.y <= h && s.x <= MAX_SIZE.x && s.y <= MAX_SIZE.y, "{w}x{h}: {s:?}");
            }
        }
    }
}
