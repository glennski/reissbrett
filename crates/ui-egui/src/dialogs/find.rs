//! Find and replace: the window's fields, its results list and stepping through the matches. The
//! search itself is `edit.findReplace`; the window only shows what it returns.

use super::{Align2, Context, DialogExt, FigApp, NodeId, RichText, Tokens, Value, floating, json, regular, tr, trn, vec2};
use crate::i18n::tr_noop;

/// The layer types to search: the `edit.findReplace` `type` and its label.
const FIND_TYPES: [(&str, &str); 10] = [
    ("", tr_noop("All types")),
    ("text", tr_noop("Text")),
    ("frame", tr_noop("Frame")),
    ("group", tr_noop("Group")),
    ("section", tr_noop("Section")),
    ("component", tr_noop("Component")),
    ("instance", tr_noop("Instance")),
    ("image", tr_noop("Image")),
    ("shape", tr_noop("Shape")),
    ("vector", tr_noop("Vector")),
];

/// One match of the last search, as `edit.findReplace` lists it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    pub id: NodeId,
    pub name: String,
    pub page_name: String,
    /// `text` (the layer's text matched) or `name` (only its name did).
    pub field: String,
    /// The matched text with a little context.
    pub text: String,
    /// Where the match starts in `text` (a char index).
    pub at: usize,
}

impl FindResult {
    /// What a screen reader and the tooltip say for the row: the matched text, the layer, the page.
    pub fn describe(&self) -> String {
        format!("{} · {} · {}", self.text, self.name, self.page_name)
    }
}

/// The window's fields and its results list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindUi {
    pub find: String,
    /// The query `results` are for: editing Find drops them.
    pub searched: String,
    /// The file (its uid) and page `results` are from, `None` with no search: layer ids are only
    /// unique within a file, so another tab or page drops them too.
    pub scope: Option<(u64, NodeId)>,
    pub replace: String,
    pub results: Vec<FindResult>,
    /// The results Replace changes.
    pub picked: Vec<NodeId>,
    /// The result stepped to last.
    pub current: Option<usize>,
    /// Search every page of the file, not only the one in front.
    pub all_pages: bool,
    /// Layer names don't match (the Layer names box unticked).
    pub text_only: bool,
    /// The layer type searched (an `edit.findReplace` `type`); empty for all types.
    pub kind: &'static str,
    /// Find takes the keyboard next: the window just opened, or the button that had it went grey.
    pub focus_find: bool,
}

impl FindUi {
    /// The search this window runs.
    fn query(&self) -> Value {
        json!({"find": self.find, "layerNames": !self.text_only, "scope": if self.all_pages { "all" } else { "page" }, "type": self.kind})
    }

    fn forget(&mut self) {
        self.scope = None;
        self.results.clear();
        self.picked.clear();
        self.current = None;
    }

    /// The picked results whose text matched: the ones Replace (text only, like Replace all) changes.
    pub fn picked_text(&self) -> Vec<NodeId> {
        if self.find != self.searched {
            return Vec::new();
        }
        self.results.iter().filter(|r| r.field == "text" && self.picked.contains(&r.id)).map(|r| r.id).collect()
    }

    /// Drop the results when Find no longer says what they were found for, or the file or page in
    /// front (`scope`) is not the one they were found in (any page of that file, for a search of
    /// every page).
    fn forget_stale(&mut self, scope: Option<(u64, NodeId)>) {
        let moved = match (scope, self.scope) {
            (Some((file, _)), Some((was, _))) if self.all_pages => file != was,
            (now, was) => now != was,
        };
        if self.find != self.searched || moved {
            self.forget();
        }
    }
}

/// The file and page in front: where a search looks and where its result ids mean something.
fn scope(app: &FigApp) -> Option<(u64, NodeId)> {
    app.session.ds().ok().map(|d| (d.uid, d.page))
}

/// Search again, keeping the picks that are still results.
pub(crate) fn search(app: &mut FigApp, f: &mut FindUi, select: bool) {
    let mut p = f.query();
    p["select"] = json!(select);
    let Some(v) = app.run("edit.findReplace", p) else { return };
    f.results = serde_json::from_value(v["results"].clone()).unwrap_or_default();
    f.searched = f.find.clone();
    f.scope = scope(app);
    f.picked.retain(|i| f.results.iter().any(|r| r.id == *i));
    f.current = None;
}

