//! The Icons tab (#1300). The downloaded icon libraries' icons show as tiles, searched by name
//! and shown in one variant. A click, Enter on a focused tile or a drag onto the canvas places the
//! icon at the size and in the colour set above the tiles (`icons.insert`): in the middle of the
//! view for a click, centred on the drop point for a drag (in the frame under it). A library that
//! isn't downloaded yet offers Download. That click is the user's own action, so it also allows
//! downloading icon libraries; agents can't turn that on. A Libraries section lists each downloaded
//! library with its credit and licence, and offers Update and Remove (`icons.update`,
//! `icons.remove`). Desktop only: the browser build shows a message instead (`layers.rs`).
//!
//! Only the rows in view are laid out, and their thumbnails render a few per frame and are cached.
//! The tiles are one tab stop: the arrow keys, Home, End, Page Up and Page Down move between them.

use std::collections::HashMap;

use egui::{Color32, CornerRadius, EventFilter, Id, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use reissbrett_color::{Color, Paint};
use reissbrett_engine::fonts::Download;
use reissbrett_engine::icons::{self, LIBRARIES, Library};
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf, trn};
use crate::theme::{Tokens, regular};
use crate::widgets::{self, FieldEdit, Lead};

const PAD: f32 = 16.0;
/// The smallest tile (points); tiles grow to fill a row.
const TILE: f32 = 40.0;
const GAP: f32 = 4.0;
/// The icon drawn in a tile (points).
const GLYPH: f32 = 24.0;
/// Width of the field in a size or colour row (points).
const SETTING_CONTROL: f32 = 96.0;
const THUMBS_PER_FRAME: usize = 24;
/// Thumbnails kept; past this the cache starts again.
const MAX_THUMBS: usize = 2000;
/// A tile keeps the arrow keys while it has the keyboard.
const GRID_KEYS: EventFilter = EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false };

/// What the controls above the tiles are set to.
#[derive(Clone)]
struct Choice {
    library: &'static str,
    variant: String,
    query: String,
    size: f64,
    color: Color,
    /// The colour field's text (kept while it doesn't name a colour).
    color_text: String,
    /// The Libraries section is open.
    libraries_open: bool,
    /// The library whose Remove asked for a confirmation.
    confirm_remove: Option<&'static str>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            library: "",
            variant: String::new(),
            query: String::new(),
            size: 24.0,
            color: Color::BLACK,
            color_text: Color::BLACK.to_hex(),
            libraries_open: false,
            confirm_remove: None,
        }
    }
}

/// Rendered tiles by `library/variant/name` and the colour they're drawn in (None: nothing drawn).
#[derive(Clone, Default)]
struct Thumbs(HashMap<(String, Color32), Option<egui::TextureHandle>>);

/// Where the keyboard is in the tiles: which tile is the tab stop, which one is to take the
/// keyboard next frame, and which rows were in view.
#[derive(Clone, Default)]
struct Nav {
    current: usize,
    pending: Option<usize>,
    visible: (usize, usize),
}

/// An icon being dragged out of the tiles.
#[derive(Clone)]
struct IconDrag {
    library: &'static str,
    variant: String,
    name: String,
    tex: Option<egui::TextureHandle>,
}

/// What the user did in the tiles this frame.
enum Act {
    Place(String),
    Drag(String, Option<egui::TextureHandle>),
}

/// Stable egui id for the icon drag payload.
fn drag_id() -> Id {
    Id::unique("icon_drag")
}

