//! Help ▸ Keyboard shortcuts: a dialog (980 pt at most) with a search, Load, Save and Reset all in
//! its head, a tab per group of the keymap (All, Tools, View…), each command's keys as keycaps for
//! this platform in up to three compact columns that scroll, and a search across every group (and
//! every command without a key, so one can be given). Clicking a row (or Enter on it) records its
//! new key: the next key pressed with the row focused becomes the command's (`pref.shortcut`, kept
//! in the preferences); Escape stops, and a key another command has asks first.
//!
//! Save writes the keys the user changed to a file and Load reads such a file back
//! (`pref.shortcutsExport`, `pref.shortcutsImport`, with the platform's own file dialog or the
//! browser's download and upload); what a loaded file could not take is listed in a dialog of its
//! own, and the commands it left out keep their keys.

use egui::{Align2, Context, CornerRadius, Event, Id, Key, Modifiers, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reissbrett_engine::keymap::{self, GESTURES, Group, KEYS, Platform};
use serde_json::{Value, json};

use crate::FigApp;
use crate::i18n::{self, tr, tr_noop, trf};
use crate::theme::{Tokens, regular, semibold};

/// Most keys a row shows (a command's first bindings; the rest stay in the menus' alternates).
const MAX_KEYS: usize = 2;
const ROW_H: f32 = 24.0;
/// The dialog's content width (the window is 980 pt with its 24 pt margins), and the tallest its
/// list of commands gets before it scrolls.
const WIDTH: f32 = 932.0;
const BODY_H: f32 = 436.0;
/// Between the columns of commands.
const COLUMN_GAP: f32 = 24.0;
/// The narrowest a column of commands is drawn: a window with less room has fewer columns.
const COLUMN_MIN: f32 = 230.0;

/// A tab of the panel: every group together, or one group.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    All,
    Group(Group),
}

fn tab_label(tab: Tab) -> &'static str {
    match tab {
        Tab::All => tr("All"),
        Tab::Group(g) => tr(g.label()),
    }
}

/// How many columns of commands fit `width` (three at most, one at least).
pub(crate) fn columns_for(width: f32) -> usize {
    (((width + COLUMN_GAP) / (COLUMN_MIN + COLUMN_GAP)).floor() as usize).clamp(1, 3)
}

/// What a Load took and left out, kept to show in its own dialog until the user has read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportReport {
    /// Commands that got the file's keys.
    pub applied: usize,
    /// The entries left out, with why.
    pub skipped: Vec<Skipped>,
    /// The dialog's button took the keyboard already.
    focused: bool,
}

/// One entry of a loaded file that was left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Skipped {
    /// The command id the file gave.
    pub id: String,
    /// Why, as the engine's `pref.shortcutsImport` says (`key-taken`, `unknown-command`…).
    pub code: String,
    pub key: Option<String>,
    /// The commands that keep the key (`key-taken`).
    pub holders: Vec<String>,
}

