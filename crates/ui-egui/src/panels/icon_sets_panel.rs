//! The icon sets of this design and of the enabled libraries (RSB-67), in the Icons tab: search,
//! preview, and a click or a drag onto the canvas places a linked instance (`instance.place`,
//! `library.place`). SVG files are imported into a set with the button or by dropping them on the
//! panel (`icons.import`). The list is `icons.sets`, read again when the document changes and every
//! few seconds (a library file may change).

use std::collections::HashMap;

use egui::{Color32, CornerRadius, Id, Key, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf, trn};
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

#[derive(Clone, Default)]
struct State {
    query: String,
    /// The set an import goes into (empty: "Icons").
    set: String,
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

pub fn show(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let id = Id::unique("icon_sets");
    let mut st: State = ui.data_mut(|d| d.remove_temp(id)).unwrap_or_default();
    take_dropped(app, ui.ctx(), ui.max_rect(), &mut st);
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    let field = Rect::from_min_max(pos2(row.min.x + 12.0, row.min.y + 6.0), pos2(row.max.x - 12.0, row.max.y - 2.0));
    let r = widgets::search_box(ui, field, Id::unique("icon_sets_search"), &mut st.query, tr("Search design icons"));
    a11y::text(&r, tr("Search design icons"), &st.query);
    if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        st.query.clear();
    }
    // A browser page has no paths to import from.
    #[cfg(not(target_arch = "wasm32"))]
    import_row(app, ui, &mut st);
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

#[cfg(not(target_arch = "wasm32"))]
fn import_row(app: &mut FigApp, ui: &mut Ui, st: &mut State) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        if let Some(text) = widgets::text_field_named(ui, Id::unique("icon_sets_set"), &set_name(st), 104.0, tr("Set name")) {
            st.set = text;
        }
        let r = widgets::button(ui, tr("Import SVG…"), false, true);
        a11y::named_button(&r, tr("Import SVG…"));
        if r.clicked() {
            let set = set_name(st);
            app.pick_open(tr("Import SVG icons"), &["svg", "svgz"], move |app, path| {
                let report = import(app, &set, vec![path.to_string_lossy().into_owned()]);
                if let Some(ctx) = &app.ui_context {
                    ctx.data_mut(|d| {
                        let st = d.get_temp_mut_or_default::<State>(Id::unique("icon_sets"));
                        st.report = report;
                        st.list = None;
                    });
                }
            });
        }
    });
}

/// `icons.import` of `files` into `set`: what was left out, a line each.
fn import(app: &mut FigApp, set: &str, files: Vec<String>) -> Vec<String> {
    if crate::menus::dev_mode_refuses(app, "icons.import") {
        return Vec::new();
    }
    let Some(r) = app.run("icons.import", json!({"set": set, "files": files})) else { return Vec::new() };
    let of = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    let n = of("imported").len() + of("replaced").len();
    app.toast(trf(
        "Imported {n}, skipped {skipped}, failed {failed}",
        &[("n", &n), ("skipped", &of("skipped").len()), ("failed", &of("failed").len())],
    ));
    let said = |x: &Value, k: &str| format!("{}: {}", x["name"].as_str().unwrap_or_default(), x[k].as_str().unwrap_or_default());
    of("failed").iter().map(|x| said(x, "error")).chain(of("warnings").iter().map(|x| said(x, "warning"))).take(8).collect()
}

/// SVG files dropped on the panel go into the set rather than onto the canvas.
fn take_dropped(app: &mut FigApp, ctx: &egui::Context, panel: Rect, st: &mut State) {
    let over = ctx.input(|i| i.pointer.latest_pos().or(i.pointer.hover_pos())).is_some_and(|p| panel.contains(p));
    if !over || ctx.input(|i| i.raw.dropped_files.is_empty()) {
        return;
    }
    let is_svg =
        |p: &std::path::Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "svg" | "svgz"));
    let files: Vec<String> = ctx.input_mut(|i| {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut i.raw.dropped_files).into_iter().partition(|f| is_svg(f.path()));
        i.raw.dropped_files = rest;
        mine.iter().map(|f| f.path().to_string_lossy().into_owned()).collect()
    });
    if !files.is_empty() {
        st.report = import(app, &set_name(st), files);
        st.list = None;
    }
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
    egui::ScrollArea::vertical().id_salt("icon_set_rows").auto_shrink(false).show_rows(ui, ROW, icons.len(), |ui, range| {
        for icon in icons.get(range).unwrap_or_default() {
            let (r, _) = ui.allocate_exact_size(vec2(w, ROW), Sense::hover());
            let key = row_key(icon);
            let hit = r.shrink2(vec2(8.0, 0.0));
            let resp = ui.interact(hit, Id::unique(("icon_set_row", &key)), Sense::click_and_drag());
            let name = icon["name"].as_str().unwrap_or_default();
            let from = origin(icon);
            a11y::button(&resp, &format!("{name}, {from}"));
            a11y::ring_around(ui, hit, &resp);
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
            let resp = resp.on_hover_text(trf("{name}\nDrag onto the canvas, or click to place it in the middle of the view.", &[("name", &name)]));
            if resp.drag_started() {
                ui.data_mut(|d| d.insert_temp(drag_id(), Drag { icon: icon.clone(), tex: tex.clone() }));
            } else if resp.clicked() {
                place(app, icon, None);
            }
        }
    });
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