pub fn show(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let installed: Vec<&'static Library> = LIBRARIES.iter().filter(|l| icons::installed(l)).collect();
    offer_downloads(app, ui, &installed);
    let choice_id = Id::unique("icons_choice");
    let mut c: Choice = ui.data(|d| d.get_temp(choice_id)).unwrap_or_default();
    let Some(lib) = installed.iter().find(|l| l.id == c.library).or(installed.first()).copied() else {
        widgets::note(ui, tr("Download an icon library to search its icons and place them in your design."), t.text_secondary);
        return;
    };
    c.library = lib.id;
    if !lib.variants.contains(&c.variant.as_str()) {
        c.variant = lib.variants[0].to_string();
    }
    controls(ui, &installed, lib, &mut c);
    manage(app, ui, &installed, &mut c);
    match tiles(ui, lib, &c) {
        Some(Act::Place(name)) => place(app, lib.id, &c.variant, &name, &c, None),
        Some(Act::Drag(name, tex)) => ui.data_mut(|d| {
            d.insert_temp(drag_id(), IconDrag { library: lib.id, variant: c.variant.clone(), name, tex });
        }),
        None => {}
    }
    drag_feedback(app, ui, &c);
    ui.data_mut(|d| d.insert_temp(choice_id, c));
}

/// Place icon `name` with `icons.insert`, at page point `at` or in the middle of the view.
fn place(app: &mut FigApp, library: &str, variant: &str, name: &str, c: &Choice, at: Option<(f64, f64)>) {
    if crate::menus::dev_mode_refuses(app, "icons.insert") {
        return;
    }
    let mut params = json!({"library": library, "variant": variant, "name": name, "size": c.size, "color": c.color.to_css_hex()});
    if let Some((x, y)) = at {
        params["x"] = json!(x);
        params["y"] = json!(y);
    }
    if app.run("icons.insert", params).is_some() {
        // A drop or Enter happens away from where a screen reader is reading: say what was placed.
        app.toast(trf("Placed {name}", &[("name", &name)]));
    }
}

/// The credit line the licence asks for: who made the icons, under which licence, and where.
fn credit_line(lib: &Library) -> String {
    trf("Icons by {credit}, {licence} licence, {homepage}", &[("credit", &lib.credit), ("licence", &lib.licence), ("homepage", &lib.homepage)])
}

/// A row with Download (or its progress) for each library not downloaded yet.
fn offer_downloads(app: &mut FigApp, ui: &mut Ui, installed: &[&Library]) {
    let t = Tokens::get(ui.ctx());
    let missing: Vec<&'static Library> = LIBRARIES.iter().filter(|l| !installed.iter().any(|i| i.id == l.id)).collect();
    if missing.is_empty() {
        return;
    }
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 4)).show(ui, |ui| {
        for lib in missing {
            let state = icons::download_state(lib);
            let label = trf("{name} ({licence})", &[("name", &lib.name), ("licence", &lib.licence)]);
            // The name and licence take their own line (and wrap); the button sits below, so a
            // narrow panel never clips the label or pushes it under the button.
            ui.add(egui::Label::new(egui::RichText::new(&label).font(regular(11.0)).color(t.text)).wrap());
            ui.horizontal(|ui| match &state {
                Some(Download::Running { done, total }) => {
                    progress(ui, *done, *total);
                }
                _ => {
                    let again = matches!(state, Some(Download::Failed(_)));
                    let verb = if again { tr("Try again") } else { tr("Download") };
                    let r = widgets::button(ui, verb, false, true);
                    // The name starts with the label on the button, in the same language.
                    a11y::named_button(&r, &action_name(verb, lib.name));
                    if r.clicked() {
                        match icons::allow_downloads() {
                            Ok(()) => {
                                app.run("icons.download", json!({"library": lib.id}));
                            }
                            Err(e) => app.session.message = Some(e),
                        }
                    }
                }
            });
            widgets::label(ui, &credit_line(lib), t.text_secondary);
            if let Some(Download::Failed(error)) = &state {
                let resp = ui.label(egui::RichText::new(error).font(regular(11.0)).color(t.danger));
                a11y::live_status(&resp, error);
            }
        }
        widgets::label(ui, tr("Each library downloads once from the npm registry and stays on this computer."), t.text_secondary);
    });
    widgets::separator(ui);
}

