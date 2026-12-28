//! The Variables editor: collections on the left (this file's, then each enabled library's,
//! read-only under the library's name); the selected collection's variables on the right as a
//! table with one value column per mode. Double-click a name to rename it, right-click for more; a
//! value's variable button turns it into an alias of another variable (a library one too).
//! A collection (this file's or a library's) can be extended: a collection of this file with its
//! modes and variables, whose overridden values are marked (with a reset). Import and export read
//! and write the variables JSON (or CSS); a mode header's menu imports a file into that one mode. Everything goes through `variable.*` / `library.*`
//! commands, so it's undoable and the same over MCP. Selected rows copy and paste (into another
//! collection or file) with the usual keys and from the row and collection menus.

use crate::dialogs::DialogExt;
use egui::{Align2, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use reissbrett_doc::{Collection, Document, PublishedLibrary, Variable, VariableType, VariableValue, Variables, scopes_for};
use reissbrett_engine::library;
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y::Tip;
use crate::colorpicker::PickerTarget;
use crate::i18n::{tr, tr_noop, trf, trn};
use crate::icons::{self, Icon};
use crate::right::menu_item;
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{self, FieldEdit, Lead};

const SIDEBAR_W: f32 = 200.0;
/// The name column, from the row's left edge: the reserved drag handle, the type marker, then the
/// name (200 wide). The same for every row and the header, so the values never move with a name.
const NAME_W: f32 = 256.0;
/// A mode's value column is as wide as the window leaves room for, within these limits, and the same
/// for every row of the table.
const MODE_W_MIN: f32 = 180.0;
const MODE_W_MAX: f32 = 360.0;
/// Room right of the last mode for the add-mode button.
const TAIL_W: f32 = 40.0;
const ROW_H: f32 = 36.0;
/// The drag handle's slot in a row (always reserved, drawn on hover and focus only) and the centre
/// of the type marker after it.
const GRIP_W: f32 = 16.0;
const GRIP_X: f32 = 6.0;
const GLYPH_X: f32 = 34.0;
const NAME_X: f32 = 48.0;
const TYPES: [VariableType; 4] = [VariableType::Color, VariableType::Number, VariableType::String, VariableType::Boolean];

/// What's being renamed inline.
#[derive(Clone, Debug, PartialEq, Hash)]
enum Rename {
    Collection(String),
    /// (collection, mode)
    Mode(String, String),
    Variable(String),
    /// (collection, group path)
    Group(String, String),
}

/// The open editor's state (`UiState::variables`; None = closed).
#[derive(Clone, Default)]
pub struct Editor {
    /// The library whose collection is shown (id or name); None for this file's.
    library: Option<String>,
    /// The selected collection's id.
    collection: Option<String>,
    query: String,
    rename: Option<Rename>,
    /// The rename just started: its field takes the focus in the frame it's first drawn.
    rename_start: bool,
    /// The variable whose details (name, description, scopes) are open.
    details: Option<String>,
    /// The group the table shows ("space" or "color/brand"); None = every variable.
    group: Option<String>,
    /// The selected variables' ids (this file's), kept to the rows the table shows.
    pub(crate) selected: Vec<String>,
    /// The row a Shift+click extends from.
    pub(crate) anchor: Option<String>,
    /// The variable ids the table shows now, in row order (the range a Shift+click covers).
    pub(crate) order: Vec<String>,
    /// The variables the compact "Edit variables" editor is open on (empty = closed).
    bulk_edit: Vec<String>,
    /// That editor's tab: 0 Details, 1 Scope.
    bulk_tab: usize,
    /// The variable whose row is being dragged to another place (Escape or a release outside the
    /// rows ends it without moving anything).
    drag: Option<String>,
    /// The sidebar's collection rows as last drawn: each row's id and, for this file's, the
    /// collection a paste goes into while the row has the keyboard (None for a library's).
    collection_rows: Vec<(Id, Option<String>)>,
}

/// The columns of the table being drawn: the row width and each mode's value column width.
#[derive(Clone, Copy)]
struct Grid {
    width: f32,
    mode_w: f32,
}

impl Grid {
    fn new(available: f32, modes: usize) -> Self {
        let mode_w = mode_width(available, modes);
        Grid { width: (NAME_W + modes as f32 * mode_w + TAIL_W).max(available), mode_w }
    }

    /// The left edge of mode `i`'s column in a row starting at `x`.
    fn mode_x(&self, x: f32, i: usize) -> f32 {
        x + NAME_W + i as f32 * self.mode_w
    }

    /// The input a value (or a mode's name) sits in: 8 short of the column, so columns have a gap.
    fn cell(&self, row: Rect, i: usize) -> Rect {
        let x = self.mode_x(row.min.x, i);
        Rect::from_min_max(pos2(x, row.center().y - widgets::FIELD_H / 2.0), pos2(x + self.mode_w - 8.0, row.center().y + widgets::FIELD_H / 2.0))
    }
}

/// How wide each of `modes` value columns is in a table `available` wide: the room left of the name
/// column and the add-mode button shared out, never narrower than [`MODE_W_MIN`] (the table then
/// scrolls sideways) nor wider than [`MODE_W_MAX`].
fn mode_width(available: f32, modes: usize) -> f32 {
    ((available - NAME_W - TAIL_W) / modes.max(1) as f32).clamp(MODE_W_MIN, MODE_W_MAX)
}

/// A click on row `id`: plain selects only it, Shift extends from the anchor to it through the
/// rows shown (added to the selection with Cmd/Ctrl), Cmd/Ctrl (or Shift without an anchor) toggles it.
pub(crate) fn select_clicked(st: &mut Editor, id: &str, m: egui::Modifiers) {
    let pos = |x: &str| st.order.iter().position(|o| o == x);
    let anchor = st.anchor.as_deref().filter(|a| st.selected.iter().any(|s| s == a)).and_then(pos);
    if m.shift
        && let (Some(ai), Some(bi)) = (anchor, pos(id))
    {
        let (lo, hi) = (ai.min(bi), ai.max(bi));
        let mut s: Vec<String> = if m.command { st.selected.clone() } else { vec![] };
        for x in st.order.get(lo..=hi).unwrap_or_default() {
            if !s.contains(x) {
                s.push(x.clone());
            }
        }
        st.selected = s;
    } else if m.shift || m.command {
        match st.selected.iter().position(|x| x == id) {
            Some(i) => {
                st.selected.remove(i);
            }
            None => st.selected.push(id.to_string()),
        }
        st.anchor = Some(id.to_string());
    } else {
        st.selected = vec![id.to_string()];
        st.anchor = Some(id.to_string());
    }
}

/// The variables a row's menu acts on: the whole selection when the row is part of a selection of
/// several (in table order, leaving out inherited ones, which are changed in their own collection),
/// else None.
fn bulk_ids<'a>(view: &View<'a>, st: &Editor, v: &Variable) -> Option<Vec<&'a Variable>> {
    if !view.editable() || st.selected.len() < 2 || !st.selected.contains(&v.id) {
        return None;
    }
    let list: Vec<&Variable> =
        st.order.iter().filter(|id| st.selected.contains(id)).filter_map(|id| view.vars.get_by_id(id)).filter(|x| x.extends.is_none()).collect();
    (list.len() > 1).then_some(list)
}

/// Run one `variable.*` command per variable as a single undo step.
fn bulk_run(app: &mut FigApp, label: &str, vars: &[&Variable], step: impl Fn(&Variable) -> Option<(&'static str, Value)>) {
    let steps: Vec<Value> = vars.iter().filter_map(|v| step(v)).map(|(command, params)| json!({"command": command, "params": params})).collect();
    if !steps.is_empty() {
        app.run("command.batch", json!({"label": label, "commands": steps}));
    }
}

/// The context menu of a row that is part of a selection of several: delete, move to a group and
/// scope act on all of them.
fn bulk_menu(app: &mut FigApp, ui: &mut Ui, st: &mut Editor, coll_groups: &[String], vars: &[&Variable]) {
    let n = vars.len();
    if menu_item(ui, tr("Edit variables"), "") {
        st.bulk_edit = vars.iter().map(|v| v.id.clone()).collect();
        st.bulk_tab = 0;
        ui.close();
    }
    copy_item(app, ui, || copy_selection(st));
    if menu_item(ui, &trn("Delete {n} variables", n, &[]), "") {
        bulk_run(app, "Delete variables", vars, |v| Some(("variable.delete", json!({"variable": v.id}))));
        ui.close();
    }
    // Many groups make the menu taller than the window: the rows after Delete scroll.
    let max_h = ui.ctx().content_rect().height() * 0.6;
    egui::ScrollArea::vertical().id_salt("variables_bulk_menu_scroll").max_height(max_h).show(ui, |ui| {
        let moves = std::iter::once(None).chain(coll_groups.iter().map(|g| Some(g.as_str())));
        for g in moves {
            let label = g.map_or_else(|| tr("Move out of any group").to_string(), |g| trf("Move to group {group}", &[("group", &g)]));
            if menu_item(ui, &label, "") {
                bulk_run(app, "Move variables", vars, |v| {
                    let short = v.name.rsplit('/').next().unwrap_or(&v.name);
                    let name = g.map_or_else(|| short.to_string(), |g| format!("{g}/{short}"));
                    (name != v.name).then(|| ("variable.update", json!({"variable": v.id, "name": name})))
                });
                ui.close();
            }
        }
        let mut scopes: Vec<(&'static str, &'static str)> = Vec::new();
        for v in vars {
            for s in scopes_for(v.kind) {
                if !scopes.contains(s) {
                    scopes.push(*s);
                }
            }
        }
        let set = |app: &mut FigApp, label: &str, value: Option<&'static str>, ui: &mut Ui| {
            if menu_item(ui, label, "") {
                bulk_run(app, "Change scope", vars, |v| match value {
                    None => Some(("variable.update", json!({"variable": v.id, "scopes": Value::Null}))),
                    Some("") => Some(("variable.update", json!({"variable": v.id, "scopes": []}))),
                    Some(s) => {
                        scopes_for(v.kind).iter().any(|(id, _)| *id == s).then(|| ("variable.update", json!({"variable": v.id, "scopes": [s]})))
                    }
                });
                ui.close();
            }
        };
        set(app, tr("Scope: all supported properties"), None, ui);
        set(app, tr("Scope: hidden from pickers"), Some(""), ui);
        for (id, label) in scopes {
            set(app, &trf("Scope: only {scope}", &[("scope", &tr(label))]), Some(id), ui);
        }
    });
}

impl Editor {
    /// An editor showing `collection` (id or name; the first one when None or unknown).
    pub fn on(collection: Option<String>) -> Self {
        Editor { collection, ..Default::default() }
    }

    /// An editor showing a collection of enabled library `library` (id or name).
    pub fn in_library(library: String, collection: Option<String>) -> Self {
        Editor { library: Some(library), collection, ..Default::default() }
    }
}

/// What the editor lists for one source: this file's variables (editable, never library copies)
/// or an enabled library's published ones (read-only).
struct View<'a> {
    vars: &'a Variables,
    /// The library's (id, name); None for this file.
    library: Option<(&'a str, &'a str)>,
    collections: Vec<&'a Collection>,
    variables: Vec<&'a Variable>,
}

impl<'a> View<'a> {
    fn local(doc: &'a Document) -> Self {
        View {
            vars: &doc.variables,
            library: None,
            collections: library::local_collections(doc).collect(),
            variables: doc.variables.variables.iter().filter(|v| !library::is_remote_variable(doc, &v.id)).collect(),
        }
    }