impl ImportReport {
    /// What `pref.shortcutsImport` answered.
    pub(crate) fn read(result: &Value) -> Self {
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        let skipped = result["skipped"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|e| Skipped {
                        id: text(e, "id").unwrap_or_default(),
                        code: text(e, "code").unwrap_or_default(),
                        key: text(e, "key"),
                        holders: e["holders"]
                            .as_array()
                            .map(|h| h.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        ImportReport { applied: result["applied"].as_u64().unwrap_or(0) as usize, skipped, focused: false }
    }
}

/// A command whose keys are being changed in the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rebind {
    pub id: &'static str,
    /// The next key pressed on its row becomes its key.
    pub recording: bool,
    /// Why the last key pressed wasn't taken (an English catalog key).
    pub note: Option<&'static str>,
    /// A key pressed that other commands have, and them: replace it there, or not.
    pub taken: Option<(String, Vec<&'static str>)>,
}

/// One row: the action and its keys as written on this platform.
struct Row {
    /// The command (none for the pointer gestures, which can't be changed).
    id: Option<&'static str>,
    label: std::borrow::Cow<'static, str>,
    keys: Vec<String>,
    /// The user chose its keys.
    custom: bool,
}

/// `keys` as this platform writes them; alternatives that read the same (⌘+ and ⇧⌘+) show once.
fn shown(keys: &[&str], platform: Platform) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(MAX_KEYS);
    for k in keys {
        let text = keymap::display(k, platform);
        if out.len() < MAX_KEYS && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// The commands with no key, for a search: the menus' items and the engine's commands that run
/// without parameters (as the Actions palette offers them).
fn unbound(platform: Platform) -> impl Iterator<Item = (&'static str, &'static str)> {
    let menu = reissbrett_engine::catalog::items().map(|m| (m.id, m.label));
    let engine = reissbrett_engine::all_commands().iter().filter(|c| !reissbrett_engine::cmd::needs_params(c.id)).map(|c| (c.id, c.label));
    menu.chain(engine).filter(move |(id, _)| keymap::bindings(id, platform).next().is_none() && crate::menus::available(id))
}

fn rows(group: Option<Group>, query: &str, platform: Platform) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    // Labels match in the UI language and in English. `None`: a command with no key, listed only
    // by a search.
    let wanted = |g: Option<Group>, label: &str, english: &str| {
        group.is_none_or(|x| Some(x) == g) && (q.is_empty() || label.to_lowercase().contains(&q) || english.to_lowercase().contains(&q))
    };
    let own = keymap::custom();
    // The defaults in their order, a changed command's own keys in place of them, then the
    // commands that had no key and were given one.
    let added = own.iter().copied().filter(|c| !KEYS.iter().any(|b| b.id == c.id));
    let bound = KEYS.iter().map(|b| (b, own.iter().copied().find(|c| c.id == b.id))).chain(added.map(|c| (c, Some(c))));
    let mut out: Vec<Row> = bound
        .map(|(b, mine)| (b, mine, i18n::command(b.id, b.title())))
        .filter(|(b, _, label)| wanted(Some(b.group), label, b.title()))
        .map(|(b, mine, label)| Row { id: Some(b.id), label, keys: shown(mine.unwrap_or(b).keys(platform), platform), custom: mine.is_some() })
        .collect();
    if group.is_none() && !q.is_empty() {
        let mut seen: std::collections::HashSet<&str> = own.iter().map(|b| b.id).chain(KEYS.iter().map(|b| b.id)).collect();
        for (id, english) in unbound(platform) {
            let label = i18n::command(id, english);
            if seen.insert(id) && wanted(None, &label, english) {
                out.push(Row { id: Some(id), label, keys: Vec::new(), custom: false });
            }
        }
    }
    out.extend(GESTURES.iter().filter(|(g, label, ..)| wanted(Some(*g), tr(label), label)).map(|(_, label, mac, other)| Row {
        id: None,
        label: tr(label).into(),
        keys: vec![tr(if platform == Platform::Mac { mac } else { other }).to_string()],
        custom: false,
    }));
    out
}

/// Paint `text` as a keycap ending at `right`; returns its left edge. `edge`: its outline.
fn keycap(ui: &Ui, t: &Tokens, text: &str, right: f32, cy: f32, edge: egui::Color32) -> f32 {
    let galley = ui.painter().layout_no_wrap(text.to_string(), regular(11.0), t.text);
    let w = galley.size().x + 10.0;
    let r = egui::Rect::from_min_size(pos2(right - w, cy - 10.0), vec2(w, 20.0));
    ui.painter().rect_filled(r, CornerRadius::same(4), t.field);
    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, edge), StrokeKind::Inside);
    ui.painter().galley(pos2(r.min.x + 5.0, cy - galley.size().y / 2.0), galley, t.text);
    r.min.x
}

/// The focusable row of command `id`: the recorder takes keys only while it has the keyboard.
fn row_id(id: &str) -> Id {
    Id::unique(("shortcut-row", id))
}

/// Paints `row`; a command's row is a button that starts recording its new key. Whether it was
/// clicked (or Enter pressed on it).
fn row(ui: &mut Ui, t: &Tokens, row: &Row, width: f32, rebind: Option<&Rebind>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let resp = match row.id {
        Some(id) => ui.interact(r, row_id(id), Sense::click()),
        None => resp,
    };
    let selected = row.id.is_some() && rebind.is_some_and(|x| Some(x.id) == row.id);
    let recording = selected && rebind.is_some_and(|x| x.recording);
    // A row out of view in the scroll area is not painted (the list is long on the All tab); it
    // still takes the keyboard, and the area scrolls to it.
    let painted = ui.is_rect_visible(r);
    if painted && (resp.hovered() || selected) {
        ui.painter().rect_filled(r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    }
    if painted && selected {
        // The chosen command shows by its outline too, not only by its fill.
        ui.painter().rect_stroke(r, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
    }
    crate::a11y::ring_around(ui, r, &resp);
    let cy = r.center().y;
    let mut right = r.max.x - 6.0;
    if recording {
        right = keycap(ui, t, tr("Press keys…"), right, cy, t.accent);
    } else if row.keys.is_empty() && row.id.is_some() && (resp.hovered() || resp.has_focus()) {
        let none = ui.painter().layout_no_wrap(tr("No shortcut").into(), regular(11.0), t.text_secondary);
        right -= none.size().x;
        ui.painter().galley(pos2(right, cy - none.size().y / 2.0), none, t.text_secondary);
    }
    let edge = if row.custom { t.accent } else { t.border };
    for (i, k) in row.keys.iter().enumerate().rev().filter(|_| !recording) {
        right = keycap(ui, t, k, right, cy, edge);
        if i > 0 {
            let or = ui.painter().layout_no_wrap(tr("or").into(), regular(10.0), t.text_tertiary);
            right -= 4.0 + or.size().x;
            ui.painter().galley(pos2(right, cy - or.size().y / 2.0), or, t.text_tertiary);
            right -= 4.0;
        }
    }
    // Not by colour alone: a dot before the keys the user chose.
    if row.custom && !recording {
        right -= 8.0;
        ui.painter().circle_filled(pos2(right, cy), 2.5, t.accent);
        right -= 2.0;
    }
    let label_w = (right - r.min.x - 14.0).max(20.0);
    // Measured in the font it's painted in: a long translation ends with "…" before the keycaps and
    // shows in full on hover.
    let label = crate::widgets::elide_font(ui, &row.label, label_w, regular(12.0));
    ui.painter().text(pos2(r.min.x + 6.0, cy), Align2::LEFT_CENTER, &label, regular(12.0), t.text);
    if row.id.is_none() {
        if label != row.label {
            resp.on_hover_text(&*row.label);
        }
        return false;
    }
    let keys = if row.keys.is_empty() { tr("No shortcut").to_string() } else { row.keys.join(", ") };
    let changed = if row.custom { tr(", changed") } else { "" };
    crate::a11y::named_button(&resp, &format!("{}, {keys}{changed}", row.label));
    crate::a11y::describe(&resp, tr("Press Enter, then the new shortcut"));
    let resp = resp.on_hover_text(if label == row.label { tr("Click, then press the new shortcut") } else { &*row.label });
    if resp.clicked() {
        resp.request_focus();
    }
    if recording {
        // The arrows and Escape are keys to record (or to stop with), not moves between controls;
        // Tab still moves on.
        let keys = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, escape: true, tab: false };
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, keys));
    }
    resp.clicked()
}