/// The accessibility name of a button labelled `verb` that acts on library `name`: the visible
/// label first, so it starts with what the button shows in the interface's language.
fn action_name(verb: &str, name: &str) -> String {
    format!("{verb} {name}")
}

/// The percentage of a running download, read out as it changes.
fn progress(ui: &mut Ui, done: u64, total: u64) {
    let t = Tokens::get(ui.ctx());
    let percent = (done * 100).checked_div(total).unwrap_or(0).to_string();
    let text = trf("Downloading… {percent}%", &[("percent", &percent)]);
    let resp = ui.label(egui::RichText::new(&text).font(regular(11.0)).color(t.text_secondary));
    a11y::live_status(&resp, &text);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
}

/// The Libraries section: each downloaded library with its version, credit and licence, and Update
/// and Remove. Remove asks first: the files can't be brought back by Undo.
fn manage(app: &mut FigApp, ui: &mut Ui, installed: &[&'static Library], c: &mut Choice) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.add_space(PAD - 4.0);
        if widgets::disclosure(ui, tr("Libraries"), c.libraries_open) {
            c.libraries_open = !c.libraries_open;
        }
    });
    if !c.libraries_open {
        return;
    }
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 4)).show(ui, |ui| {
        // Update is the person's own click, so it allows downloads for all libraries like Download
        // does; say so here, where it can be read before the click (a tooltip is not enough).
        let consent = tr("Update downloads a library again from the npm registry. Clicking Update also allows downloading icon libraries on this computer.");
        ui.add(egui::Label::new(egui::RichText::new(consent).font(regular(11.0)).color(t.text_secondary)).wrap());
        for &lib in installed {
            let state = icons::download_state(lib);
            let running = matches!(state, Some(Download::Running { .. }));
            ui.horizontal(|ui| {
                widgets::label(ui, lib.name, t.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(Download::Running { done, total }) = &state {
                        progress(ui, *done, *total);
                        return;
                    }
                    let remove = widgets::button(ui, tr("Remove"), false, true);
                    a11y::named_button(&remove, &action_name(tr("Remove"), lib.name));
                    if remove.clicked() {
                        c.confirm_remove = Some(lib.id);
                    }
                    if icons::up_to_date(lib) {
                        let resp = ui.label(egui::RichText::new(tr("Up to date")).font(regular(11.0)).color(t.text_secondary));
                        a11y::label(&resp, tr("Up to date"));
                    } else {
                        let update = widgets::button(ui, tr("Update"), false, true);
                        a11y::named_button(&update, &action_name(tr("Update"), lib.name));
                        let mb = lib.bytes().div_ceil(1 << 20);
                        let update = update.on_hover_text(trf(
                            "Downloads {mb} MB from the npm registry again and checks it before the copy on this computer is replaced.",
                            &[("mb", &mb)],
                        ));
                        if update.clicked() {
                            // The click is the person's own: it allows downloads like Download does.
                            match icons::allow_downloads() {
                                Ok(()) => {
                                    app.run("icons.update", json!({"library": lib.id}));
                                }
                                Err(e) => app.session.message = Some(e),
                            }
                        }
                    }
                });
            });
            let version = icons::installed_version(lib).unwrap_or_else(|| lib.version.to_string());
            widgets::label(ui, &trf("Version {version}", &[("version", &version)]), t.text_secondary);
            widgets::label(ui, &credit_line(lib), t.text_secondary);
            if let (Some(Download::Failed(error)), false) = (&state, running) {
                let resp = ui.label(egui::RichText::new(error).font(regular(11.0)).color(t.danger));
                a11y::live_status(&resp, error);
            }
            if c.confirm_remove == Some(lib.id) {
                widgets::label(
                    ui,
                    &trf(
                        "Remove {name} from this computer? This can't be undone. Icons already in your design stay; download the library again to get it back.",
                        &[("name", &lib.name)],
                    ),
                    t.text,
                );
                ui.horizontal(|ui| {
                    let yes = widgets::button(ui, tr("Remove"), true, true);
                    a11y::named_button(&yes, &action_name(tr("Remove"), lib.name));
                    if yes.clicked() {
                        c.confirm_remove = None;
                        if app.run("icons.remove", json!({"library": lib.id})).is_some() {
                            app.toast(trf("Removed {name}", &[("name", &lib.name)]));
                        }
                    }
                    if widgets::button(ui, tr("Cancel"), false, true).clicked() {
                        c.confirm_remove = None;
                    }
                });
            }
            ui.add_space(4.0);
        }
    });
    widgets::separator(ui);
}