    fn of(lib: &'a PublishedLibrary) -> Self {
        View {
            vars: &lib.doc.variables,
            library: Some((&lib.manifest.id, &lib.manifest.name)),
            collections: library::published_collections(lib).collect(),
            variables: library::published_variables(lib).collect(),
        }
    }

    fn id(&self) -> Option<&'a str> {
        self.library.map(|l| l.0)
    }

    fn editable(&self) -> bool {
        self.library.is_none()
    }

    /// Whether the editor's `library` (id or name) names this view.
    fn is(&self, library: Option<&str>) -> bool {
        match (self.library, library) {
            (None, None) => true,
            (Some((id, name)), Some(l)) => l == id || l == name,
            _ => false,
        }
    }

    /// Collection `c` (id or name).
    fn collection(&self, c: &str) -> Option<&'a Collection> {
        self.collections.iter().copied().find(|x| x.id == c).or_else(|| self.collections.iter().copied().find(|x| x.name == c))
    }

    fn in_collection(&self, c: &str) -> impl Iterator<Item = &'a Variable> {
        self.variables.iter().copied().filter(move |v| v.collection == c)
    }
}

/// The smallest the window can be dragged to: wide enough that the table's header row holds the
/// search field and a library collection's "Extend collection" button side by side.
const MIN_SIZE: egui::Vec2 = vec2(600.0, 240.0);

/// The smallest and largest the window can be: at most the screen less a margin, and at least
/// [`MIN_SIZE`] unless the screen is smaller than that (then the screen less the margin).
fn limits(screen: Rect) -> (egui::Vec2, egui::Vec2) {
    let max = (screen.size() - vec2(16.0, 16.0)).max(vec2(1.0, 1.0));
    (MIN_SIZE.min(max), max)
}

/// Show the editor while it's open (call once per frame).
pub fn show(app: &mut FigApp, ctx: &Context) {
    let Some(mut st) = app.ui.variables.take() else { return };
    let Ok(doc) = app.session.ds().map(|d| d.doc.clone()) else { return };
    let libs = crate::variable_ui::libraries(app, &doc);
    let views: Vec<View> = std::iter::once(View::local(&doc)).chain(libs.iter().map(|l| View::of(l))).collect();
    // The selected collection (its source's first when none is), else this file's first.
    let found = views.iter().find(|v| v.is(st.library.as_deref())).and_then(|v| {
        let c = match st.collection.as_deref() {
            Some(c) => v.collection(c),
            None => v.collections.first().copied(),
        };
        Some((v, c?))
    });
    let Some((view, coll)) = found.map(|(v, c)| (v, Some(c))).or_else(|| views.first().map(|v| (v, v.collections.first().copied()))) else {
        app.ui.variables = Some(st);
        return;
    };
    st.library = view.id().map(str::to_string);
    st.collection = coll.map(|c| c.id.clone());
    let t = Tokens::get(ctx);
    let screen = ctx.content_rect();
    let (min, max) = limits(screen);
    let size = vec2(880.0_f32.min(screen.width() - 80.0), 480.0_f32.min(screen.height() - 120.0)).clamp(min, max);
    let mut open = true;
    let shown = egui::Window::new(tr("Local variables"))
        .id(window_id())
        .title_bar(false)
        .collapsible(false)
        .resizable(true)
        .default_size(size)
        .min_size(min)
        .max_size(max)
        // Pinned at its top-left corner, so dragging one edge leaves the opposite one in place;
        // it opens centred.
        .pivot(Align2::LEFT_TOP)
        .default_pos((screen.center() - size / 2.0).max(screen.min))
        .frame(egui::Frame::window(&ctx.global_style()).fill(t.panel).inner_margin(egui::Margin::same(0)))
        .show(ctx, |ui| {
            // The window's current size (its default until the user drags an edge or corner).
            let size = ui.available_size().max(min);
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            header(app, ui, &mut open);
            // The body below the 44-point header: what is left of the window (the table scrolls).
            let h = (size.y - 44.0).max(0.0);
            let top_down = egui::Layout::top_down(egui::Align::Min);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(SIDEBAR_W, h), top_down, |ui| sidebar(app, ui, &views, &doc.variables, &mut st));
                let (line, _) = ui.allocate_exact_size(vec2(1.0, h), Sense::hover());
                ui.painter().rect_filled(line, CornerRadius::ZERO, t.border);
                ui.allocate_ui_with_layout(vec2(size.x - SIDEBAR_W - 1.0, h), top_down, |ui| table(app, ui, view, &mut st));
            });
        });
    if let Some(r) = &shown {
        crate::motion::dialog(&r.response);
    }
    details(app, ctx, &doc.variables, &mut st);
    bulk_details(app, ctx, &doc.variables, &mut st);
    app.ui.variables = open.then_some(st);
}

/// The selected rows in table order, inherited variables included.
fn copy_selection(st: &Editor) -> Vec<String> {
    st.order.iter().filter(|id| st.selected.contains(id)).cloned().collect()
}

/// The menu row copying the variables `ids`.
fn copy_item(app: &mut FigApp, ui: &mut Ui, ids: impl FnOnce() -> Vec<String>) {
    if menu_item(ui, tr("Copy"), &crate::toolbar::pretty_shortcut("Cmd+C")) {
        copy_variables(app, &ids());
        ui.close();
    }
}

/// Copy this file's variables `ids` to the clipboard as text `variable.paste` reads, in this file
/// or another, saying so where links to other variables were left behind.
fn copy_variables(app: &mut FigApp, ids: &[String]) {
    let Some(r) = app.run("variable.copy", json!({"variables": ids})) else { return };
    let Some(text) = r["text"].as_str() else { return };
    let done = if r["flattened"].as_u64().unwrap_or(0) > 0 {
        trn("{n} variables copied; aliases and colour calculations as the values they show, not as links", ids.len(), &[])
    } else {
        trn("{n} variables copied", ids.len(), &[])
    };
    app.copy_with_notice(text, tr("Variables"), &done);
}

/// The editor window's id.
fn window_id() -> Id {
    Id::unique("variables_window")
}

/// Whether Cmd/Ctrl+C and Cmd/Ctrl+V go to the editor: something of it has the keyboard, or
/// nothing but the canvas has and the pointer is over it. A text field keeps its own copy and paste.
fn has_clipboard_keys(ctx: &Context) -> bool {
    let ours = |l: egui::LayerId| l.id == window_id();
    match ctx.memory(|m| m.focused()).filter(|_| crate::a11y::field_focused(ctx)) {
        Some(f) => egui::text_edit::TextEditState::load(ctx, f).is_none() && ctx.read_response(f).is_some_and(|r| ours(r.layer_id)),
        None => ctx.pointer_hover_pos().and_then(|p| ctx.layer_id_at(p)).is_some_and(ours),
    }
}

/// Cmd/Ctrl+C copies the selected variables, Cmd/Ctrl+V pastes copied ones into the focused
/// collection row, else the collection shown. Call before the canvas's shortcuts see the keys.
pub fn clipboard_keys(app: &mut FigApp, ctx: &Context) {
    let Some(st) = app.ui.variables.as_ref() else { return };
    if ctx.current_pass_index() > 0 || st.rename.is_some() || egui::Popup::is_any_open(ctx) || !has_clipboard_keys(ctx) {
        return;
    }
    // A focused row keeps the canvas's shortcuts from running: a paste is still undone from here.
    let focused = crate::a11y::field_focused(ctx);
    if focused && let Some((id, key, modifiers)) = crate::a11y::binding_pressed(ctx, &["edit.undo", "edit.redo"]) {
        ctx.input_mut(|i| i.consume_key(modifiers, key));
        crate::shortcuts::run_binding(app, id);
        return;
    }
    let chord = |e: &egui::Event, k: egui::Key| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.command);
    if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) && !st.selected.is_empty() {
        let ids = copy_selection(st);
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Copy) && !chord(e, egui::Key::C)));
        copy_variables(app, &ids);
        return;
    }
    let Some(text) = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None })) else {
        return;
    };
    // Other text over the window pastes onto the canvas as ever; a focused row has no use for it.
    if !focused && !reissbrett_engine::cmd::variables::is_copied_variables(&text) {
        return;
    }
    let row = ctx.memory(|m| m.focused()).and_then(|f| st.collection_rows.iter().find(|(id, _)| *id == f));
    let into = match row {
        Some((_, local)) => local.clone(),
        None => st.collection.clone().filter(|_| st.library.is_none()),
    };
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_)) && !chord(e, egui::Key::V)));
    paste_variables(app, into.as_deref(), &text);
}

/// Paste the copied variables `text` into this file's collection `into` and select them.
fn paste_variables(app: &mut FigApp, into: Option<&str>, text: &str) {
    if !reissbrett_engine::cmd::variables::is_copied_variables(text) {
        app.toast(tr("The clipboard holds no copied variables"));
        return;
    }
    let Some(into) = into else {
        app.toast(tr("Paste into a collection of this file: library collections are read-only"));
        return;
    };
    let Some(r) = app.run("variable.paste", json!({"collection": into, "variables": text})) else { return };
    let ids: Vec<String> = r["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
    if let Some(st) = app.ui.variables.as_mut() {
        // A group or search showing could hide the pasted rows.
        st.library = None;
        st.collection = Some(into.to_string());
        st.group = None;
        st.query.clear();
        st.anchor = ids.first().cloned();
        st.selected = ids;
    }
}

/// Paste from a menu brings no paste event: the clipboard is read, for the file and collection
/// it was asked in. The control channel never reads the user's clipboard.
fn paste_from_menu(app: &mut FigApp, into: String) {
    use crate::services::Picked;
    if app.control_synthetic {
        return;
    }
    app.start_pick(
        |services| {
            let read = services.clipboard_read_text();
            Box::pin(async move {
                Some(read.await.map_or_else(
                    |()| Picked::Unreadable(tr("Couldn't read the clipboard.").to_string()),
                    |text| Picked::Contents(String::new(), text.unwrap_or_default().into_bytes()),
                ))
            })
        },
        true,
        move |app, picked| match picked {
            Picked::Contents(_, text) => paste_variables(app, Some(&into), &String::from_utf8_lossy(&text)),
            Picked::Unreadable(why) => app.toast(why),
            Picked::Path(_) | Picked::Many(_) => {}
        },
    );
}

/// Draw the variables header: the title at the left, and the import/export/Close controls at the
/// right.
fn header(app: &mut FigApp, ui: &mut Ui, open: &mut bool) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    // Import and export, left of Close.
    let bar = Rect::from_min_max(pos2(r.max.x - 280.0, r.min.y + 10.0), pos2(r.max.x - 40.0, r.max.y - 10.0));
    let mut bar = ui.new_child(UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
    // The window uses zero item spacing. Keep Import and Export together with a smaller gap (#2246).
    bar.spacing_mut().item_spacing.x = 8.0;
    let export = widgets::button(&mut bar, tr("Export…"), false, true);
    crate::right::menu_popup(&export).show(|ui| {
        for (label, format) in [
            (tr("Variables JSON…"), "json"),
            (tr("Design tokens (DTCG)…"), "dtcg"),
            (tr("CSS custom properties…"), "css"),
            (tr("Dart constants for Flutter…"), "dart"),
        ] {
            if menu_item(ui, label, "") {
                export_dialog(app, format);
                ui.close();
            }
        }
    });
    if widgets::button(&mut bar, tr("Import…"), false, true).on_hover_text(tr("Add or update collections from a variables JSON")).clicked() {
        import_dialog(app, None);
    }
    ui.painter().text(pos2(r.min.x + 16.0, r.center().y), Align2::LEFT_CENTER, tr("Local variables"), semibold(13.0), t.text);
    if widgets::icon_button_at(
        ui,
        Id::unique("vars_close"),
        Rect::from_center_size(pos2(r.max.x - 22.0, r.center().y), vec2(24.0, 24.0)),
        Icon::Close,
        tr("Close"),
    ) {
        *open = false;
    }
    ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, t.border));
}

