//! The icon sets of this design and of the enabled libraries (RSB-67), in the Icons tab: search,
//! preview, and a click, Enter or a drag onto the canvas places a linked instance
//! (`instance.place`, `library.place`). The rows are one tab stop, moved by the arrow keys, Home,
//! End and Page Up and Down. SVG files are imported into a set with the buttons or by dropping them
//! on the panel (`icons.import`): several files at once, or a folder's on the desktop. The list is
//! `icons.sets`, read again when the document changes and every few seconds (a library file may
//! change).

use std::collections::HashMap;

use egui::{Color32, CornerRadius, EventFilter, Id, Key, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf, trn};
use crate::services::Picked;
use crate::theme::{Tokens, regular};
use crate::widgets;

const PAD: f32 = 16.0;
const ROW: f32 = 36.0;
/// The icon drawn in a row or under the pointer (points).
const GLYPH: f32 = 24.0;
const THUMBS_PER_FRAME: usize = 12;
const MAX_THUMBS: usize = 500;
/// How often the list is read again while nothing else changes (seconds).
const RECHECK_SECS: f64 = 3.0;

/// A tile or row keeps the arrow keys while it has the keyboard.
pub(crate) const GRID_KEYS: EventFilter = EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false };

/// Where the keyboard is in a list of icons: which one is the tab stop, which one is to take the
/// keyboard next frame, and which rows were in view.
#[derive(Clone, Default)]
pub(crate) struct Nav {
    pub(crate) current: usize,
    pub(crate) pending: Option<usize>,
    pub(crate) visible: (usize, usize),
}

#[derive(Clone, Default)]
struct State {
    query: String,
    /// The set an import goes into (empty: "Icons").
    set: String,
    /// What an import gives its icons: search words (comma-separated), a licence or source, and
    /// whether an icon of the same name is redrawn.
    tags: String,
    licence: String,
    replace: bool,
    /// The import options are open.
    options_open: bool,
    nav: Nav,
    /// What the last import left out, a line each.
    report: Vec<String>,
    /// `icons.sets` and what it was read for.
    list: Option<((u64, u64, u64, String), Value)>,
    /// Previews by row key; `None`: nothing drawn.
    thumbs: HashMap<String, Option<TextureHandle>>,
}

#[derive(Clone)]
struct Drag {
    icon: Value,
    tex: Option<TextureHandle>,
}

fn drag_id() -> Id {
    Id::unique("icon_set_drag")
}

fn state_id() -> Id {
    Id::unique("icon_sets")
}

fn row_id(key: &str) -> Id {
    Id::unique(("icon_set_row", key))
}

pub fn show(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let id = state_id();
    let mut st: State = ui.data_mut(|d| d.remove_temp(id)).unwrap_or_default();
    take_dropped(app, ui.ctx(), ui.max_rect(), &mut st);
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    let field = Rect::from_min_max(pos2(row.min.x + 12.0, row.min.y + 6.0), pos2(row.max.x - 12.0, row.max.y - 2.0));
    let r = widgets::search_box(ui, field, Id::unique("icon_sets_search"), &mut st.query, tr("Search design icons"));
    a11y::text(&r, tr("Search design icons"), &st.query);
    // egui lets go of the field on Escape before the panel looks.
    if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
        st.query.clear();
    }
    import_controls(app, ui, &mut st);
    for line in &st.report {
        widgets::note(ui, line, t.text_secondary);
    }
    read(app, ui.ctx(), &mut st);
    rows(app, ui, &mut st);
    drag_feedback(app, ui);
    ui.data_mut(|d| d.insert_temp(id, st));
}

fn set_name(st: &State) -> String {
    let name = st.set.trim();
    if name.is_empty() { tr("Icons").to_string() } else { name.to_string() }
}