/// A row with a label at the start and its control at the end.
fn setting_row(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        widgets::label(ui, label, t.text_secondary);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

fn variant_label(v: &str) -> &'static str {
    match v {
        "thin" => tr("Thin"),
        "light" => tr("Light"),
        "bold" => tr("Bold"),
        "fill" => tr("Fill"),
        "duotone" => tr("Duotone"),
        _ => tr("Regular"),
    }
}

/// Library and variant, search, size and colour.
fn controls(ui: &mut Ui, installed: &[&'static Library], lib: &Library, c: &mut Choice) {
    let w = ui.available_width();
    // The variant names are short; the library's name takes the rest.
    let variant_w = 84.0;
    let library_w = (w - PAD * 2.0 - 8.0 - variant_w).max(40.0);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        let r = widgets::dropdown(ui, lib.name, library_w, None);
        a11y::combo(&r, tr("Library"), lib.name, a11y::menu_open(&r));
        crate::right::menu_popup(&r).show(|ui| {
            for l in installed {
                if crate::right::menu_item(ui, l.name, "") {
                    c.library = l.id;
                    ui.close();
                }
            }
        });
        let r = widgets::dropdown(ui, variant_label(&c.variant), variant_w, None);
        a11y::combo(&r, tr("Style"), variant_label(&c.variant), a11y::menu_open(&r));
        crate::right::menu_popup(&r).show(|ui| {
            for v in lib.variants {
                if crate::right::menu_item(ui, variant_label(v), "") {
                    c.variant = v.to_string();
                    ui.close();
                }
            }
        });
    });
    let (row, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    let field = Rect::from_min_max(pos2(row.min.x + 12.0, row.min.y + 6.0), pos2(row.max.x - 12.0, row.max.y - 2.0));
    let r = widgets::search_box(ui, field, Id::unique("icons_search"), &mut c.query, tr("Search icons"));
    a11y::text(&r, tr("Search icons"), &c.query);
    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        c.query.clear();
    }
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 0)).show(ui, |ui| {
        setting_row(ui, tr("Size"), |ui| {
            if let Some(FieldEdit::Set(v) | FieldEdit::Scrub(v, _)) =
                widgets::number_field(ui, Id::unique("icons_size"), Lead::Named(tr("Size")), Some(c.size), "", SETTING_CONTROL, 1.0)
            {
                c.size = v.clamp(1.0, 4096.0);
            }
        });
        setting_row(ui, tr("Color"), |ui| {
            widgets::swatch_named(ui, &Paint::solid(c.color), 16.0, tr("Color"));
            if let Some(text) = widgets::text_field_named(ui, Id::unique("icons_color"), &c.color_text, SETTING_CONTROL - 24.0, tr("Color")) {
                if let Some(color) = Color::from_hex_or_name(&text) {
                    c.color = color.with_alpha(1.0);
                }
                c.color_text = c.color.to_hex();
            }
        });
    });
    ui.add_space(4.0);
}