/// Export this file's collections through a save dialog, or as a download where the platform has
/// no save dialogs (the browser).
pub(crate) fn export_dialog(app: &mut FigApp, format: &str) {
    // Design tokens files are named `.tokens.json`, as the DTCG format suggests.
    let (kind, ext) = if format == "dtcg" { ("tokens", "json") } else { ("variables", format) };
    let name = app
        .session
        .doc()
        .map(|d| format!("{}.{kind}.{ext}", reissbrett_engine::cmd::file::slug_file_name(&d.name)))
        .unwrap_or_else(|_| format!("{kind}.{ext}"));
    if app.services.downloads() {
        let Some(r) = app.run("variable.export", json!({"format": format})) else { return };
        let text = r["text"].as_str().unwrap_or_default();
        if app.services.download(&name, text.as_bytes()) {
            app.toast(trf("Exported {file}", &[("file", &name)]));
        } else {
            app.toast(tr("Couldn't download the variables"));
        }
        return;
    }
    let format = format.to_owned();
    let ext = ext.to_owned();
    app.pick_save(tr("Export variables"), &name, &[&ext], move |app, p| {
        if app.run("variable.export", json!({"format": format, "path": p.to_string_lossy()})).is_some() {
            let file = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            app.toast(trf("Exported {file}", &[("file", &file)]));
        }
    });
}

/// Import a variables JSON picked in an open dialog, into one mode where `into` names a collection
/// and its mode.
fn import_dialog(app: &mut FigApp, into: Option<(String, String)>) {
    app.pick_file(tr("Import variables"), &["json"], true, move |app, file| {
        // A path, or the file's text where the platform has no paths (the browser).
        let variables = match file["data"].as_str() {
            Some(data) => {
                use base64::Engine as _;
                let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default();
                match serde_json::from_slice::<Value>(&bytes) {
                    Ok(v) => v,
                    Err(e) => return app.show_error(format!("variable.import: variables: {e}")),
                }
            }
            None => file["path"].clone(),
        };
        let mut params = json!({"variables": variables});
        if let Some((collection, mode)) = &into {
            params["collection"] = json!(collection);
            params["mode"] = json!(mode);
        }
        let Some(r) = app.run("variable.import", params) else { return };
        let (added, updated) = (r["variables"].as_u64().unwrap_or(0), r["updated"].as_u64().unwrap_or(0));
        let skipped = r["warnings"].as_array().map_or(0, Vec::len);
        let mut msg = trn("Imported {n} new variables, updated {updated}", added as usize, &[("updated", &updated)]);
        if into.is_some() && skipped > 0 {
            // Into one mode the reasons matter (a type that clashes, a mode the file lacks): name them.
            let why: Vec<&str> = r["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3).collect();
            msg = format!("{msg}. {}", why.join("; "));
        } else if skipped > 0 {
            msg = format!("{msg} {}", trn("({n} warnings: some entries were skipped)", skipped, &[]));
        }
        app.toast(msg);
    });
}

/// Extend collection `c` (of library `lib`, else of this file) and show the new collection.
fn extend(app: &mut FigApp, lib: Option<&str>, c: &str, st: &mut Editor) {
    let run = match lib {
        Some(lib) => app.run("library.extendCollection", json!({"library": lib, "collection": c})),
        None => app.run("variable.extendCollection", json!({"collection": c})),
    };
    if let Some(id) = run.and_then(|r| r["id"].as_str().map(str::to_string)) {
        st.library = None;
        st.collection = Some(id);
        st.group = None;
        st.query.clear();
    }
}

/// Stable egui id for the rename field of a `Rename` target.
fn rename_id(target: &Rename) -> Id {
    Id::unique(("var_rename", target))
}

/// Start renaming `target`. The field isn't drawn yet (a new collection, mode or variable shows next
/// frame), and focusing it now would put a node that isn't there in the screen reader tree, which
/// AccessKit aborts on (#224): the field takes the focus when drawn.
fn start_rename(st: &mut Editor, target: Rename) {
    st.rename = Some(target);
    st.rename_start = true;
}

/// The inline editor of a rename in progress: the new name once committed. The rename ends when
/// the editor closes.
fn rename_field(ui: &mut Ui, st: &mut Editor, target: &Rename, value: &str, rect: Rect, font: egui::FontId) -> Option<String> {
    let start = std::mem::take(&mut st.rename_start);
    let (out, open) = widgets::rename_field(ui, rename_id(target), value, rect, font, start);
    if !open {
        st.rename = None;
    }
    out
}

/// The first of `base`, `base 2`, `base 3`… that `taken` doesn't hold.
pub(crate) fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..10_000).map(|k| if k == 1 { base.to_string() } else { format!("{base} {k}") }).find(|n| !taken(n)).unwrap_or_else(|| base.to_string())
}

/// Draw the collections sidebar with library headings, collection rows and a create-collection
/// button.
fn sidebar(app: &mut FigApp, ui: &mut Ui, views: &[View], local: &Variables, st: &mut Editor) {
    let t = Tokens::get(ui.ctx());
    let (hr, _) = ui.allocate_exact_size(vec2(SIDEBAR_W, 40.0), Sense::hover());
    ui.painter().text(pos2(hr.min.x + 16.0, hr.center().y), Align2::LEFT_CENTER, tr("Collections"), semibold(11.0), t.text_secondary);
    if widgets::icon_button_at(
        ui,
        Id::unique("vars_add_coll"),
        Rect::from_center_size(pos2(hr.max.x - 20.0, hr.center().y), vec2(24.0, 24.0)),
        Icon::Plus,
        tr("Create collection"),
    ) {
        create_collection(app, local, st);
    }
    st.collection_rows.clear();
    egui::ScrollArea::vertical().id_salt("vars_collections").auto_shrink([false, false]).show(ui, |ui| {
        for view in views {
            if let Some((_, name)) = view.library
                && !view.collections.is_empty()
            {
                library_title(ui, name);
            }
            for c in &view.collections {
                collection_row(app, ui, view, c, st);
            }
        }
    });
}

/// A library's heading in the sidebar: its collections follow, read-only.
fn library_title(ui: &mut Ui, name: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(8.0);
    let (r, resp) = ui.allocate_exact_size(vec2(SIDEBAR_W, 26.0), Sense::hover());
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(12.0, 12.0)), Icon::Library, t.icon_secondary);
    let name_r = Rect::from_min_max(pos2(r.min.x + 34.0, r.min.y), pos2(r.max.x - 8.0, r.max.y));
    ui.painter().with_clip_rect(name_r).text(name_r.left_center(), Align2::LEFT_CENTER, name, semibold(11.0), t.text_secondary);
    resp.on_hover_text(tr("Library: its variables are read-only here; edit them in the library file and publish it"));
}

/// One collection in the sidebar (with its groups while selected).
fn collection_row(app: &mut FigApp, ui: &mut Ui, view: &View, c: &Collection, st: &mut Editor) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(SIDEBAR_W, 30.0), Sense::hover());
    // An id of its own, so the row keeps the keyboard while the list above it changes.
    let id = Id::unique(("var_collection", view.id(), &c.id));
    let resp = ui.interact(r, id, Sense::click());
    crate::a11y::named_button(&resp, &c.name);
    st.collection_rows.push((id, view.editable().then(|| c.id.clone())));
    let r = r.shrink2(vec2(8.0, 1.0));
    let selected = view.is(st.library.as_deref()) && st.collection.as_deref() == Some(c.id.as_str());
    crate::anim::state_wash(ui, &resp, selected, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.selected_row, t.hover);
    let target = Rename::Collection(c.id.clone());
    let count = view.in_collection(&c.id).count();
    ui.painter().text(pos2(r.max.x - 8.0, r.center().y), Align2::RIGHT_CENTER, count.to_string(), regular(11.0), t.text_tertiary);
    let indent = if view.editable() { 8.0 } else { 26.0 };
    let name_r = Rect::from_min_max(pos2(r.min.x + indent, r.min.y + 4.0), pos2(r.max.x - 32.0, r.max.y - 4.0));
    if view.editable() && st.rename.as_ref() == Some(&target) {
        if let Some(name) = rename_field(ui, st, &target, &c.name, name_r, regular(11.0)) {
            app.run("variable.renameCollection", json!({"collection": c.id, "name": name}));
        }
    } else {
        let font = if selected { semibold(11.0) } else { regular(11.0) };
        ui.painter().with_clip_rect(name_r).text(name_r.left_center(), Align2::LEFT_CENTER, &c.name, font, t.text);
    }
    if resp.clicked() {
        if !selected {
            st.group = None;
            st.query.clear();
        }
        st.library = view.id().map(str::to_string);
        st.collection = Some(c.id.clone());
    }
    if view.editable() && resp.double_clicked() {
        start_rename(st, target.clone());
    }
    // A library's collections only extend; this file's also rename and delete.
    crate::right::context_popup(&resp).show(|ui| {
        if view.editable() && menu_item(ui, tr("Rename"), "") {
            start_rename(st, target.clone());
            ui.close();
        }
        if menu_item(ui, tr("Extend collection"), "") {
            extend(app, view.id(), &c.id, st);
            ui.close();
        }
        if view.editable() {
            if menu_item(ui, tr("Paste"), &crate::toolbar::pretty_shortcut("Cmd+V")) {
                paste_from_menu(app, c.id.clone());
                ui.close();
            }
            sort_items(app, ui, json!({"collection": c.id}));
        }
        if view.editable() && menu_item(ui, tr("Delete collection"), "") {
            app.run("variable.deleteCollection", json!({"collection": c.id}));
            ui.close();
        }
    });
    if selected {
        group_rows(app, ui, view, c, st);
    }
}

/// Every group path in `names` with its ancestors ("a/b/c" → "a", "a/b"), sorted.
fn groups<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let mut path = group_of(name);
        while !path.is_empty() {
            if !out.iter().any(|g| g == path) {
                out.push(path.to_string());
            }
            path = group_of(path);
        }
    }
    out.sort();
    out
}