fn import_controls(app: &mut FigApp, ui: &mut Ui, st: &mut State) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        let width = (ui.available_width() - PAD).max(40.0);
        if let Some(text) = widgets::text_field_named(ui, Id::unique("icon_sets_set"), &set_name(st), width, tr("Set name")) {
            st.set = text;
        }
    });
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 2)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let r = widgets::button(ui, tr("Import SVG…"), false, true);
            a11y::named_button(&r, tr("Import SVG…"));
            if r.clicked() {
                pick_files(app, st);
            }
            // A browser page picks files, not folders.
            if cfg!(not(target_arch = "wasm32")) {
                let r = widgets::button(ui, tr("Import folder…"), false, true);
                a11y::named_button(&r, tr("Import folder…"));
                if r.clicked() {
                    pick_folder(app, st);
                }
            }
            let r = widgets::button(ui, tr("Manage libraries"), false, true);
            a11y::named_button(&r, tr("Manage libraries"));
            if r.clicked() {
                app.ui.libraries = true;
            }
        });
        if widgets::disclosure(ui, tr("Import options"), st.options_open) {
            st.options_open = !st.options_open;
        }
        if st.options_open {
            let t = Tokens::get(ui.ctx());
            let width = ui.available_width();
            widgets::label(ui, tr("Tags, separated by commas"), t.text_secondary);
            if let Some(text) = widgets::text_field_named(ui, Id::unique("icon_sets_tags"), &st.tags, width, tr("Tags, separated by commas")) {
                st.tags = text;
            }
            widgets::label(ui, tr("Licence or source"), t.text_secondary);
            if let Some(text) = widgets::text_field_named(ui, Id::unique("icon_sets_licence"), &st.licence, width, tr("Licence or source")) {
                st.licence = text;
            }
            if widgets::checkbox(ui, st.replace, tr("Replace icons of the same name")) {
                st.replace = !st.replace;
            }
        }
    });
}

/// `icons.import`'s parameters but for the pictures.
fn options(st: &State) -> Value {
    let tags: Vec<&str> = st.tags.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    json!({"set": set_name(st), "tags": tags, "licence": st.licence.trim(), "replace": st.replace})
}

/// Show what an import left out, from a dialog that answered after the panel was drawn.
fn keep_report(app: &mut FigApp, report: Vec<String>) {
    if let Some(ctx) = &app.ui_context {
        ctx.data_mut(|d| {
            let st = d.get_temp_mut_or_default::<State>(state_id());
            st.report = report;
            st.list = None;
        });
    }
}

fn pick_files(app: &mut FigApp, st: &State) {
    let params = options(st);
    // A page gets contents, not paths: the text of an `.svg`, which an `.svgz` isn't.
    let exts: &[&str] = if cfg!(target_arch = "wasm32") { &["svg"] } else { &["svg", "svgz"] };
    app.pick_open_many(tr("Import SVG icons"), exts, move |app, files| {
        let report = import(app, params, files);
        keep_report(app, report);
    });
}

fn pick_folder(app: &mut FigApp, st: &State) {
    let params = options(st);
    app.pick_folder(tr("Import a folder of SVG icons"), move |app, path| {
        let report = import(app, params, vec![Picked::Path(path)]);
        keep_report(app, report);
    });
}