/// Give the command being changed `key` (`replace`: take it from the commands that have it).
fn assign(app: &mut FigApp, key: &str, replace: bool) {
    let Some(rebind) = app.ui.shortcut_rebind.as_mut() else { return };
    let id = rebind.id;
    *rebind = Rebind { id, ..Rebind::default() };
    if app.run("pref.shortcut", json!({"id": id, "keys": [key], "replace": replace})).is_some() {
        app.toast(tr("Shortcut changed"));
    }
}

/// The key `key` with modifiers `m` in the keymap's notation (Cmd: ⌘ on macOS, Ctrl elsewhere).
fn chord(key: Key, m: Modifiers, platform: Platform) -> String {
    let held = crate::shortcuts::mods(m);
    let (cmd, ctrl) = if platform == Platform::Mac { (held.cmd, held.ctrl) } else { (held.cmd || held.ctrl, false) };
    let mut out = String::new();
    for (on, name) in [(ctrl, "Ctrl+"), (held.alt, "Alt+"), (held.shift, "Shift+"), (cmd, "Cmd+")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(key.name());
    out
}

/// Why a recorded key isn't taken (an English catalog key), or `None` when it is (given to the
/// command, or asked about when other commands have it).
fn record(app: &mut FigApp, id: &'static str, key: Key, m: Modifiers) -> Option<&'static str> {
    let platform = crate::shortcuts::platform();
    let Some(key) = keymap::canonical(&chord(key, m, platform)) else { return Some(tr_noop("That key can't be a shortcut.")) };
    if keymap::reserved(&key) {
        return Some(tr_noop("Without Cmd, Ctrl or Alt that key stays with the canvas."));
    }
    let owners = keymap::holders(id, &key, platform);
    if owners.is_empty() {
        assign(app, &key, false);
    } else {
        app.ui.shortcut_rebind = Some(Rebind { id, taken: Some((key, owners)), ..Rebind::default() });
    }
    None
}

/// Before the dialogs and the shortcuts read the frame's keys. While a row records, the first key
/// pressed is its new key and nothing else acts on it; Escape stops recording, Tab moves on (and
/// stops it), as does the row losing the keyboard. With a command chosen and not recording,
/// Escape lets it go before it closes the panel.
pub fn keys(app: &mut FigApp, ctx: &Context) {
    let Some(rebind) = app.ui.shortcut_rebind.as_mut() else { return };
    if !rebind.recording {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.ui.shortcut_rebind = None;
        }
        return;
    }
    let id = rebind.id;
    if !app.ui.shortcuts_panel || !ctx.memory(|m| m.has_focus(row_id(id))) {
        rebind.recording = false;
        return;
    }
    let pressed = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
            _ => None,
        })
    });
    let Some((key, m)) = pressed else { return };
    if matches!(key, Key::Tab | Key::Escape) {
        rebind.recording = false;
    }
    if key == Key::Tab {
        return;
    }
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_))));
    if key == Key::Escape {
        return;
    }
    let note = record(app, id, key, m);
    if let Some(r) = app.ui.shortcut_rebind.as_mut().filter(|_| note.is_some()) {
        r.note = note;
    }
}