/// "All variables" and the collection's groups (indented by depth): picking one filters the
/// table; this file's groups can be renamed (every variable in them follows) or deleted.
fn group_rows(app: &mut FigApp, ui: &mut Ui, view: &View, coll: &Collection, st: &mut Editor) {
    let t = Tokens::get(ui.ctx());
    let members: Vec<&Variable> = view.in_collection(&coll.id).collect();
    let names: Vec<&str> = members.iter().map(|v| v.name.as_str()).collect();
    let list = groups(names.iter().copied());
    if list.is_empty() {
        return;
    }
    let rows = std::iter::once(None).chain(list.iter().map(Some));
    for g in rows {
        let (r, resp) = ui.allocate_exact_size(vec2(SIDEBAR_W, 26.0), Sense::click());
        let r = r.shrink2(vec2(8.0, 0.0));
        let on = st.group.as_ref() == g;
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
        } else {
            crate::anim::ring(ui, &resp, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), Stroke::new(1.0, t.border));
        }
        let depth = g.map_or(0, |g| g.matches('/').count());
        let x = r.min.x + 20.0 + depth as f32 * 12.0;
        let label = g.map_or(tr("All variables"), |g| g.rsplit('/').next().unwrap_or(g));
        let count = names.iter().filter(|n| g.is_none_or(|g| n.starts_with(&format!("{g}/")))).count();
        ui.painter().text(pos2(r.max.x - 8.0, r.center().y), Align2::RIGHT_CENTER, count.to_string(), regular(10.0), t.text_tertiary);
        let name_r = Rect::from_min_max(pos2(x, r.min.y + 3.0), pos2(r.max.x - 28.0, r.max.y - 3.0));
        let Some(g) = g else {
            ui.painter().text(name_r.left_center(), Align2::LEFT_CENTER, label, regular(11.0), t.text_secondary);
            if resp.clicked() {
                st.group = None;
            }
            continue;
        };
        let target = Rename::Group(coll.id.clone(), g.clone());
        if view.editable() && st.rename.as_ref() == Some(&target) {
            if let Some(new) = rename_field(ui, st, &target, label, name_r, regular(11.0)) {
                rename_group(app, &members, g, &new, st);
            }
        } else {
            ui.painter().with_clip_rect(name_r).text(name_r.left_center(), Align2::LEFT_CENTER, label, regular(11.0), t.text);
        }
        if resp.clicked() {
            st.group = Some(g.clone());
        }
        if !view.editable() {
            continue;
        }
        if resp.double_clicked() {
            start_rename(st, target.clone());
        }
        crate::right::context_popup(&resp).show(|ui| {
            if menu_item(ui, tr("Rename group"), "") {
                start_rename(st, target.clone());
                ui.close();
            }
            if menu_item(ui, tr("Duplicate group"), "") {
                duplicate_group(app, &members, &list, g);
                ui.close();
            }
            sort_items(app, ui, json!({"collection": coll.id, "group": g}));
            if menu_item(ui, tr("Delete group"), "") {
                let steps: Vec<serde_json::Value> = members
                    .iter()
                    .filter(|v| v.name.starts_with(&format!("{g}/")))
                    .map(|v| json!({"command": "variable.delete", "params": {"variable": v.id}}))
                    .collect();
                app.run("command.batch", json!({"label": "Delete group", "commands": steps}));
                if st.group.as_ref().is_some_and(|s| s == g || s.starts_with(&format!("{g}/"))) {
                    st.group = None;
                }
                ui.close();
            }
        });
    }
}

/// What renaming group `g` (of the variables `members`) to `new` does: the group's new path and
/// each moved variable's (id, new name). `new` replaces the group's last part; a `/` in it nests
/// the group, as in Figma ("Palette/Orange" puts it in a group Palette, made if there is none).
/// Each part is trimmed and empty parts are dropped. The renames come deepest name first, so a
/// variable moving into the group's own new path ("Orange" to "Orange/Warm") never takes a name
/// another moved variable still holds. None when nothing changes.
fn group_renames(members: &[&Variable], g: &str, new: &str) -> Option<(String, Vec<(String, String)>)> {
    let new = new.split('/').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/");
    if new.is_empty() {
        return None;
    }
    let renamed = match g.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{new}"),
        None => new,
    };
    if renamed == g {
        return None;
    }
    let prefix = format!("{g}/");
    let mut moved: Vec<(&Variable, &str)> = members.iter().filter_map(|v| Some((*v, v.name.strip_prefix(&prefix)?))).collect();
    // A longer name can only be one a shorter one moves to: rename those out of the way first.
    moved.sort_by_key(|(_, rest)| std::cmp::Reverse(rest.len()));
    Some((renamed.clone(), moved.into_iter().map(|(v, rest)| (v.id.clone(), format!("{renamed}/{rest}"))).collect()))
}

/// Rename group `g` of a collection (its variables `members`) to `new` (see [`group_renames`]):
/// every variable under it moves along, in one undo step.
fn rename_group(app: &mut FigApp, members: &[&Variable], g: &str, new: &str, st: &mut Editor) {
    let Some((renamed, moves)) = group_renames(members, g, new) else {
        return;
    };
    let steps: Vec<serde_json::Value> =
        moves.iter().map(|(id, name)| json!({"command": "variable.update", "params": {"variable": id, "name": name}})).collect();
    let prefix = format!("{g}/");
    if app.run("command.batch", json!({"label": "Rename group", "commands": steps})).is_some()
        && st.group.as_deref().is_some_and(|s| s == g || s.starts_with(&prefix))
    {
        st.group = st.group.as_ref().map(|s| format!("{renamed}{}", &s[g.len()..]));
    }
}

/// Copy group `g` (its variables `members`, every mode, scope and setting) as the group named
/// after it plus " 2" (the next free number among the collection's groups `list`), in one undo
/// step. Each copy is `variable.duplicate` then a rename; an alias keeps pointing at its target.
fn duplicate_group(app: &mut FigApp, members: &[&Variable], list: &[String], g: &str) {
    let (parent, leaf) = g.rsplit_once('/').map_or(("", g), |(p, l)| (p, l));
    let leaf = unique(leaf, |n| {
        let full = if parent.is_empty() { n.to_string() } else { format!("{parent}/{n}") };
        full == g || list.contains(&full) || members.iter().any(|v| v.name.starts_with(&format!("{full}/")))
    });
    let copy = if parent.is_empty() { leaf } else { format!("{parent}/{leaf}") };
    let prefix = format!("{g}/");
    let mut steps: Vec<serde_json::Value> = Vec::new();
    for (k, v) in members.iter().filter(|v| v.name.starts_with(&prefix)).enumerate() {
        let tag = format!("copy{k}");
        steps.push(json!({"command": "variable.duplicate", "params": {"variable": v.id}, "as": tag}));
        steps.push(
            json!({"command": "variable.update", "params": {"variable": {"$ref": tag}, "name": format!("{copy}/{}", &v.name[prefix.len()..])}}),
        );
    }
    app.run("command.batch", json!({"label": "Duplicate group", "commands": steps}));
}

/// Sort by name, A to Z and Z to A, menu items for the variables `scope` names (`variable.sort`'s
/// collection and group).
fn sort_items(app: &mut FigApp, ui: &mut Ui, scope: Value) {
    for (label, descending) in [(tr_noop("Sort A to Z"), false), (tr_noop("Sort Z to A"), true)] {
        if menu_item(ui, tr(label), "") {
            let mut p = scope.clone();
            p["descending"] = json!(descending);
            app.run("variable.sort", p);
            ui.close();
        }
    }
}

/// The `variable.move` params that move `v` one row up (or `down`) past its neighbour among the
/// table's rows of its group; None at the group's end.
fn step_move(view: &View, coll: &Collection, st: &Editor, v: &Variable, down: bool) -> Option<Value> {
    let g = group_of(&v.name);
    let rows: Vec<&str> = st.order.iter().filter(|id| view.vars.get_by_id(id).is_some_and(|x| group_of(&x.name) == g)).map(String::as_str).collect();
    let i = rows.iter().position(|id| *id == v.id)?;
    // One row up is the gap before the row above; one down, the gap after the row below.
    let gap = if down { i + 2 } else { i.checked_sub(1)? };
    let storage: Vec<&str> = view.in_collection(&coll.id).map(|x| x.id.as_str()).collect();
    reorder_params(&storage, &rows, &v.id, gap)
}

/// The `variable.move` params that put variable `from` into gap `gap` of `rows` (the ids the table
/// shows for its group, top to bottom; gap 0 is above the first row, `rows.len()` below the last).
/// `storage` is the collection's variables in their stored order: below the last row means before
/// whatever follows that row there, else last. None when the gap is where `from` already is (right
/// above or below it) or is not one of the rows' gaps.
fn reorder_params(storage: &[&str], rows: &[&str], from: &str, gap: usize) -> Option<Value> {
    let i = rows.iter().position(|r| *r == from)?;
    if gap == i || gap == i + 1 || gap > rows.len() {
        return None;
    }
    let before = match rows.get(gap) {
        Some(next) => Some(*next),
        None => {
            let at = storage.iter().position(|s| Some(s) == rows.last())?;
            storage.get(at + 1).copied()
        }
    };
    Some(json!({"variables": [from], "before": before}))
}

/// The gap (rows above it) a row dragged to `p` would be dropped in among `rows` (top to bottom);
/// None outside the rows, with half a row of slack above and below.
fn gap_at(rows: &[Rect], p: egui::Pos2) -> Option<usize> {
    let (first, last) = (rows.first()?, rows.last()?);
    let slack = first.height().min(last.height()) / 2.0;
    let area = Rect::from_min_max(pos2(first.min.x.min(last.min.x), first.min.y - slack), pos2(first.max.x.max(last.max.x), last.max.y + slack));
    area.contains(p).then(|| rows.iter().filter(|r| r.center().y < p.y).count())
}

fn create_collection(app: &mut FigApp, vars: &Variables, st: &mut Editor) {
    let name = unique("Collection", |n| vars.collections.iter().any(|c| c.name == n));
    if let Some(id) =
        app.run("variable.createCollection", json!({"name": name, "modes": ["Mode 1"]})).and_then(|r| r["id"].as_str().map(str::to_string))
    {
        st.library = None;
        st.collection = Some(id.clone());
        st.group = None;
        start_rename(st, Rename::Collection(id));
    }
}

/// The group part of a variable name ("space/md" → "space"; "" when ungrouped).
fn group_of(name: &str) -> &str {
    name.rsplit_once('/').map(|(g, _)| g).unwrap_or("")
}

/// Draw the variables table for the selected collection: search, library/extended notes,
/// grouped rows, mode columns and the create-variable row when editable.
fn table(app: &mut FigApp, ui: &mut Ui, view: &View, st: &mut Editor) {
    let t = Tokens::get(ui.ctx());
    // A sidebar click this frame picked another source: shown next frame.
    if !view.is(st.library.as_deref()) {
        ui.ctx().request_repaint();
        return;
    }
    let Some(coll) = st.collection.as_deref().and_then(|c| view.collection(c)) else {
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                widgets::label(
                    ui,
                    tr("Variables store reusable values (colours, numbers, strings, booleans) with modes such as Light and Dark."),
                    t.text_secondary,
                );
                ui.add_space(12.0);
                if widgets::button(ui, tr("Create collection"), true, true).clicked() {
                    create_collection(app, view.vars, st);
                }
            });
        });
        return;
    };
    toolbar(app, ui, view, coll, st);
    let q = st.query.trim().to_lowercase();
    let in_group = |v: &Variable| st.group.as_ref().is_none_or(|g| v.name.starts_with(&format!("{g}/")));
    let mut list: Vec<&Variable> =
        view.in_collection(&coll.id).filter(|v| in_group(v) && (q.is_empty() || v.name.to_lowercase().contains(&q))).collect();
    list.sort_by(|a, b| group_of(&a.name).cmp(group_of(&b.name)));
    st.order = list.iter().map(|v| v.id.clone()).collect();
    let order = st.order.clone();
    st.selected.retain(|id| order.contains(id));
    // Escape ends a drag first, leaving the order as it was (and goes no further).
    if st.drag.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        st.drag = None;
    }
    // Escape clears the selection (unless a field has the keyboard).
    if !st.selected.is_empty()
        && st.rename.is_none()
        && !crate::a11y::field_focused(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        st.selected.clear();
    }
    // Alt+Up / Alt+Down move the one selected variable past its neighbour in its group.
    if let [id] = st.selected.as_slice()
        && view.editable()
        && st.rename.is_none()
        && !crate::a11y::field_focused(ui.ctx())
        && let Some(v) = view.vars.get_by_id(id)
    {
        let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown));
        let up = !down && ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp));
        if (up || down)
            && let Some(p) = step_move(view, coll, st, v, down)
        {
            app.run("variable.move", p);
        }
    }
    let grid = Grid::new(ui.available_width(), coll.modes.len());
    egui::ScrollArea::both().id_salt("vars_table").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        header_row(app, ui, view, coll, st, grid);
        let mut group: Option<&str> = None;
        let mut rows: Vec<(String, Rect)> = Vec::new();
        for v in &list {
            let g = group_of(&v.name);
            if group != Some(g) {
                group = Some(g);
                if !g.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(grid.width, 28.0), Sense::hover());
                    ui.painter().text(pos2(r.min.x + 16.0, r.center().y + 2.0), Align2::LEFT_CENTER, g, semibold(11.0), t.text_secondary);
                }
            }
            let at = var_row(app, ui, view, coll, v, st, grid);
            rows.push((v.id.clone(), at));
        }
        if list.is_empty() {
            let text = if q.is_empty() { tr("No variables yet") } else { tr("No matching variables") };
            let (r, _) = ui.allocate_exact_size(vec2(grid.width, ROW_H), Sense::hover());
            ui.painter().text(pos2(r.min.x + 16.0, r.center().y), Align2::LEFT_CENTER, text, regular(11.0), t.text_secondary);
        }
        finish_drag(app, ui, view, coll, st, &rows);
        if view.editable() {
            // A click on the empty space below the rows clears the selection.
            let (_, empty) = ui.allocate_exact_size(vec2(grid.width, ui.available_height().max(24.0)), Sense::click());
            if empty.clicked() {
                st.selected.clear();
            }
        }
    });
}