/// The row the keys of tile `at` lead to: arrows by one tile or row, Home and End to the ends,
/// Page Up and Down by the rows in view. `across` tiles make a row of `len`; right and left swap in
/// a mirrored window.
fn key_target(ui: &Ui, at: usize, across: usize, len: usize, page_rows: usize, rtl: bool) -> Option<usize> {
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

/// The icons matching the search as tiles, with how many there are for a screen reader; returns
/// what was done to one.
fn tiles(ui: &mut Ui, lib: &'static Library, c: &Choice) -> Option<Act> {
    let t = Tokens::get(ui.ctx());
    let names = icons::names(lib, &c.variant);
    let found = icons::search(&names, &c.query);
    // The count is a live region: typing in the search box changes it away from the tiles.
    let summary = if found.is_empty() { tr("No icons match the search.").to_string() } else { trn("{n} icons", found.len(), &[]) };
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 6)).show(ui, |ui| {
        let resp = ui.add(egui::Label::new(egui::RichText::new(&summary).font(regular(11.0)).color(t.text_secondary)).wrap());
        a11y::live_status(&resp, &summary);
    });
    if found.is_empty() {
        return None;
    }
    let w = ui.available_width();
    let cols = (((w - PAD * 2.0 + GAP) / (TILE + GAP)).floor() as usize).max(1);
    // Tiles grow to fill the row.
    let tile_w = ((w - PAD * 2.0 - GAP * (cols - 1) as f32) / cols as f32).max(TILE);
    let rows = found.len().div_ceil(cols);
    let rtl = widgets::rtl(ui);
    let thumbs_id = Id::unique("icons_thumbs");
    let nav_id = Id::unique("icons_nav");
    // Taken out while tiles render: loading a texture locks the context.
    let mut thumbs: Thumbs = ui.data_mut(|d| d.remove_temp(thumbs_id)).unwrap_or_default();
    let mut nav: Nav = ui.data_mut(|d| d.remove_temp(nav_id)).unwrap_or_default();
    nav.current = nav.current.min(found.len() - 1);
    if thumbs.0.len() > MAX_THUMBS {
        thumbs.0.clear();
    }
    let mut budget = THUMBS_PER_FRAME;
    let mut act = None;
    let mut focus_at = None;
    let row_h = tile_w + GAP;
    let mut area = egui::ScrollArea::vertical().id_salt("icons_tiles").auto_shrink(false);
    // A tile the keys moved to, out of view: scroll its row in first.
    if let Some(p) = nav.pending.filter(|p| *p < found.len()) {
        let row = p / cols;
        if row < nav.visible.0 || row >= nav.visible.1 {
            area = area.vertical_scroll_offset(row as f32 * (row_h + ui.spacing().item_spacing.y));
        }
    }
    let pending = nav.pending.take();
    area.show_rows(ui, row_h, rows, |ui, range| {
        nav.visible = (range.start, range.end);
        for row in range {
            let (r, _) = ui.allocate_exact_size(vec2(w, row_h), Sense::hover());
            for (k, &name) in found.iter().skip(row * cols).take(cols).enumerate() {
                let idx = row * cols + k;
                let tile = Rect::from_min_size(pos2(r.min.x + PAD + k as f32 * (tile_w + GAP), r.min.y), vec2(tile_w, tile_w));
                let tile = widgets::flip_rect(rtl, r, tile);
                // One tab stop for all the tiles; the keys move it.
                let sense = if idx == nav.current { Sense::click_and_drag() } else { Sense::CLICK | Sense::DRAG };
                let id = Id::unique(("icon_tile", lib.id, &c.variant, name));
                let resp = ui.interact(tile, id, sense);
                a11y::button(&resp, name);
                a11y::ring_around(ui, tile, &resp);
                if pending == Some(idx) {
                    ui.memory_mut(|m| m.request_focus_with_filter(id, GRID_KEYS));
                    ui.scroll_to_rect(tile, None);
                }
                if resp.gained_focus() {
                    nav.current = idx;
                }
                if resp.has_focus() {
                    focus_at = Some(idx);
                    ui.memory_mut(|m| m.set_focus_lock_filter(id, GRID_KEYS));
                }
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(tile, CornerRadius::same(6), t.hover);
                }
                let key = (format!("{}/{}/{name}", lib.id, c.variant), t.icon);
                let tex = match thumbs.0.get(&key) {
                    Some(tex) => tex.clone(),
                    None if budget > 0 => {
                        budget -= 1;
                        let tex = thumbnail(ui.ctx(), lib, &c.variant, name, t.icon);
                        thumbs.0.insert(key, tex.clone());
                        tex
                    }
                    None => {
                        ui.ctx().request_repaint();
                        None
                    }
                };
                if let Some(tex) = &tex {
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), Rect::from_center_size(tile.center(), Vec2::splat(GLYPH)), uv, Color32::WHITE);
                }
                let resp =
                    resp.on_hover_text(trf("{name}\nDrag onto the canvas, or click to place it in the middle of the view.", &[("name", &name)]));
                if resp.drag_started() {
                    act = Some(Act::Drag(name.to_string(), tex.clone()));
                } else if resp.clicked() {
                    nav.current = idx;
                    act = Some(Act::Place(name.to_string()));
                }
            }
        }
    });
    if let Some(at) = focus_at {
        let rows_in_view = nav.visible.1.saturating_sub(nav.visible.0).max(1);
        if let Some(to) = key_target(ui, at, cols, found.len(), rows_in_view, rtl) {
            nav.current = to;
            nav.pending = Some(to);
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(thumbs_id, thumbs);
        d.insert_temp(nav_id, nav);
    });
    act
}