/// `icons.import` of the picked files into a set: what was left out, a line each.
fn import(app: &mut FigApp, mut params: Value, picked: Vec<Picked>) -> Vec<String> {
    if crate::menus::dev_mode_refuses(app, "icons.import") {
        return Vec::new();
    }
    let (mut files, mut icons, mut report) = (Vec::new(), Vec::new(), Vec::new());
    for p in picked {
        match p {
            Picked::Path(path) => files.push(path.to_string_lossy().into_owned()),
            Picked::Contents(name, bytes) => {
                let name = std::path::Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
                match String::from_utf8(bytes) {
                    Ok(svg) => icons.push(json!({"name": name, "svg": svg})),
                    Err(_) => report.push(format!("{name}: {}", tr("not a text .svg file"))),
                }
            }
            Picked::Unreadable(why) => report.push(why),
            Picked::Many(_) => {}
        }
    }
    if !files.is_empty() || !icons.is_empty() {
        params["files"] = json!(files);
        params["icons"] = json!(icons);
        if let Some(r) = app.run("icons.import", params) {
            let of = |k: &str| r[k].as_array().cloned().unwrap_or_default();
            let n = of("imported").len() + of("replaced").len();
            app.toast(trf(
                "Imported {n}, skipped {skipped}, failed {failed}",
                &[("n", &n), ("skipped", &of("skipped").len()), ("failed", &of("failed").len())],
            ));
            let said = |x: &Value, k: &str| format!("{}: {}", x["name"].as_str().unwrap_or_default(), x[k].as_str().unwrap_or_default());
            report.extend(of("failed").iter().map(|x| said(x, "error")));
            report.extend(of("warnings").iter().map(|x| said(x, "warning")));
        }
    }
    report.truncate(8);
    report
}

/// SVG files and folders dropped on the panel go into the set rather than onto the canvas.
fn take_dropped(app: &mut FigApp, ctx: &egui::Context, panel: Rect, st: &mut State) {
    let over = ctx.input(|i| i.pointer.latest_pos().or(i.pointer.hover_pos())).is_some_and(|p| panel.contains(p));
    if !over || ctx.input(|i| i.raw.dropped_files.is_empty()) {
        return;
    }
    let ours = |p: &std::path::Path| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "svg" | "svgz")) || p.is_dir()
    };
    let mine: Vec<egui::DroppedFileHandle> = ctx.input_mut(|i| {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut i.raw.dropped_files).into_iter().partition(|f| ours(f.path()));
        i.raw.dropped_files = rest;
        mine
    });
    if mine.is_empty() {
        return;
    }
    let params = options(st);
    if mine.iter().all(|f| f.path().exists()) {
        st.report = import(app, params, mine.iter().map(|f| Picked::Path(f.path().to_path_buf())).collect());
        st.list = None;
        return;
    }
    // A browser hands over contents, and reading them takes a while.
    let reads: Vec<(String, crate::ReadFuture)> = mine
        .iter()
        .map(|f| {
            let name = f.path().to_string_lossy().into_owned();
            let read = crate::dropped_bytes(f, &name);
            (name, read)
        })
        .collect();
    app.start_pick(
        |_| -> crate::services::PickFuture {
            Box::pin(async move {
                let mut files = Vec::with_capacity(reads.len());
                for (name, read) in reads {
                    files.push(read.await.map_or_else(Picked::Unreadable, |bytes| Picked::Contents(name, bytes)));
                }
                Some(Picked::Many(files))
            })
        },
        true,
        move |app, picked| {
            if let Picked::Many(files) = picked {
                let report = import(app, params, files);
                keep_report(app, report);
            }
        },
    );
}

fn read(app: &mut FigApp, ctx: &egui::Context, st: &mut State) {
    let Ok(ds) = app.session.ds() else {
        st.list = None;
        return;
    };
    let time = (ctx.input(|i| i.time) / RECHECK_SECS) as u64;
    let key = (ds.uid, ds.revision, time, st.query.clone());
    if st.list.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    // A preview may show a picture that was redrawn.
    if st.list.as_ref().is_none_or(|(k, _)| (k.0, k.1) != (key.0, key.1)) {
        st.thumbs.clear();
    }
    let found = app.session.execute("icons.sets", &json!({"query": st.query})).unwrap_or(Value::Null);
    st.list = Some((key, found));
}

fn row_key(icon: &Value) -> String {
    format!("{}/{}/{}", icon["library"]["id"], icon["key"], icon["component"])
}

fn origin(icon: &Value) -> String {
    let set = icon["set"].as_str().unwrap_or_default();
    let from = icon["library"]["name"].as_str().map_or_else(|| tr("This design").to_string(), str::to_string);
    format!("{set} · {from}")
}