/// The bar above the table: search, the order menu (this file's collections) and, at the right,
/// Create variable; for a library collection its Extend button and a note that it is read-only.
fn toolbar(app: &mut FigApp, ui: &mut Ui, view: &View, coll: &Collection, st: &mut Editor) {
    let t = Tokens::get(ui.ctx());
    let (bar_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let h = widgets::FIELD_H;
    // The search field takes what the order menu and Create variable leave (at most 220).
    let search_w = (bar_rect.width() - 16.0 - 8.0 - 120.0 - 16.0 - 130.0).clamp(100.0, 220.0);
    let field = Rect::from_min_size(pos2(bar_rect.min.x + 16.0, bar_rect.center().y - h / 2.0), vec2(search_w, h));
    let search = widgets::search_box(ui, field, Id::unique("vars_search"), &mut st.query, tr("Search"));
    crate::a11y::text(&search, tr("Search"), &st.query);
    let mut left = field.max.x;
    if view.editable() {
        let sort_rect = Rect::from_min_size(pos2(field.max.x + 8.0, field.min.y), vec2(120.0, h));
        left = sort_rect.max.x;
        let mut sort_ui = ui.new_child(UiBuilder::new().max_rect(sort_rect));
        let sort = widgets::dropdown(&mut sort_ui, tr("Manual order"), sort_rect.width(), None);
        crate::right::menu_popup(&sort).show(|ui| {
            // The order is the stored one, changed by dragging rows (or Alt+Up and Alt+Down); a
            // sort rewrites it once, as one undo step, and is not a mode that stays on.
            crate::right::menu_check(ui, true, tr("Manual order"), "");
            let scope = match &st.group {
                Some(g) => json!({"collection": coll.id, "group": g}),
                None => json!({"collection": coll.id}),
            };
            sort_items(app, ui, scope);
        });
    }
    let note = Rect::from_min_max(pos2(left + 16.0, bar_rect.min.y + 8.0), pos2(bar_rect.max.x - 16.0, bar_rect.max.y - 8.0));
    let mut bar = ui.new_child(UiBuilder::new().max_rect(note).layout(egui::Layout::right_to_left(egui::Align::Center)));
    let text = match (view.library, coll.extends.as_deref().and_then(|p| view.vars.collection_by_id(p))) {
        (Some((lib, name)), _) => {
            let tip = tr("A collection of this file with these modes and variables: override their values per mode and add variables of its own");
            if widgets::button(&mut bar, tr("Extend collection"), false, true).on_hover_text(tip).clicked() {
                extend(app, Some(lib), &coll.id, st);
            }
            bar.add_space(8.0);
            Some(trf("From the library \"{name}\": read-only", &[("name", &name)]))
        }
        (None, parent) => {
            let create = widgets::button(&mut bar, tr("+ Create variable"), true, true);
            create_menu(app, &create, view, coll, st);
            bar.add_space(8.0);
            parent.map(|parent| trf("Extends \"{name}\": overridden values are marked", &[("name", &parent.name)]))
        }
    };
    if let Some(text) = text {
        bar.add(egui::Label::new(egui::RichText::new(text).font(regular(11.0)).color(t.text_secondary)).truncate());
    }
}

/// The menu of Create variable: one entry per type, the new variable made in the group shown and
/// named in its row.
fn create_menu(app: &mut FigApp, create: &egui::Response, view: &View, coll: &Collection, st: &mut Editor) {
    crate::right::menu_popup(create).show(|ui| {
        for kind in TYPES {
            let label = match kind {
                // The English label also names the new variable (document content).
                VariableType::Color => tr_noop("Color"),
                VariableType::Number => tr_noop("Number"),
                VariableType::String => tr_noop("String"),
                VariableType::Boolean => tr_noop("Boolean"),
            };
            if menu_item(ui, tr(label), "") {
                // Made in the group shown, so the table showing it lists it.
                let base = st.group.as_ref().map_or_else(|| label.to_string(), |g| format!("{g}/{label}"));
                let name = unique(&base, |n| view.in_collection(&coll.id).any(|v| v.name == n));
                let params = json!({"collection": coll.id, "name": name, "type": kind.id()});
                if let Some(id) = app.run("variable.create", params).and_then(|r| r["id"].as_str().map(str::to_string)) {
                    st.query.clear();
                    start_rename(st, Rename::Variable(id));
                }
                ui.close();
            }
        }
    });
}

/// While a row is dragged: the line where it would land (only among the rows of its own group: a
/// variable's group is its name, so another group's place would not show), a ghost with its name and
/// the Escape hint following the pointer; on release the move, as `variable.move` (one undo step).
fn finish_drag(app: &mut FigApp, ui: &mut Ui, view: &View, coll: &Collection, st: &mut Editor, rows: &[(String, Rect)]) {
    let Some(from) = st.drag.clone() else { return };
    let Some(dragged) = view.vars.get_by_id(&from) else {
        st.drag = None;
        return;
    };
    let (pos, released, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_released(), i.pointer.primary_down()));
    let g = group_of(&dragged.name);
    let same: Vec<&(String, Rect)> = rows.iter().filter(|(id, _)| view.vars.get_by_id(id).is_some_and(|x| group_of(&x.name) == g)).collect();
    let rects: Vec<Rect> = same.iter().map(|(_, r)| *r).collect();
    let ids: Vec<&str> = same.iter().map(|(id, _)| id.as_str()).collect();
    let storage: Vec<&str> = view.in_collection(&coll.id).map(|x| x.id.as_str()).collect();
    let target = pos.and_then(|p| gap_at(&rects, p)).and_then(|gap| reorder_params(&storage, &ids, &from, gap).map(|params| (gap, params)));
    let t = Tokens::get(ui.ctx());
    if let (Some((gap, _)), Some(first), Some(last)) = (&target, rects.first(), rects.last()) {
        let y = rects.get(*gap).map_or(last.max.y, |r| r.min.y);
        widgets::insertion_line(ui.painter(), first.min.x + 12.0, first.max.x, y);
    }
    if let Some(p) = pos {
        let name = dragged.name.rsplit('/').next().unwrap_or(&dragged.name).to_string();
        let galley = ui.painter().layout_no_wrap(name, regular(widgets::CONTROL_FONT), t.text);
        widgets::drag_ghost(ui.ctx(), p, galley);
        let hint = ui.painter().layout_no_wrap(tr("Esc to cancel").to_string(), regular(11.0), t.text_secondary);
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("vars_drag_hint"));
        let painter = ui.ctx().layer_painter(layer);
        let r = Rect::from_min_size(p + vec2(14.0, 40.0), hint.size() + vec2(16.0, 8.0));
        painter.rect_filled(r, CornerRadius::same(widgets::FIELD_RADIUS), t.panel);
        painter.rect_stroke(r, CornerRadius::same(widgets::FIELD_RADIUS), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
        painter.galley(r.min + vec2(8.0, 4.0), hint, t.text_secondary);
    }
    if released {
        if let Some((_, params)) = target {
            app.run("variable.move", params);
        }
        st.drag = None;
    } else if !down {
        // The release happened where this table wasn't drawn: the drag is over.
        st.drag = None;
    }
}

/// A context menu that the keyboard opens too (Shift+F10 on the focused control), below it. Then the
/// menu takes the keyboard and gives it back to the control when it closes (a window keeps egui's own
/// keyboard handling, so [`crate::a11y::popup`] doesn't reach here).
fn keyboard_context_popup(ui: &Ui, resp: &egui::Response) -> crate::right::Menu {
    let id = egui::Popup::default_response_id(resp);
    // Opened from the keyboard: true until the menu has it, then false until the control has it back.
    let key = id.with("keyboard");
    let mut state = ui.data(|d| d.get_temp::<bool>(key));
    if resp.has_focus()
        && let Some((_, pressed, modifiers)) = crate::a11y::binding_pressed(ui.ctx(), &["view.contextMenu"])
    {
        ui.input_mut(|i| i.consume_key(modifiers, pressed));
        egui::Popup::open_id(ui.ctx(), id);
        state = Some(true);
        ui.ctx().request_repaint();
    } else if egui::Popup::is_id_open(ui.ctx(), id) {
        if state == Some(true)
            && let Some(first) = crate::a11y::first_in(ui.ctx(), egui::LayerId::new(egui::Order::Foreground, id))
        {
            ui.memory_mut(|m| m.request_focus(first));
            state = Some(false);
            ui.ctx().request_repaint();
        }
    } else if state.take().is_some() && ui.memory(|m| m.focused()).is_none() {
        resp.request_focus();
    }
    ui.data_mut(|d| match state {
        Some(v) => {
            d.insert_temp(key, v);
        }
        None => d.remove::<bool>(key),
    });
    let menu = crate::right::context_popup(resp);
    // Opened by the pointer the menu stays where it was pressed.
    if resp.secondary_clicked() || egui::Popup::position_of_id(ui.ctx(), id).is_some() { menu } else { menu.at(resp.rect.left_bottom()) }
}