/// While an icon is dragged: a ghost at the pointer and, over the canvas, the frame or auto layout
/// slot it would drop into. Releasing over the canvas places it there; Escape cancels.
fn drag_feedback(app: &mut FigApp, ui: &mut Ui, c: &Choice) {
    let Some(drag) = ui.data(|d| d.get_temp::<IconDrag>(drag_id())) else { return };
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
        ghost(ui, p, drag.tex.as_ref());
    }
    if released || escaped {
        ui.data_mut(|d| d.remove::<IconDrag>(drag_id()));
        let ov = &mut app.session.tool.overlay;
        ov.drop_target = None;
        ov.insert_line = None;
        if let (true, false, Some(pt)) = (released, escaped, at) {
            place(app, drag.library, &drag.variant, &drag.name, c, Some((pt.x, pt.y)));
        }
    }
    ui.ctx().request_repaint();
}

/// The dragged icon on the tooltip layer, at the pointer.
fn ghost(ui: &Ui, p: Pos2, tex: Option<&egui::TextureHandle>) {
    let t = Tokens::get(ui.ctx());
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("icon_ghost")));
    let r = Rect::from_center_size(p, vec2(TILE, TILE));
    painter.rect_filled(r, CornerRadius::same(6), t.panel.gamma_multiply(0.9));
    painter.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    if let Some(tex) = tex {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex.id(), Rect::from_center_size(r.center(), Vec2::splat(GLYPH)), uv, Color32::WHITE.gamma_multiply(0.85));
    }
}