/// Select result `k` and frame it, going to the page it is on now. A layer deleted since the
/// search refreshes the list instead.
pub(crate) fn step_to(app: &mut FigApp, f: &mut FindUi, k: usize) {
    f.forget_stale(scope(app));
    let Some(id) = f.results.get(k).map(|r| r.id) else { return };
    let Some(page) = app.session.doc().ok().filter(|d| d.contains(id)).and_then(|d| d.page_of(id)) else {
        search(app, f, false);
        return;
    };
    if scope(app).is_some_and(|(_, shown)| shown != page) {
        app.run("page.select", json!({"id": page}));
    }
    app.run("select.set", json!({"ids": [id]}));
    app.run("view.zoomSelection", json!({}));
    f.current = Some(k);
}

/// Replace in the picked results only, in one undo step, then refresh the list.
pub(crate) fn replace_picked(app: &mut FigApp, f: &mut FindUi) {
    f.forget_stale(scope(app));
    if f.picked_text().is_empty() {
        return;
    }
    // Search again first: a pick deleted or rewritten since the search drops out, the rest stay.
    search(app, f, false);
    let picked = f.picked_text();
    if !picked.is_empty() {
        let mut p = f.query();
        // Picked results are text matches: their text changes, their names stay.
        p["layerNames"] = json!(false);
        p["replace"] = json!(f.replace);
        p["picked"] = json!(picked);
        app.run("edit.findReplace", p);
        search(app, f, false);
    }
}

/// `text` elided to `max_w`; when it doesn't fit, the context before the match goes first, so the
/// match stays in view.
fn shown_excerpt(ui: &egui::Ui, text: &str, at: usize, max_w: f32) -> String {
    let whole = crate::widgets::elide(ui, text, max_w);
    if whole == text || at <= 1 {
        return whole;
    }
    crate::widgets::elide(ui, &format!("…{}", text.chars().skip(at).collect::<String>()), max_w)
}

/// Wide enough for the three buttons under the results.
const WIDTH: f32 = 344.0;

/// A checkbox taking half the window's width.
fn half_checkbox(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    ui.allocate_ui(vec2((WIDTH - ui.spacing().item_spacing.x) / 2.0, crate::widgets::FIELD_H), |ui| crate::widgets::checkbox(ui, on, label)).inner
}