/// Draw a collection's mode header row with rename, duplicate, reorder and delete actions
/// and an add-mode button when the collection is editable and not extended.
fn header_row(app: &mut FigApp, ui: &mut Ui, view: &View, coll: &Collection, st: &mut Editor, grid: Grid) {
    let t = Tokens::get(ui.ctx());
    // An extended collection has the modes of the one it extends.
    let editable = view.editable() && coll.extends.is_none();
    let (r, _) = ui.allocate_exact_size(vec2(grid.width, ROW_H), Sense::hover());
    ui.painter().text(pos2(r.min.x + NAME_X, r.center().y), Align2::LEFT_CENTER, tr("Name"), regular(widgets::CONTROL_FONT), t.text_secondary);
    for (i, m) in coll.modes.iter().enumerate() {
        // The same rectangle as the value inputs below, so a mode's name sits over its values.
        let cell = grid.cell(r, i);
        let target = Rename::Mode(coll.id.clone(), m.id.clone());
        if editable && st.rename.as_ref() == Some(&target) {
            if let Some(name) = rename_field(ui, st, &target, &m.name, cell.shrink2(vec2(4.0, 2.0)), regular(11.0)) {
                app.run("variable.renameMode", json!({"collection": coll.id, "mode": m.id, "name": name}));
            }
            continue;
        }
        let name_pos = pos2(cell.min.x + widgets::INSET, cell.center().y);
        let name_w = cell.width() - 2.0 * widgets::INSET;
        let font = regular(widgets::CONTROL_FONT);
        if !view.editable() {
            let shown = widgets::elide_font(ui, &m.name, name_w, font.clone());
            ui.painter().text(name_pos, Align2::LEFT_CENTER, shown, font, t.text_secondary);
            continue;
        }
        let resp = ui.interact(cell, Id::unique(("vars_mode", &m.id)), Sense::click());
        crate::anim::wash(ui, &resp, cell, CornerRadius::same(widgets::FIELD_RADIUS), t.hover);
        let shown = widgets::elide_font(ui, &m.name, name_w, font.clone());
        ui.painter().text(name_pos, Align2::LEFT_CENTER, shown, font, t.text_secondary);
        crate::a11y::named_button(&resp, &m.name);
        if editable && resp.double_clicked() {
            start_rename(st, target.clone());
        }
        keyboard_context_popup(ui, &resp).show(|ui| {
            if menu_item(ui, tr("Import into this mode…"), "") {
                import_dialog(app, Some((coll.id.clone(), m.id.clone())));
                ui.close();
            }
            if !editable {
                return;
            }
            if menu_item(ui, tr("Rename mode"), "") {
                start_rename(st, target.clone());
                ui.close();
            }
            if menu_item(ui, tr("Duplicate mode"), "") {
                let name = unique(&format!("{} copy", m.name), |n| coll.modes.iter().any(|x| x.name == n));
                let made = app.run("variable.addMode", json!({"collection": coll.id, "name": name, "from": m.id}));
                if let Some(id) = made.and_then(|r| r["id"].as_str().map(str::to_string)) {
                    start_rename(st, Rename::Mode(coll.id.clone(), id));
                }
                ui.close();
            }
            // The default mode is the first column: moving a column changes it.
            let last = coll.modes.len() - 1;
            for (show, label, to) in [
                (i > 0, tr_noop("Set as default"), 0),
                (i > 0, tr_noop("Move column left"), i.saturating_sub(1)),
                (i < last, tr_noop("Move column right"), i + 1),
            ] {
                if show && menu_item(ui, tr(label), "") {
                    app.run("variable.moveMode", json!({"collection": coll.id, "mode": m.id, "to": to}));
                    ui.close();
                }
            }
            if coll.modes.len() > 1 && menu_item(ui, tr("Delete mode"), "") {
                app.run("variable.removeMode", json!({"collection": coll.id, "mode": m.id}));
                ui.close();
            }
        });
    }
    let x = grid.mode_x(r.min.x, coll.modes.len());
    if editable
        && widgets::icon_button_at(
            ui,
            Id::unique("vars_add_mode"),
            Rect::from_center_size(pos2(x + 14.0, r.center().y), vec2(24.0, 24.0)),
            Icon::Plus,
            tr("Add mode"),
        )
    {
        let name = unique("Mode", |n| coll.modes.iter().any(|m| m.name == n));
        if let Some(id) = app.run("variable.addMode", json!({"collection": coll.id, "name": name})).and_then(|r| r["id"].as_str().map(str::to_string))
        {
            start_rename(st, Rename::Mode(coll.id.clone(), id));
        }
    }
    ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, t.border));
}

/// One variable's row: the drag handle slot, the type marker, the name and a value input per mode,
/// every one at the column positions of `grid`. Returns the row's rectangle.
fn var_row(app: &mut FigApp, ui: &mut Ui, view: &View, coll: &Collection, v: &Variable, st: &mut Editor, grid: Grid) -> Rect {
    let t = Tokens::get(ui.ctx());
    let editable = view.editable();
    let (r, resp) = ui.allocate_exact_size(vec2(grid.width, ROW_H), Sense::click());
    let selected = editable && st.selected.contains(&v.id);
    if selected {
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.selected_row);
    } else {
        crate::anim::wash_on(ui, &resp, editable && st.details.as_deref() == Some(v.id.as_str()), r, CornerRadius::ZERO, t.hover);
    }
    kind_glyph(ui, view.vars, v, coll, Rect::from_center_size(pos2(r.min.x + GLYPH_X, r.center().y), vec2(14.0, 14.0)));
    let name_r = Rect::from_min_max(pos2(r.min.x + NAME_X, r.min.y + 8.0), pos2(r.min.x + NAME_W - 8.0, r.max.y - 8.0));
    let target = Rename::Variable(v.id.clone());
    // An inherited variable is named (and deleted) in the collection it extends.
    let inherited = v.extends.is_some();
    if editable && st.rename.as_ref() == Some(&target) {
        // The row shows the name's last part: the field edits that and keeps the group. A name of
        // slashes and spaces alone is ignored, as the group would swallow it and drop the variable.
        let (group, short) = v.name.rsplit_once('/').unwrap_or(("", &v.name));
        if let Some(typed) =
            rename_field(ui, st, &target, short, name_r, regular(widgets::CONTROL_FONT)).filter(|n| n.split('/').any(|p| !p.trim().is_empty()))
        {
            let name = if group.is_empty() { typed } else { format!("{group}/{typed}") };
            app.run("variable.update", json!({"variable": v.id, "name": name}));
        }
    } else {
        // Grouped names show their last part under the group's header.
        let short = v.name.rsplit('/').next().unwrap_or(&v.name);
        // A long name ends in an ellipsis inside its column (the whole name shows on hover), so it
        // never pushes the value inputs.
        let font = regular(widgets::CONTROL_FONT);
        let shown = crate::bidi::paint_name(ui.painter(), name_r.left_center(), short, font.clone(), t.text, name_r.width());
        let full = ui.painter().layout_no_wrap(short.to_string(), font, t.text).size().x;
        if full > shown.width() + 0.5 {
            ui.interact(name_r, Id::unique(("var_name_tip", &v.id)), Sense::hover()).on_hover_text(&v.name);
        }
    }
    for (i, m) in coll.modes.iter().enumerate() {
        value_cell(app, ui, view, v, coll, &m.id, grid.cell(r, i));
    }
    if editable {
        grip(ui, st, v, r);
        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            select_clicked(st, &v.id, m);
        }
        if !inherited && resp.double_clicked() && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.x < name_r.max.x) {
            start_rename(st, target.clone());
        }
        crate::right::context_popup(&resp).show(|ui| {
            if let Some(vars) = bulk_ids(view, st, v) {
                let coll_groups = groups(view.in_collection(&coll.id).map(|x| x.name.as_str()));
                bulk_menu(app, ui, st, &coll_groups, &vars);
                return;
            }
            if menu_item(ui, tr("Edit variable"), "") {
                st.details = Some(v.id.clone());
                ui.close();
            }
            copy_item(app, ui, || if st.selected.contains(&v.id) { copy_selection(st) } else { vec![v.id.clone()] });
            if !inherited && menu_item(ui, tr("Rename"), "") {
                start_rename(st, target.clone());
                ui.close();
            }
            if !v.overrides.is_empty() && menu_item(ui, tr("Reset overrides"), "") {
                app.run("variable.resetOverride", json!({"variable": v.id}));
                ui.close();
            }
            if menu_item(ui, tr("Duplicate"), "") {
                app.run("variable.duplicate", json!({"variable": v.id}));
                ui.close();
            }
            for (label, key, down) in [(tr_noop("Move up"), "Alt+ArrowUp", false), (tr_noop("Move down"), "Alt+ArrowDown", true)] {
                if let Some(p) = step_move(view, coll, st, v, down)
                    && menu_item(ui, tr(label), &crate::toolbar::pretty_shortcut(key))
                {
                    app.run("variable.move", p);
                    ui.close();
                }
            }
            if !inherited && menu_item(ui, tr("Delete variable"), "") {
                app.run("variable.delete", json!({"variable": v.id}));
                ui.close();
            }
        });
    }
    if st.drag.as_deref() == Some(v.id.as_str()) {
        // The row being dragged stays in place, dimmed; its ghost follows the pointer.
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.panel.gamma_multiply(0.6));
    }
    ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, t.border));
    r
}

/// The drag handle of a row: its slot is always reserved, the handle shows while the pointer is on
/// the row, the handle has the keyboard or the row is dragged. Dragging it moves the row (the line
/// and ghost are [`finish_drag`]'s). Tab reaches it (it selects the row); Alt+Up and Alt+Down then
/// move the variable one place, as for a selected row. Space or Enter select the row.
fn grip(ui: &mut Ui, st: &mut Editor, v: &Variable, row: Rect) {
    let t = Tokens::get(ui.ctx());
    let at = Rect::from_center_size(pos2(row.min.x + GRIP_X + GRIP_W / 2.0, row.center().y), vec2(GRIP_W, 24.0));
    let resp = ui.interact(at, Id::unique(("var_grip", &v.id)), Sense::click_and_drag());
    let short = v.name.rsplit('/').next().unwrap_or(&v.name);
    crate::a11y::named_button(&resp, &trf("Reorder {name}", &[("name", &short)]));
    if resp.drag_started() {
        st.drag = Some(v.id.clone());
    }
    if resp.gained_focus() || resp.clicked() {
        select_clicked(st, &v.id, egui::Modifiers::NONE);
    }
    let dragging = st.drag.as_deref() == Some(v.id.as_str());
    if resp.hovered() && st.drag.is_none() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    let shown = dragging || resp.has_focus() || (st.drag.is_none() && ui.rect_contains_pointer(row));
    if shown {
        icons::paint(ui.painter(), Rect::from_center_size(at.center(), vec2(12.0, 12.0)), Icon::DragHandle, t.icon_secondary);
    }
    crate::a11y::ring_around(ui, at, &resp);
    if resp.hovered() && st.drag.is_none() {
        resp.on_hover_text(tr("Drag to reorder, or press Alt+Up or Alt+Down"));
    }
}

/// The type marker before a variable's name: its colour (default mode), or a type glyph.
fn kind_glyph(ui: &Ui, vars: &Variables, v: &Variable, coll: &Collection, rect: Rect) {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter();
    match v.kind {
        VariableType::Color => {
            let modes = coll.modes.first().map(|m| [(coll.id.clone(), m.id.clone())].into_iter().collect()).unwrap_or_default();
            if let Some(VariableValue::Color(c)) = vars.resolve(&v.id, &modes) {
                widgets::paint_swatch(p, rect, &reissbrett_color::Paint::solid(c));
            }
        }
        VariableType::Number => {
            p.text(rect.center(), Align2::CENTER_CENTER, "#", semibold(12.0), t.icon_secondary);
        }
        VariableType::String => icons::paint(p, rect, Icon::Text, t.icon_secondary),
        VariableType::Boolean => {
            let track = Rect::from_center_size(rect.center(), vec2(14.0, 8.0));
            p.rect_stroke(track, CornerRadius::same(4), Stroke::new(1.2, t.icon_secondary), StrokeKind::Inside);
            p.circle_filled(pos2(track.max.x - 4.0, track.center().y), 2.0, t.icon_secondary);
        }
    }
}

/// The button that replaces the reference or calculation in `mode` with the value it shows now.
fn detach(app: &mut FigApp, ui: &mut Ui, view: &View, v: &Variable, coll: &Collection, mode: &str, (key, at): (Id, Rect), label: &str) {
    if widgets::icon_button_at(ui, key, at, Icon::Detach, label) {
        let modes = [(coll.id.clone(), mode.to_string())].into_iter().collect();
        if let Some(resolved) = view.vars.resolve(&v.id, &modes) {
            set(app, v, mode, crate::panels::proto_panel::value_json(&resolved));
        }
    }
}

fn set(app: &mut FigApp, v: &Variable, mode: &str, value: Value) {
    app.run("variable.set", json!({"variable": v.id, "mode": mode, "value": value}));
}