/// Icon `name` drawn in `tint` at a tile's size in physical pixels.
fn thumbnail(ctx: &egui::Context, lib: &Library, variant: &str, name: &str, tint: Color32) -> Option<egui::TextureHandle> {
    let (doc, id) = icons::preview(lib, variant, name, Color::from_rgba8(tint.r(), tint.g(), tint.b(), 255))?;
    let n = doc.node(id)?;
    let side = n.width.max(n.height);
    if side <= 0.0 {
        return None;
    }
    let pix = reissbrett_render::render_node(&doc, id, f64::from(GLYPH * ctx.pixels_per_point()) / side)?;
    let img = crate::render_worker::screen_image(&pix, doc.color_profile);
    Some(ctx.load_texture(format!("icon-{}-{variant}-{name}", lib.id), img, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where `key` takes the keyboard from tile `at` of `len`, four tiles to a row and three rows in view.
    fn after(key: Key, at: usize, len: usize, rtl: bool) -> Option<usize> {
        let input = egui::RawInput {
            events: vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
            ..Default::default()
        };
        let mut to = None;
        let mut out = egui::Context::default().run_ui(input, |ui| to = key_target(ui, at, 4, len, 3, rtl));
        // An unapplied texture change panics when the output is dropped.
        out.textures_delta.clear();
        to
    }

    #[test]
    fn the_arrow_keys_walk_the_grid_and_stop_at_its_ends() {
        let at = 9;
        assert!(after(Key::ArrowRight, at, 30, false) > Some(at) && after(Key::ArrowLeft, at, 30, false) < Some(at));
        assert!(after(Key::ArrowDown, at, 30, false) > after(Key::ArrowRight, at, 30, false), "down is a whole row");
        assert!(after(Key::ArrowUp, at, 30, false) < after(Key::ArrowLeft, at, 30, false), "up is a whole row");
        assert!(after(Key::PageDown, at, 30, false) > after(Key::ArrowDown, at, 30, false), "a page is more than a row");
        assert_eq!((after(Key::Home, at, 30, false), after(Key::End, at, 30, false)), (Some(0), Some(29)));
        assert_eq!(after(Key::ArrowLeft, 0, 30, false), None, "nothing before the first");
        assert_eq!(after(Key::ArrowRight, 29, 30, false), None, "nothing after the last");
        assert_eq!(after(Key::ArrowDown, 29, 30, false), None, "down from the last row stays");
        assert!(after(Key::ArrowDown, 27, 30, false) == Some(29), "down from a short last row lands on the last tile");
    }

    /// The tab with Phosphor downloaded (an empty variant folder is enough) and Bootstrap not:
    /// the nodes of its accessibility tree.
    fn tab_nodes() -> Vec<(egui::accesskit::Role, String, Option<egui::Rect>)> {
        let dir = std::env::temp_dir().join(format!("reissbrett-icons-panel-tests-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("phosphor").join("regular")).unwrap();
        icons::use_dir(dir);
        let mut u = crate::layers_drag_tests::Ui::new(reissbrett_engine::Session::new());
        u.ctx.enable_accesskit();
        u.app.ui.left_tab = crate::LeftTab::Icons;
        u.frame(vec![]);
        let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
        tree.into_iter()
            .map(|(_, n)| {
                let at = n.bounds().map(|b| Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32)));
                (n.role(), n.label().unwrap_or_default().to_string(), at)
            })
            .collect()
    }

    #[test]
    fn the_controls_of_the_tab_have_names_and_the_download_row_keeps_its_label_clear_of_the_button() {
        use egui::accesskit::Role;
        let nodes = tab_nodes();
        let named = |role: Role, name: &str| nodes.iter().any(|(r, n, _)| *r == role && n == name);
        assert!(named(Role::ComboBox, tr("Library")), "the library dropdown has a name");
        assert!(named(Role::ComboBox, tr("Style")), "the variant dropdown has a name");
        assert!(named(Role::TextInput, tr("Search icons")), "the search field has a name");
        // The name of a button starts with its visible label.
        let download = nodes.iter().find(|(r, n, _)| *r == Role::Button && n.starts_with(tr("Download"))).expect("a Download button");
        assert!(download.1.contains(icons::LIBRARIES[1].name), "{}", download.1);
        // The label of the row above the button doesn't share its line: the button is below it.
        let label =
            nodes.iter().find(|(r, n, _)| *r != Role::Button && n.contains(icons::LIBRARIES[1].name) && n.contains(icons::LIBRARIES[1].licence));
        if let (Some((_, _, Some(label))), (_, _, Some(button))) = (label, download) {
            assert!(label.max.y <= button.min.y, "{label:?} above {button:?}");
        }
    }

    #[test]
    fn a_mirrored_window_swaps_left_and_right() {
        let at = 9;
        assert_eq!(after(Key::ArrowRight, at, 30, true), after(Key::ArrowLeft, at, 30, false));
        assert_eq!(after(Key::ArrowLeft, at, 30, true), after(Key::ArrowRight, at, 30, false));
    }
}