fn rows(app: &mut FigApp, ui: &mut Ui, st: &mut State) {
    let t = Tokens::get(ui.ctx());
    let icons = st.list.as_ref().and_then(|(_, v)| v["icons"].as_array().cloned()).unwrap_or_default();
    if icons.is_empty() {
        let empty = if st.query.is_empty() {
            tr("No icons here yet. Import SVG files, or enable a library with an icon set.")
        } else {
            tr("No icons match the search.")
        };
        widgets::note(ui, empty, t.text_secondary);
        return;
    }
    let total = st.list.as_ref().and_then(|(_, v)| v["total"].as_u64()).unwrap_or_default();
    let summary = trn("{n} icons", usize::try_from(total).unwrap_or(usize::MAX), &[]);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 6)).show(ui, |ui| {
        let resp = ui.add(egui::Label::new(egui::RichText::new(&summary).font(regular(11.0)).color(t.text_secondary)).wrap());
        a11y::live_status(&resp, &summary);
    });
    let w = ui.available_width();
    let rtl = widgets::rtl(ui);
    let mut budget = THUMBS_PER_FRAME;
    let mut focus_at = None;
    st.nav.current = st.nav.current.min(icons.len() - 1);
    let mut area = egui::ScrollArea::vertical().id_salt("icon_set_rows").auto_shrink(false);
    // A row the keys moved to, out of view: scroll it in first.
    let pending = st.nav.pending.take().filter(|p| *p < icons.len());
    if let Some(p) = pending.filter(|p| *p < st.nav.visible.0 || *p >= st.nav.visible.1) {
        area = area.vertical_scroll_offset(p as f32 * (ROW + ui.spacing().item_spacing.y));
    }
    area.show_rows(ui, ROW, icons.len(), |ui, range| {
        st.nav.visible = (range.start, range.end);
        for (idx, icon) in range.clone().zip(icons.get(range).unwrap_or_default()) {
            let (r, _) = ui.allocate_exact_size(vec2(w, ROW), Sense::hover());
            let key = row_key(icon);
            let hit = r.shrink2(vec2(8.0, 0.0));
            // One tab stop for all the rows; the keys move it.
            let sense = if idx == st.nav.current { Sense::click_and_drag() } else { Sense::CLICK | Sense::DRAG };
            let row = row_id(&key);
            let resp = ui.interact(hit, row, sense);
            let name = icon["name"].as_str().unwrap_or_default();
            let from = origin(icon);
            a11y::button(&resp, &format!("{name}, {from}"));
            a11y::ring_around(ui, hit, &resp);
            if pending == Some(idx) {
                ui.memory_mut(|m| m.request_focus_with_filter(row, GRID_KEYS));
                ui.scroll_to_rect(hit, None);
            }
            if resp.gained_focus() {
                st.nav.current = idx;
            }
            if resp.has_focus() {
                focus_at = Some(idx);
                ui.memory_mut(|m| m.set_focus_lock_filter(row, GRID_KEYS));
            }
            crate::anim::wash_on(ui, &resp, resp.has_focus(), hit, CornerRadius::same(6), t.hover);
            let tex = match st.thumbs.get(&key) {
                Some(tex) => tex.clone(),
                None if budget > 0 => {
                    budget -= 1;
                    if st.thumbs.len() >= MAX_THUMBS {
                        st.thumbs.clear();
                    }
                    let tex = thumbnail(app, ui.ctx(), icon, &key, t.icon);
                    st.thumbs.insert(key.clone(), tex.clone());
                    tex
                }
                None => {
                    ui.ctx().request_repaint();
                    None
                }
            };
            let glyph = widgets::flip_rect(rtl, r, Rect::from_min_size(pos2(r.min.x + PAD, r.center().y - GLYPH / 2.0), Vec2::splat(GLYPH)));
            if let Some(tex) = &tex {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                let size = tex.size_vec2();
                let fit = size * (GLYPH / size.max_elem().max(1.0));
                ui.painter().image(tex.id(), Rect::from_center_size(glyph.center(), fit), uv, Color32::WHITE);
            }
            let text_w = (w - PAD * 3.0 - GLYPH).max(20.0);
            let x = if rtl { r.max.x - PAD * 2.0 - GLYPH } else { r.min.x + PAD * 2.0 + GLYPH };
            let align = if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
            let title = widgets::elide_font(ui, name, text_w, regular(12.0));
            ui.painter().text(pos2(x, r.center().y - 7.0), align, title, regular(12.0), t.text);
            let detail = widgets::elide_font(ui, &from, text_w, regular(10.0));
            ui.painter().text(pos2(x, r.center().y + 8.0), align, detail, regular(10.0), t.text_secondary);
            let mut hover = trf("{name}\nDrag onto the canvas, or click to place it in the middle of the view.", &[("name", &name)]);
            if let Some(licence) = icon["licence"].as_str() {
                hover = format!("{hover}\n{}", trf("Licence or source: {licence}", &[("licence", &licence)]));
            }
            let resp = resp.on_hover_text(hover);
            if resp.drag_started() {
                ui.data_mut(|d| d.insert_temp(drag_id(), Drag { icon: icon.clone(), tex: tex.clone() }));
            } else if resp.clicked() {
                st.nav.current = idx;
                place(app, icon, None);
            }
        }
    });
    if let Some(at) = focus_at {
        let in_view = st.nav.visible.1.saturating_sub(st.nav.visible.0).max(1);
        if let Some(to) = key_target(ui, at, 1, icons.len(), in_view, rtl) {
            st.nav.current = to;
            st.nav.pending = Some(to);
            ui.ctx().request_repaint();
        }
    }
}