/// One value cell: an editor for the value, or the aliased variable's chip; the variable button
/// on the right makes it an alias. A library's values only show.
fn value_cell(app: &mut FigApp, ui: &mut Ui, view: &View, v: &Variable, coll: &Collection, mode: &str, rect: Rect) {
    let t = Tokens::get(ui.ctx());
    let Some(val) = v.values.get(mode) else { return };
    let editable = view.editable();
    let id = Id::unique(("var_cell", &v.id, mode));
    // The value editor leaves room for the alias button (and in extended collections an
    // override's reset button, so the column stays even).
    let overridden = v.overrides.contains(mode);
    let body = Rect::from_min_max(rect.min, pos2(rect.max.x - if coll.extends.is_some() { 50.0 } else { 26.0 }, rect.max.y));
    let alias_btn = Rect::from_center_size(pos2(rect.max.x - 11.0, rect.center().y), vec2(22.0, 22.0));
    let hovered = editable && ui.rect_contains_pointer(rect.expand2(vec2(4.0, 6.0)));
    if overridden {
        let mark = Rect::from_min_size(pos2(rect.min.x - 4.0, rect.min.y + 3.0), vec2(2.0, rect.height() - 6.0));
        ui.painter().rect_filled(mark, CornerRadius::same(1), t.accent);
        ui.interact(mark.expand2(vec2(2.0, 0.0)), id.with("mark"), Sense::hover())
            .tip(tr("Overridden here (the collection it extends has another value)"));
        if hovered
            && widgets::icon_button_at(ui, id.with("reset"), alias_btn.translate(vec2(-24.0, 0.0)), Icon::Reset, tr("Reset to the inherited value"))
        {
            app.run("variable.resetOverride", json!({"variable": v.id, "mode": mode}));
        }
    }
    if let VariableValue::Alias(target) = val {
        let full = view.vars.get_by_id(target).map(|x| x.name.as_str()).unwrap_or(tr("Missing variable"));
        let resp = ui.interact(body, id.with("alias"), if editable { Sense::click() } else { Sense::hover() });
        let resp = if editable { resp.on_hover_text(tr("Change alias")) } else { resp };
        ui.painter().rect_filled(body, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.field);
        let chip = body.shrink2(vec2(3.0, 3.0));
        ui.painter().rect_filled(chip, CornerRadius::same(5), t.hover);
        let border = if editable { crate::anim::mix(t.border, t.border_strong, crate::anim::hover(ui, &resp, true)) } else { t.border };
        ui.painter().rect_stroke(chip, CornerRadius::same(5), Stroke::new(1.0, border), StrokeKind::Inside);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(chip.min.x + 11.0, chip.center().y), vec2(12.0, 12.0)),
            Icon::Variable,
            t.icon_secondary,
        );
        let text_r = Rect::from_min_max(pos2(chip.min.x + 21.0, chip.min.y), pos2(chip.max.x - 4.0, chip.max.y));
        ui.painter().with_clip_rect(text_r).text(text_r.left_center(), Align2::LEFT_CENTER, full, regular(widgets::CONTROL_FONT), t.text);
        if resp.clicked() {
            crate::variable_ui::open_alias(ui, &v.id, mode, v.kind, body.left_bottom());
        }
        if hovered {
            detach(app, ui, view, v, coll, mode, (id.with("detach"), alias_btn), tr("Detach alias"));
        }
        return;
    }
    // A calculation shows what it resolves to and names its operands. It is set through the
    // commands; here, like an alias, it can be swapped for an alias or detached to its colour.
    if matches!(val, VariableValue::ColorAlpha { .. } | VariableValue::ColorMix { .. }) {
        let name = |id: &str| view.vars.get_by_id(id).map_or_else(|| tr("Missing variable").to_string(), |x| x.name.clone());
        let formula = val.display_with(&name);
        let resp = ui.interact(body, id.with("calc"), if editable { Sense::click() } else { Sense::hover() });
        let resp = resp.tip(format!("{formula}\n{}", tr("Calculated from other variables; it follows them")));
        let shown = match view.vars.flattened(v, mode, val) {
            Some(VariableValue::Color(c)) => Some(c),
            _ => None,
        };
        // The formula is the point of the cell: it keeps the width an alpha readout would take.
        read_only_cell(ui, body, shown, formula, false);
        if resp.clicked() {
            crate::variable_ui::open_alias(ui, &v.id, mode, v.kind, body.left_bottom());
        }
        if hovered {
            detach(app, ui, view, v, coll, mode, (id.with("detach"), alias_btn), tr("Detach calculation"));
        }
        return;
    }
    if !editable {
        read_only_value(ui, val, body);
        return;
    }
    match val {
        VariableValue::Color(c) => {
            ui.painter().rect_filled(body, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.field);
            let sw = Rect::from_center_size(pos2(body.min.x + widgets::INSET + 7.0, body.center().y), vec2(14.0, 14.0));
            widgets::paint_swatch(ui.painter(), sw, &reissbrett_color::Paint::solid(*c));
            let response = ui.interact(sw.expand(3.0), id.with("swatch"), Sense::click()).tip(tr("Edit colour"));
            app.picker_control(PickerTarget::Variable { id: v.id.clone(), mode: mode.to_string() }, &response);
            let hex_r = Rect::from_min_max(pos2(sw.max.x + 8.0, body.min.y + 4.0), pos2(body.max.x - 44.0, body.max.y - 4.0));
            if let Some(h) = widgets::text_field_inline(ui, id.with("hex"), &c.to_hex(), hex_r, regular(widgets::CONTROL_FONT))
                && let Some(nc) = reissbrett_color::Color::from_hex_or_name(&h)
            {
                // Six digits (or a colour name) keep the alpha; eight digits set it.
                let digits = h.trim().trim_start_matches('#');
                let nc = if digits.len() == 8 && digits.chars().all(|ch| ch.is_ascii_hexdigit()) { nc } else { nc.with_alpha(c.a) };
                set(app, v, mode, json!(nc.to_css_hex()));
            }
            alpha_text(ui, c, body);
        }
        VariableValue::Number(x) => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(body));
            match widgets::number_field(&mut child, id.with("num"), Lead::None, Some(*x), "", body.width(), 1.0) {
                Some(FieldEdit::Set(n)) => set(app, v, mode, json!(n)),
                Some(FieldEdit::Scrub(n, done)) => {
                    crate::typography::live(app, "Edit variable", "variable.set", json!({"variable": v.id, "mode": mode, "value": n}), done)
                }
                None => {}
            }
        }
        VariableValue::String(s) => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(body));
            if let Some(n) = widgets::text_field(&mut child, id.with("str"), s, body.width(), "") {
                set(app, v, mode, json!(n));
            }
        }
        VariableValue::Boolean(b) => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(body.shrink2(vec2(6.0, 0.0))));
            if widgets::checkbox(&mut child, *b, if *b { tr("True") } else { tr("False") }) {
                set(app, v, mode, json!(!b));
            }
        }
        VariableValue::Alias(_) | VariableValue::ColorAlpha { .. } | VariableValue::ColorMix { .. } => {}
    }
    if hovered && widgets::icon_button_at(ui, id.with("mkalias"), alias_btn, Icon::Variable, tr("Create alias")) {
        crate::variable_ui::open_alias(ui, &v.id, mode, v.kind, body.left_bottom());
    }
}

/// A colour's alpha as a percentage at the right end of `body`.
fn alpha_text(ui: &Ui, c: &reissbrett_color::Color, body: Rect) {
    let t = Tokens::get(ui.ctx());
    let pct = format!("{}%", (c.a * 100.0).round());
    ui.painter().text(pos2(body.max.x - 8.0, body.center().y), Align2::RIGHT_CENTER, pct, regular(widgets::CONTROL_FONT), t.text_secondary);
}

/// A value that only shows (a library's): its swatch and hex for colours, else its text.
fn read_only_value(ui: &Ui, val: &VariableValue, body: Rect) {
    let swatch = match val {
        VariableValue::Color(c) => Some(*c),
        _ => None,
    };
    let text = match val {
        VariableValue::Boolean(b) => (if *b { tr("True") } else { tr("False") }).to_string(),
        other => other.display(),
    };
    read_only_cell(ui, body, swatch, text, true);
}

/// A cell that only shows: the colour's swatch (and its alpha at the right end when `alpha`), then
/// `text`.
fn read_only_cell(ui: &Ui, body: Rect, swatch: Option<reissbrett_color::Color>, text: String, alpha: bool) {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(body, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.field);
    let mut x = body.min.x + widgets::INSET;
    if let Some(c) = swatch {
        let sw = Rect::from_center_size(pos2(body.min.x + widgets::INSET + 7.0, body.center().y), vec2(14.0, 14.0));
        widgets::paint_swatch(ui.painter(), sw, &reissbrett_color::Paint::solid(c));
        x = sw.max.x + 8.0;
        if alpha {
            alpha_text(ui, &c, body);
        }
    }
    let right = if alpha && swatch.is_some() { 44.0 } else { 4.0 };
    let text_r = Rect::from_min_max(pos2(x, body.min.y), pos2(body.max.x - right, body.max.y));
    ui.painter().with_clip_rect(text_r).text(text_r.left_center(), Align2::LEFT_CENTER, text, regular(widgets::CONTROL_FONT), t.text);
}

/// The most a small dialog's content is tall: the window less the margins and the dialog's own
/// title, so its title and close button stay reachable and the rest scrolls.
fn dialog_max_height(ctx: &Context) -> f32 {
    (ctx.content_rect().height() - 120.0).max(120.0)
}

/// The details of one of this file's variables: name, description, where pickers offer it and
/// whether publishing the file as a library leaves it out.
fn details(app: &mut FigApp, ctx: &Context, vars: &Variables, st: &mut Editor) {
    let Some(v) = st.details.as_ref().filter(|_| st.library.is_none()).and_then(|id| vars.get_by_id(id)).cloned() else {
        st.details = None;
        return;
    };
    let t = Tokens::get(ctx);
    let max_h = dialog_max_height(ctx);
    let mut open = true;
    egui::Window::new(tr("Edit variable")).id(Id::unique("variable_details")).collapsible(false).resizable(false).default_width(280.0).show_dialog(
        ctx,
        tr("Edit variable"),
        &mut open,
        |ui| {
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(260.0);
                widgets::label(ui, tr("Name"), t.text_secondary);
                if let Some(n) = widgets::text_field(ui, Id::unique(("var_detail_name", &v.id)), &v.name, 260.0, "") {
                    app.run("variable.update", json!({"variable": v.id, "name": n}));
                }
                ui.add_space(6.0);
                widgets::label(ui, tr("Description"), t.text_secondary);
                if let Some(d) = widgets::text_field(ui, Id::unique(("var_detail_desc", &v.id)), &v.description, 260.0, tr("What it's for")) {
                    app.run("variable.update", json!({"variable": v.id, "description": d}));
                }
                ui.add_space(6.0);
                if widgets::checkbox(ui, v.hidden_from_publishing, tr("Hide from publishing")) {
                    app.run("variable.update", json!({"variable": v.id, "hiddenFromPublishing": !v.hidden_from_publishing}));
                }
                // The names code uses for it per platform (generated CSS uses the Web one).
                ui.add_space(10.0);
                widgets::label(ui, tr("Code syntax"), t.text_secondary);
                for (key, label) in [("WEB", tr_noop("Web")), ("iOS", tr_noop("iOS")), ("ANDROID", tr_noop("Android"))] {
                    ui.horizontal(|ui| {
                        let (lr, _) = ui.allocate_exact_size(vec2(60.0, 24.0), Sense::hover());
                        ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, tr(label), regular(11.0), t.text);
                        let cur = v.code_syntax.get(key).map_or("", String::as_str);
                        if let Some(n) = widgets::text_field_named(ui, Id::unique(("var_detail_code", key, &v.id)), cur, 192.0, tr(label)) {
                            app.run("variable.update", json!({"variable": v.id, "codeSyntax": {key: n}}));
                        }
                    });
                }
                let scopes = scopes_for(v.kind);
                if scopes.is_empty() {
                    return;
                }
                ui.add_space(10.0);
                widgets::label(ui, tr("Scoping: where pickers offer it"), t.text_secondary);
                // "All" off hides it everywhere; on, from everywhere it fits.
                if widgets::checkbox(ui, v.scopes.is_none(), tr("All supported properties")) {
                    app.run("variable.update", json!({"variable": v.id, "scopes": if v.scopes.is_none() { json!([]) } else { Value::Null }}));
                }
                let on: Vec<&str> = scopes.iter().map(|(id, _)| *id).filter(|id| v.in_scope(id)).collect();
                for (sid, label) in scopes {
                    let checked = on.contains(sid);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        if widgets::checkbox(ui, checked, tr(label)) {
                            let mut list = on.clone();
                            if checked {
                                list.retain(|x| x != sid);
                            } else {
                                list.push(sid);
                            }
                            app.run("variable.update", json!({"variable": v.id, "scopes": list}));
                        }
                    });
                }
            });
        },
    );
    if !open {
        st.details = None;
    }
}