/// Find lists the matches (layer, page, matched text); Previous and Next step through them,
/// selecting and framing each; Replace changes the picked results, Replace all every text match.
pub(super) fn find_dialog(app: &mut FigApp, ctx: &Context) {
    let Some(mut f) = app.ui.find.clone() else { return };
    f.forget_stale(scope(app));
    let t = Tokens::get(ctx);
    let mut open = true;
    let (mut find, mut replace_all, mut replace, mut step, mut go) = (false, false, false, 0isize, None);
    floating(tr("Find and replace"), ctx).id(egui::Id::unique("Find and replace")).anchor(Align2::LEFT_TOP, vec2(260.0, 120.0)).show_dialog(
        ctx,
        tr("Find and replace"),
        &mut open,
        |ui| {
            ui.set_width(WIDTH);
            let r = crate::widgets::text_input(ui, egui::Id::unique("find_text"), &mut f.find, WIDTH, tr("Find"));
            crate::a11y::text(&r, tr("Find"), &f.find);
            crate::widgets::select_all_on_focus(ui, &r, &f.find);
            if std::mem::take(&mut f.focus_find) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                find = true;
                // The keyboard stays in the field, so Tab goes on from it.
                r.request_focus();
            }
            ui.add_space(6.0);
            let r = crate::widgets::text_input(ui, egui::Id::unique("find_replace_text"), &mut f.replace, WIDTH, tr("Replace with"));
            crate::a11y::text(&r, tr("Replace with"), &f.replace);
            crate::widgets::select_all_on_focus(ui, &r, &f.replace);
            ui.add_space(6.0);
            // Another page scope, layer type or name setting is another search: its results go.
            ui.horizontal(|ui| {
                if half_checkbox(ui, f.all_pages, tr("All pages")) {
                    f.all_pages = !f.all_pages;
                    f.forget();
                }
                if half_checkbox(ui, !f.text_only, tr("Layer names")) {
                    f.text_only = !f.text_only;
                    f.forget();
                }
            });
            let shown = tr(FIND_TYPES.iter().find(|(id, _)| *id == f.kind).map_or("All types", |(_, label)| label));
            let resp = crate::widgets::dropdown(ui, shown, WIDTH, None);
            crate::a11y::combo(&resp, tr("Layer type"), shown, crate::a11y::menu_open(&resp));
            crate::right::menu_popup(&resp).show(|ui| {
                for (id, label) in FIND_TYPES {
                    if crate::right::menu_check(ui, f.kind == id, tr(label), "") {
                        if f.kind != id {
                            f.kind = id;
                            f.forget();
                        }
                        ui.close();
                    }
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                find |= crate::widgets::button(ui, tr("Find"), false, true).clicked();
                replace_all = crate::widgets::button(ui, tr("Replace all"), true, true).clicked();
            });
            if f.scope.is_none() {
                return;
            }
            ui.add_space(12.0);
            crate::widgets::label(ui, &trn("{n} matches", f.results.len(), &[]), t.text_secondary);
            if f.results.is_empty() {
                return;
            }
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for (k, r) in f.results.iter().enumerate() {
                    // First line: the box that picks a text result for Replace (a name match has
                    // no text to replace) with the layer name, and the page.
                    ui.horizontal(|ui| {
                        const PAGE_W: f32 = 90.0;
                        let name_w = WIDTH - PAGE_W - ui.spacing().item_spacing.x;
                        let name = crate::widgets::elide(ui, &r.name, name_w.min(200.0) - 30.0);
                        ui.allocate_ui(vec2(name_w, crate::widgets::FIELD_H), |ui| {
                            ui.set_min_width(name_w);
                            if r.field != "text" {
                                crate::widgets::label(ui, &name, t.text_secondary);
                            } else if crate::widgets::checkbox(ui, f.picked.contains(&r.id), &name) {
                                match f.picked.iter().position(|i| *i == r.id) {
                                    Some(at) => drop(f.picked.remove(at)),
                                    None => f.picked.push(r.id),
                                }
                            }
                        });
                        crate::widgets::label(ui, &crate::widgets::elide(ui, &r.page_name, PAGE_W), t.text_secondary);
                    });
                    // Second line: the matched text, which steps to the result.
                    let full = r.describe();
                    let shown = shown_excerpt(ui, &r.text, r.at, WIDTH - 24.0);
                    let row = ui.selectable_label(f.current == Some(k), RichText::new(shown).font(regular(11.0))).on_hover_text(&full);
                    crate::a11y::list_item(&row, &full, f.current == Some(k));
                    if row.gained_focus() {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        go = Some(k);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if crate::widgets::button(ui, tr("Previous match"), false, true).clicked() {
                    step = -1;
                }
                if crate::widgets::button(ui, tr("Next match"), false, true).clicked() {
                    step = 1;
                }
                replace = crate::widgets::button(ui, tr("Replace"), false, !f.picked_text().is_empty()).clicked();
            });
        },
    );
    // Typed into Find this frame: the old results go before anything acts on them.
    f.forget_stale(scope(app));
    let n = f.results.len();
    if find && !f.find.is_empty() {
        search(app, &mut f, true);
        if f.scope.is_some() {
            app.toast(trn("{n} matches", f.results.len(), &[]));
        }
    } else if replace_all && !f.find.is_empty() {
        let mut p = f.query();
        // Replace all changes text; layer names are only searched.
        p["layerNames"] = json!(false);
        p["replace"] = json!(f.replace);
        if let Some(v) = app.run("edit.findReplace", p) {
            app.toast(trn("{n} matches", v["matches"].as_array().map_or(0, Vec::len), &[]));
            search(app, &mut f, false);
        }
    } else if replace {
        replace_picked(app, &mut f);
        f.focus_find = true;
    } else if step != 0 && n > 0 {
        let k = match f.current {
            Some(c) => c.saturating_add_signed(step + n as isize) % n,
            None if step > 0 => 0,
            None => n - 1,
        };
        step_to(app, &mut f, k);
    } else if let Some(k) = go {
        step_to(app, &mut f, k);
    }
    app.ui.find = open.then_some(f);
}