/// Where the keys take the keyboard from tile (or row) `at`: arrows by one tile or row, Home and End to the ends,
/// Page Up and Down by the rows in view. `across` tiles make a row of `len`; right and left swap in
/// a mirrored window.
pub(crate) fn key_target(ui: &Ui, at: usize, across: usize, len: usize, page_rows: usize, rtl: bool) -> Option<usize> {
    let pressed = |k: Key| ui.input(|i| i.key_pressed(k) && !i.modifiers.any());
    let (next, prev) = if rtl { (Key::ArrowLeft, Key::ArrowRight) } else { (Key::ArrowRight, Key::ArrowLeft) };
    let last = len.checked_sub(1)?;
    let to = if pressed(next) {
        at + 1
    } else if pressed(prev) {
        at.checked_sub(1)?
    } else if pressed(Key::ArrowDown) {
        at + across
    } else if pressed(Key::ArrowUp) {
        at.checked_sub(across)?
    } else if pressed(Key::PageDown) {
        at + across * page_rows
    } else if pressed(Key::PageUp) {
        at.saturating_sub(across * page_rows)
    } else if pressed(Key::Home) {
        0
    } else if pressed(Key::End) {
        last
    } else {
        return None;
    };
    // Down from the last row stays where it is rather than jumping past the end.
    let to = to.min(last);
    (to != at).then_some(to)
}

/// The icon at a row's size. A one-colour black icon is drawn in the theme's icon colour, so it
/// shows on a dark panel too.
fn thumbnail(app: &mut FigApp, ctx: &egui::Context, icon: &Value, key: &str, tint: Color32) -> Option<TextureHandle> {
    let pixels = f64::from(GLYPH * ctx.pixels_per_point());
    let mut img = reissbrett_engine::icon_sets::with_icon(&mut app.session, icon, |doc, id| {
        let n = doc.node(id)?;
        let side = n.width.max(n.height);
        let pix = reissbrett_render::render_node(doc, id, pixels / side.max(1.0))?;
        Some(crate::render_worker::screen_image(&pix, doc.color_profile))
    })??;
    if img.pixels.iter().all(|p| p.r() <= 40 && p.g() <= 40 && p.b() <= 40) {
        for p in &mut img.pixels {
            *p = Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), p.a());
        }
    }
    Some(ctx.load_texture(format!("icon-set-{key}"), img, egui::TextureOptions::LINEAR))
}