/// Whether `f` holds for every variable (Some(true)), for none (Some(false)) or only some (None).
/// With no variables nothing is on: Some(false), never a checked box for an empty list.
fn tri<T>(vars: &[&T], f: impl Fn(&T) -> bool) -> Option<bool> {
    if vars.is_empty() {
        return Some(false);
    }
    let on = vars.iter().filter(|v| f(v)).count();
    if on == vars.len() {
        Some(true)
    } else if on == 0 {
        Some(false)
    } else {
        None
    }
}

/// The compact editor of several selected variables: Details (only Hide from publishing) and Scope
/// (the scopes every selected variable's type has), each box mixed where the selection differs; a
/// click sets or clears it on all of them in one undo step.
fn bulk_details(app: &mut FigApp, ctx: &Context, vars: &Variables, st: &mut Editor) {
    if st.bulk_edit.is_empty() {
        return;
    }
    let list: Vec<&Variable> = st.bulk_edit.iter().filter_map(|id| vars.get_by_id(id)).filter(|v| v.extends.is_none()).collect();
    // The menu offers Edit variables only for two or more editable, non-inherited variables of a
    // file collection (`bulk_ids`), so this closes only when they have since gone (deleted,
    // undone) or a library was opened: there is nothing left to edit.
    if list.is_empty() || st.library.is_some() {
        st.bulk_edit.clear();
        return;
    }
    let t = Tokens::get(ctx);
    let max_h = dialog_max_height(ctx);
    let mut open = true;
    egui::Window::new(tr("Edit variables"))
        .id(Id::unique("variables_bulk_details"))
        .collapsible(false)
        .resizable(false)
        .default_width(280.0)
        .show_dialog(ctx, tr("Edit variables"), &mut open, |ui| {
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(260.0);
                if let Some(i) = widgets::segmented_text(ui, &[tr("Details"), tr("Scope")], st.bulk_tab) {
                    st.bulk_tab = i;
                }
                ui.add_space(8.0);
                if st.bulk_tab == 0 {
                    let hidden = tri(&list, |v| v.hidden_from_publishing);
                    if widgets::checkbox_tri(ui, hidden, tr("Hide from publishing")) {
                        let to = hidden != Some(true);
                        bulk_run(app, "Edit variables", &list, |v| Some(("variable.update", json!({"variable": v.id, "hiddenFromPublishing": to}))));
                    }
                    return;
                }
                // The scopes every selected variable's type has.
                let first = list.first().map_or(&[][..], |v| scopes_for(v.kind));
                let common: Vec<(&'static str, &'static str)> =
                    first.iter().filter(|(id, _)| list.iter().all(|v| scopes_for(v.kind).iter().any(|(k, _)| k == id))).copied().collect();
                if common.is_empty() {
                    widgets::label(ui, tr("No scope is shared by all the selected variables"), t.text_secondary);
                    return;
                }
                let all = tri(&list, |v| v.scopes.is_none());
                if widgets::checkbox_tri(ui, all, tr("All supported properties")) {
                    let to_all = all != Some(true);
                    bulk_run(app, "Edit variables", &list, |v| {
                        Some(("variable.update", json!({"variable": v.id, "scopes": if to_all { Value::Null } else { json!([]) }})))
                    });
                }
                for (sid, label) in common {
                    let state = tri(&list, |v| v.in_scope(sid));
                    let clicked = ui
                        .horizontal(|ui| {
                            ui.add_space(16.0);
                            widgets::checkbox_tri(ui, state, tr(label))
                        })
                        .inner;
                    if clicked {
                        let to = state != Some(true);
                        bulk_run(app, "Edit variables", &list, |v| {
                            let next: Vec<&str> =
                                scopes_for(v.kind).iter().map(|(id, _)| *id).filter(|id| if *id == sid { to } else { v.in_scope(id) }).collect();
                            Some(("variable.update", json!({"variable": v.id, "scopes": next})))
                        });
                    }
                }
            });
        });
    if !open {
        st.bulk_edit.clear();
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use serde_json::json;

    use super::{MODE_W_MAX, MODE_W_MIN, gap_at, group_renames, groups, mode_width, reorder_params, tri};

    #[test]
    fn a_drop_below_the_last_row_goes_before_what_follows_it_in_the_collection() {
        // Stored a b c d; the table shows the group's rows a and c.
        let storage = ["a", "b", "c", "d"];
        let rows = ["a", "c"];
        assert_eq!(reorder_params(&storage, &rows, "a", 2), Some(json!({"variables": ["a"], "before": "d"})));
        assert_eq!(reorder_params(&storage, &rows, "c", 0), Some(json!({"variables": ["c"], "before": "a"})));
        // Nothing follows the last stored one: it goes last.
        assert_eq!(reorder_params(&["a", "b"], &["a", "b"], "a", 2), Some(json!({"variables": ["a"], "before": null})));
    }

    #[test]
    fn a_drop_where_the_row_already_is_moves_nothing() {
        let storage = ["a", "b", "c"];
        // b's own gaps are the ones right above and below it; a gap past the end is not one.
        for gap in [1, 2, 4] {
            assert_eq!(reorder_params(&storage, &storage, "b", gap), None, "gap {gap}");
        }
        assert!(reorder_params(&storage, &storage, "b", 0).is_some());
        assert!(reorder_params(&storage, &storage, "b", 3).is_some());
        assert_eq!(reorder_params(&storage, &storage, "x", 0), None, "a variable the table doesn't show");
    }

    #[test]
    fn the_gap_under_the_pointer_counts_the_rows_above_it_with_a_little_slack() {
        let rows: Vec<Rect> = (0..3).map(|k| Rect::from_min_size(pos2(0.0, k as f32 * 36.0), vec2(400.0, 36.0))).collect();
        assert_eq!(gap_at(&rows, pos2(50.0, 10.0)), Some(0));
        assert_eq!(gap_at(&rows, pos2(50.0, 40.0)), Some(1));
        assert_eq!(gap_at(&rows, pos2(50.0, 107.0)), Some(3));
        assert_eq!(gap_at(&rows, pos2(50.0, -10.0)), Some(0), "just above the first row still drops there");
        assert_eq!(gap_at(&rows, pos2(50.0, 300.0)), None, "far below the rows");
        assert_eq!(gap_at(&rows, pos2(900.0, 40.0)), None, "beside the rows");
        assert_eq!(gap_at(&[], pos2(0.0, 0.0)), None);
    }

    #[test]
    fn value_columns_share_the_room_within_their_limits() {
        assert!(mode_width(100.0, 2) >= MODE_W_MIN, "a small window scrolls sideways instead of squeezing the inputs");
        assert!(mode_width(5000.0, 1) <= MODE_W_MAX, "a wide one doesn't stretch a lone input without end");
        assert!(mode_width(900.0, 2) >= mode_width(900.0, 3), "more modes, narrower columns");
        assert!(mode_width(900.0, 2) >= mode_width(700.0, 2), "more room, wider columns");
    }

    #[test]
    fn tri_is_checked_empty_or_mixed() {
        let (a, b) = (true, false);
        assert_eq!(tri(&[&a, &a], |v| *v), Some(true));
        assert_eq!(tri(&[&b, &b], |v| *v), Some(false));
        assert_eq!(tri(&[&a, &b], |v| *v), None);
    }

    #[test]
    fn tri_of_no_variables_is_not_checked() {
        let none: [&bool; 0] = [];
        assert_eq!(tri(&none, |v| *v), Some(false));
    }

    #[test]
    fn groups_include_parents_once_and_sorted() {
        let names = ["space/sm", "space/md", "color/brand/blue", "color/text", "plain", "color/brand/red"];
        assert_eq!(groups(names.into_iter()), ["color", "color/brand", "space"]);
        assert!(groups(["a", "b"].into_iter()).is_empty());
    }

    /// The renames of group `g` among `names` (numbers in one collection) typed as `new`, by name.
    fn renames(names: &[&str], g: &str, new: &str) -> Option<(String, Vec<(String, String)>)> {
        let mut s = reissbrett_engine::Session::new();
        s.execute("variable.createCollection", &serde_json::json!({"name": "Theme"})).unwrap();
        for n in names {
            s.execute("variable.create", &serde_json::json!({"collection": "Theme", "name": n, "type": "number", "value": 1})).unwrap();
        }
        let vars = &s.doc().unwrap().variables.variables;
        let members: Vec<_> = vars.iter().collect();
        let (renamed, moves) = group_renames(&members, g, new)?;
        let by_name = |id: &str| vars.iter().find(|v| v.id == id).unwrap().name.clone();
        Some((renamed, moves.into_iter().map(|(id, n)| (by_name(&id), n)).collect()))
    }

    #[test]
    fn a_slash_in_a_group_rename_nests_the_group_keeping_its_parent() {
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            renames(&["Orange/100", "Orange/200", "Blue/100"], "Orange", "Palette/Orange"),
            Some(("Palette/Orange".into(), vec![pair("Orange/100", "Palette/Orange/100"), pair("Orange/200", "Palette/Orange/200")]))
        );
        assert_eq!(
            renames(&["a/b/x"], "a/b", " / Warm //  c / "),
            Some(("a/Warm/c".into(), vec![pair("a/b/x", "a/Warm/c/x")])),
            "parts are trimmed, empty parts dropped, and the parent stays"
        );
    }

    #[test]
    fn a_group_rename_to_nothing_or_to_itself_does_nothing() {
        for new in ["", "  ", "/", " / // ", "Orange", " Orange ", "/Orange/"] {
            assert_eq!(renames(&["Orange/100"], "Orange", new), None, "{new:?}");
        }
        assert_eq!(renames(&["a/b/x"], "a/b", "b/"), None);
    }

    #[test]
    fn a_group_moved_into_its_own_subgroup_renames_the_deeper_names_first() {
        let (_, moves) = renames(&["Orange/100", "Orange/Warm/100"], "Orange", "Orange/Warm").unwrap();
        let order: Vec<&str> = moves.iter().map(|(old, _)| old.as_str()).collect();
        assert_eq!(order, ["Orange/Warm/100", "Orange/100"]);
    }
}