/// A command's label in the UI language.
fn label_of(id: &'static str) -> std::borrow::Cow<'static, str> {
    let english = keymap::active()
        .find(|b| b.id == id)
        .map(|b| b.title())
        .or_else(|| reissbrett_engine::catalog::items().find(|m| m.id == id).map(|m| m.label))
        .or_else(|| reissbrett_engine::find_command(id).map(|c| c.label));
    i18n::command(id, english.unwrap_or(id))
}

/// The line above the list: how to change a shortcut; while a command is chosen, what to press or
/// whose key it is, and the buttons to reset, remove or replace.
fn rebind_bar(app: &mut FigApp, ui: &mut Ui, t: &Tokens, platform: Platform) {
    let rebind = app.ui.shortcut_rebind.clone();
    ui.horizontal(|ui| {
        ui.set_min_height(crate::widgets::FIELD_H);
        let Some(rebind) = rebind else {
            crate::widgets::label(ui, tr("Click a command to change its shortcut."), t.text_secondary);
            return;
        };
        let command = label_of(rebind.id);
        if let Some((key, owners)) = &rebind.taken {
            // "Actions…" ends the sentence without its ellipsis.
            let owners: Vec<String> = owners.iter().map(|o| label_of(o).trim_end_matches('…').to_string()).collect();
            let text = trf("{key} is the shortcut of {commands}.", &[("key", &keymap::display(key, platform)), ("commands", &owners.join(", "))]);
            crate::widgets::label(ui, &text, t.text);
            if crate::widgets::button(ui, tr("Replace"), true, true).clicked() {
                assign(app, key, true);
            }
            if crate::widgets::button(ui, tr("Cancel"), false, true).clicked() {
                app.ui.shortcut_rebind = None;
            }
            return;
        }
        let text =
            if rebind.recording { trf("Press the new shortcut for {command}. Esc stops.", &[("command", &command)]) } else { command.into_owned() };
        crate::widgets::label(ui, &text, t.text);
        if let Some(note) = rebind.note {
            crate::widgets::label(ui, tr(note), t.text_secondary);
        }
        if crate::widgets::button(ui, tr("Reset to default"), false, keymap::is_custom(rebind.id)).clicked() {
            app.run("pref.shortcut", json!({"id": rebind.id, "reset": true}));
            app.ui.shortcut_rebind = None;
        }
        if crate::widgets::button(ui, tr("Remove shortcut"), false, keymap::bindings(rebind.id, platform).next().is_some()).clicked() {
            app.run("pref.shortcut", json!({"id": rebind.id, "keys": []}));
            app.ui.shortcut_rebind = None;
        }
    });
    ui.add_space(6.0);
}

/// What the dialog's head asked for this frame.
#[derive(Default)]
struct Head {
    close: bool,
    load: bool,
    save: bool,
    reset: bool,
}

/// A control of the head: the search, then Load, Save and Reset all.
#[derive(Clone, Copy)]
enum Tool {
    Search,
    Load,
    Save,
    Reset,
}

const SEARCH_W: f32 = 200.0;
/// The dialog is laid out in one row (title, then the tools at the right) from this width up.
const WIDE: f32 = 700.0;
/// The name Save offers.
const FILE_NAME: &str = "reissbrett-shortcuts.json";

fn tool(app: &mut FigApp, ui: &mut Ui, head: &mut Head, which: Tool) {
    let changed = !app.session.prefs.shortcuts.is_empty();
    match which {
        Tool::Search => {
            let (field, _) = ui.allocate_exact_size(vec2(SEARCH_W, crate::widgets::FIELD_H), Sense::hover());
            let r = crate::widgets::search_box(ui, field, Id::unique("shortcuts_search"), &mut app.ui.shortcuts_query, tr("Search shortcuts"));
            crate::a11y::text(&r, tr("Search shortcuts"), &app.ui.shortcuts_query);
        }
        Tool::Load => head.load |= crate::widgets::button(ui, tr("Load…"), false, true).clicked(),
        Tool::Save => {
            // Only the keys the user changed are kept in a file, so with none there is nothing to save.
            let r = crate::widgets::button(ui, tr("Save…"), false, changed);
            if changed {
                head.save |= r.clicked();
            } else {
                r.on_hover_text(tr("No changed shortcuts to save"));
            }
        }
        Tool::Reset => {
            let r = crate::widgets::button(ui, tr("Reset all"), false, changed);
            if changed {
                head.reset |= r.clicked();
            }
        }
    }
}

/// The dialog's head: its title, the tools and Close, in one row, or in two when the window is too
/// narrow for the row.
fn title_row(app: &mut FigApp, ui: &mut Ui, t: &Tokens, width: f32, head: &mut Head) {
    let title = |ui: &mut Ui| {
        let r = ui.add(egui::Label::new(egui::RichText::new(tr("Keyboard shortcuts")).font(semibold(14.0)).color(t.text)));
        crate::a11y::heading(&r, tr("Keyboard shortcuts"), 1);
    };
    let at_end = egui::Layout::right_to_left(egui::Align::Center);
    if width >= WIDE {
        ui.horizontal(|ui| {
            title(ui);
            ui.with_layout(at_end, |ui| {
                head.close |= crate::widgets::icon_button(ui, crate::icons::Icon::Close, tr("Close"));
                // Added from the right: the last one drawn is the leftmost.
                for which in [Tool::Reset, Tool::Save, Tool::Load, Tool::Search] {
                    tool(app, ui, head, which);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            title(ui);
            ui.with_layout(at_end, |ui| head.close |= crate::widgets::icon_button(ui, crate::icons::Icon::Close, tr("Close")));
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for which in [Tool::Search, Tool::Load, Tool::Save, Tool::Reset] {
                tool(app, ui, head, which);
            }
        });
    }
}

pub fn show(app: &mut FigApp, ctx: &Context) {
    panel(app, ctx);
    import_dialog(app, ctx);
}

fn panel(app: &mut FigApp, ctx: &Context) {
    if !app.ui.shortcuts_panel {
        app.ui.shortcut_rebind = None;
        return;
    }
    let t = Tokens::get(ctx);
    let platform = crate::shortcuts::platform();
    // The window is 980 pt wide at most, and keeps 24 pt from the screen's edge on each side.
    let width = (ctx.content_rect().width() - 96.0).clamp(280.0, WIDTH);
    let body_h = (ctx.content_rect().height() - 250.0).clamp(96.0, BODY_H);
    let mut asked = Head::default();
    // No title bar: the title, the tools and Close are the top row, so the dialog spends its
    // height on the shortcuts.
    crate::dialogs::window(tr("Keyboard shortcuts"), ctx).title_bar(false).show(ctx, |ui| {
        ui.set_width(width);
        title_row(app, ui, &t, width, &mut asked);
        ui.add_space(12.0);
        // A search looks through every group, so the All tab is the one shown while there is a query;
        // choosing a tab ends it.
        let searching = !app.ui.shortcuts_query.trim().is_empty();
        let mut tab = if searching || app.ui.shortcuts_all { Tab::All } else { Tab::Group(app.ui.shortcuts_tab) };
        let before = tab;
        let tabs: Vec<Tab> = std::iter::once(Tab::All).chain(Group::ALL.into_iter().map(Tab::Group)).collect();
        crate::dialogs::tab_strip(ui, &t, &tabs, tab_label, &mut tab);
        if tab != before {
            app.ui.shortcuts_query.clear();
            match tab {
                Tab::All => app.ui.shortcuts_all = true,
                Tab::Group(g) => {
                    app.ui.shortcuts_all = false;
                    app.ui.shortcuts_tab = g;
                }
            }
        }
        ui.add_space(8.0);
        rebind_bar(app, ui, &t, platform);
        let searching = !app.ui.shortcuts_query.trim().is_empty();
        let group = if searching || app.ui.shortcuts_all { None } else { Some(app.ui.shortcuts_tab) };
        let list = rows(group, &app.ui.shortcuts_query, platform);
        if list.is_empty() {
            ui.allocate_ui(vec2(width, body_h), |ui| {
                ui.set_min_height(body_h);
                ui.label(egui::RichText::new(tr("No shortcuts match")).color(t.text_secondary).font(regular(12.0)));
            });
            return;
        }
        let columns = columns_for(width);
        let col_w = (width - COLUMN_GAP * (columns as f32 - 1.0)) / columns as f32;
        let per = list.len().div_ceil(columns).max(1);
        let rebind = app.ui.shortcut_rebind.clone();
        let mut clicked = None;
        // Each tab keeps its own place in its list, and a search its own.
        let place = if searching { usize::MAX } else { group.and_then(|g| Group::ALL.iter().position(|x| *x == g)).map_or(0, |i| i + 1) };
        egui::ScrollArea::vertical().id_salt(("shortcuts_scroll", place)).max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(COLUMN_GAP, 0.0);
                for chunk in list.chunks(per) {
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for r in chunk {
                            if row(ui, &t, r, col_w, rebind.as_ref()) {
                                clicked = r.id;
                            }
                        }
                    });
                }
            });
        });
        if let Some(id) = clicked {
            app.ui.shortcut_rebind = Some(Rebind { id, recording: true, ..Rebind::default() });
        }
    });
    if asked.reset && app.run("pref.shortcutsReset", json!({})).is_some() {
        app.ui.shortcut_rebind = None;
        app.toast(tr("Shortcuts reset to their defaults"));
    }
    if asked.load {
        load(app);
    }
    if asked.save {
        save(app);
    }
    if asked.close {
        app.ui.shortcuts_panel = false;
        app.ui.shortcut_rebind = None;
    }
}