/// A linked instance of `icon`, at page point `at` or in the middle of the view.
fn place(app: &mut FigApp, icon: &Value, at: Option<(f64, f64)>) {
    let Some((x, y)) = at.or_else(|| app.session.ds().ok().map(|d| (d.view.cx, d.view.cy))) else { return };
    let (command, params) = if icon["component"].is_null() {
        ("library.place", json!({"library": icon["library"]["id"], "component": icon["key"], "x": x, "y": y}))
    } else {
        ("instance.place", json!({"component": icon["component"], "x": x, "y": y}))
    };
    if crate::menus::dev_mode_refuses(app, command) {
        return;
    }
    if app.run(command, params).is_some() {
        // A drop or Enter happens away from where a screen reader is reading: say what was placed.
        app.toast(trf("Placed {name}", &[("name", &icon["name"].as_str().unwrap_or_default())]));
    }
}

fn drag_feedback(app: &mut FigApp, ui: &mut Ui) {
    let Some(drag) = ui.data(|d| d.get_temp::<Drag>(drag_id())) else { return };
    if let Some(end) = follow_drag(app, ui, drag.tex.as_ref()) {
        ui.data_mut(|d| d.remove::<Drag>(drag_id()));
        if let Some(at) = end {
            place(app, &drag.icon, Some(at));
        }
    }
}

/// While an icon is dragged: a ghost at the pointer and, over the canvas, the frame or auto layout
/// slot it would drop into. `None` while it goes on; when it ends, the page point to place it at,
/// or `None` there for a release elsewhere or Escape.
pub(crate) fn follow_drag(app: &mut FigApp, ui: &mut Ui, tex: Option<&TextureHandle>) -> Option<Option<(f64, f64)>> {
    let (pointer, released, escaped) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.any_released(), i.key_pressed(Key::Escape)));
    let at = pointer.filter(|p| app.canvas.rect.contains(*p)).map(|p| app.to_page(p));
    let page = app.session.ds().map(|d| d.page).ok();
    let slot = match (at, page, app.session.doc().ok()) {
        (Some(pt), Some(page), Some(doc)) => Some(reissbrett_engine::drop::slot(doc, page, pt)),
        _ => None,
    };
    let ov = &mut app.session.tool.overlay;
    ov.drop_target = slot.as_ref().and_then(|s| (Some(s.parent) != page).then_some(s.parent));
    ov.insert_line = slot.as_ref().and_then(|s| s.line);
    if let Some(p) = pointer {
        ghost(ui, p, tex);
    }
    ui.ctx().request_repaint();
    if !(released || escaped) {
        return None;
    }
    let ov = &mut app.session.tool.overlay;
    ov.drop_target = None;
    ov.insert_line = None;
    Some(at.filter(|_| released && !escaped).map(|p| (p.x, p.y)))
}

/// The dragged icon on the tooltip layer, at the pointer.
fn ghost(ui: &Ui, p: Pos2, tex: Option<&TextureHandle>) {
    let t = Tokens::get(ui.ctx());
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("icon_ghost")));
    let r = Rect::from_center_size(p, vec2(40.0, 40.0));
    painter.rect_filled(r, CornerRadius::same(6), t.panel.gamma_multiply(0.9));
    painter.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    if let Some(tex) = tex {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex.id(), Rect::from_center_size(r.center(), Vec2::splat(GLYPH)), uv, Color32::WHITE.gamma_multiply(0.85));
    }
}

#[cfg(test)]
#[path = "icon_sets_panel_tests.rs"]
mod tests;