/// Save: the keys the user changed, to a file the user names (the browser downloads it).
fn save(app: &mut FigApp) {
    if app.services.downloads() {
        let Some(saved) = app.run("pref.shortcutsExport", json!({})) else { return };
        let text = saved["text"].as_str().unwrap_or_default().to_string();
        if app.services.download(FILE_NAME, text.as_bytes()) {
            app.toast(trf("Saved {name}", &[("name", &FILE_NAME)]));
        } else {
            app.toast(trf("Couldn't download {name}", &[("name", &FILE_NAME)]));
        }
        return;
    }
    app.pick_save(tr("Save shortcuts"), FILE_NAME, &["json"], |app, path| {
        let path = path.to_string_lossy().to_string();
        if app.run("pref.shortcutsExport", json!({"path": path})).is_some() {
            app.toast(trf("Saved your shortcuts to {path}", &[("path", &path)]));
        }
    });
}

/// Load: a shortcuts file the user picks (the browser uploads it); what it took and what it left
/// out is listed afterwards. A file that is no shortcuts file changes nothing and says so.
fn load(app: &mut FigApp) {
    app.pick_file(tr("Load shortcuts"), &["json"], false, |app, file| {
        let plain = |e: &reissbrett_engine::EngineError| {
            let reason = match e {
                reissbrett_engine::EngineError::BadParams { msg, .. } => msg.clone(),
                other => other.to_string(),
            };
            Some(trf("Couldn't load the shortcuts ({reason}). Your shortcuts are unchanged.", &[("reason", &reason)]))
        };
        let Some(result) = app.run_plain("pref.shortcutsImport", file, plain) else { return };
        app.ui.shortcut_rebind = None;
        app.ui.shortcuts_import = Some(ImportReport::read(&result));
    });
}

/// A command's name for a list, without the "…" that marks a command with a dialog.
fn plain_name(id: &str) -> Option<String> {
    keymap::command_id(id).map(|id| label_of(id).trim_end_matches('…').to_string())
}

/// Why an entry of a loaded file was left out.
fn reason(s: &Skipped, platform: Platform) -> String {
    let key = s.key.as_deref().map(|k| keymap::display(k, platform)).unwrap_or_default();
    match s.code.as_str() {
        "key-taken" => {
            let owners: Vec<String> = s.holders.iter().map(|h| plain_name(h).unwrap_or_else(|| h.clone())).collect();
            trf("{key} is already used by {commands}", &[("key", &key), ("commands", &owners.join(", "))])
        }
        "unknown-command" => tr("Not a command of this version").to_string(),
        "invalid-key" => trf("{key} is not a key", &[("key", &s.key.as_deref().unwrap_or_default())]),
        "reserved-key" => trf("{key} stays with the canvas and the panels", &[("key", &key)]),
        "too-many-keys" => trf("A command takes at most {n} keys", &[("n", &keymap::MAX_KEYS)]),
        _ => tr("The keys are not a list").to_string(),
    }
}

/// The dialog that says what a Load took and left out, until its button (or Escape) closes it.
fn import_dialog(app: &mut FigApp, ctx: &Context) {
    let Some(report) = app.ui.shortcuts_import.clone() else { return };
    let t = Tokens::get(ctx);
    let platform = crate::shortcuts::platform();
    let title = tr("Shortcuts loaded");
    let id = Id::unique("shortcuts_import");
    let width = (ctx.content_rect().width() - 96.0).clamp(240.0, 420.0);
    let mut open = true;
    let window = crate::dialogs::window(title, ctx).id(id).open(&mut open).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(egui::RichText::new(i18n::trn("{n} shortcuts loaded", report.applied, &[])).font(semibold(14.0)).color(t.text));
        ui.add_space(6.0);
        let note = match (report.skipped.len(), report.applied) {
            (0, 0) => tr("The file holds no shortcuts.").to_string(),
            (0, _) => tr("Every entry in the file was loaded.").to_string(),
            (n, _) => i18n::trn("{n} entries were skipped. Your other shortcuts stay as they are.", n, &[]),
        };
        ui.label(egui::RichText::new(note).font(regular(12.0)).color(t.text_secondary));
        if !report.skipped.is_empty() {
            ui.add_space(12.0);
            egui::Frame::NONE
                .fill(t.field)
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_CONTROL))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("shortcuts_import_list").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (i, s) in report.skipped.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(6.0);
                            }
                            let name = plain_name(&s.id).unwrap_or_else(|| s.id.clone());
                            let why = reason(s, platform);
                            let first = ui.label(egui::RichText::new(&name).font(regular(12.0)).color(t.text));
                            ui.label(egui::RichText::new(&why).font(regular(11.0)).color(t.text_secondary));
                            crate::a11y::list_text(&first, &format!("{name}: {why}"), 0);
                        }
                    });
                });
        }
        ui.add_space(16.0);
        let mut done = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = crate::widgets::button(ui, tr("Got it"), true, true);
            if !report.focused {
                r.request_focus();
            }
            done = r.clicked();
        });
        done
    });
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    crate::dialogs::name_close_button(ctx, layer, window.as_ref().map(|w| w.response.rect), title);
    let done = window.and_then(|w| w.inner).unwrap_or(false);
    app.ui.shortcuts_import = (open && !done).then_some(ImportReport { focused: true, ..report });
}
