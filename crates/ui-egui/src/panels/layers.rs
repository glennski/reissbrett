//! The left panel: file header, File/Assets tabs, pages and the layers tree.

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use reissbrett_doc::{Document, NodeId, NodeKind};
use reissbrett_engine::live::BranchList;
use serde_json::json;

use crate::a11y::{self, Region, RowInfo, Tip};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::{FigApp, LeftTab};

pub const ROW: f32 = 32.0;
/// A page row's height and the gap between two rows (32 + 4).
const LAYER_ROW: f32 = 32.0;
const LAYER_GAP: f32 = 4.0;
/// A layer row's height and the gap between two rows of the tree (28 + 2).
const TREE_ROW: f32 = 28.0;
const TREE_GAP: f32 = 2.0;
const LAYER_ICON: f32 = 16.0;
const LAYER_FONT: f32 = crate::widgets::CONTROL_FONT;
/// A panel section's title ("Pages", "Layers"): the right panel's section header size
/// ([`crate::widgets::section_header`]), semibold; the rows are in its regular cut.
const SECTION_FONT: f32 = crate::widgets::CONTROL_FONT;
/// The step of one level of nesting, and how many levels show as indentation: a deeper row stays at
/// the third level's indent and takes a guide line (its real depth is in its tooltip and its
/// accessible level).
const LAYER_INDENT: f32 = 8.0;
const INDENT_LEVELS: usize = 3;
/// Where a row's content starts, inside the row: the 12 pt disclosure slot, 4 to the icon, 4 more
/// to the name (so the icon and name are `ICON_AT` and `NAME_AT` from the disclosure's start).
const LAYER_PAD: f32 = 8.0;
const ICON_AT: f32 = 16.0;
const NAME_AT: f32 = 36.0;
/// The room a name keeps before the indent gives way, in a narrow panel.
const NAME_KEEPS: f32 = 100.0;
/// The width over which a cut name fades out.
const NAME_FADE: f32 = 14.0;
/// How long the pointer rests on a cut name before it moves, and how fast it then moves (pt/s).
const SCROLL_DELAY: f64 = 0.5;
const SCROLL_SPEED: f64 = 50.0;

/// The radius of a page or layer row: the panel surface's R20 less the 8 pt it sits in from it.
pub(crate) fn row_radius() -> CornerRadius {
    crate::theme::concentric(crate::theme::RADIUS_PANEL, crate::theme::WORKSPACE_INSET, ROW)
}

/// A selected layer's row: the neutral tone of the design's selected row (Zinc 700 in the dark
/// theme), not the accent.
pub(crate) fn selected_fill(t: &Tokens) -> Color32 {
    t.border
}

/// The rows inside a selected layer: a lighter tone of the selected one.
pub(crate) fn child_fill(t: &Tokens) -> Color32 {
    t.border.gamma_multiply(0.45)
}

/// A hovered row: lighter still, so it never reads as selected.
fn hover_fill(t: &Tokens) -> Color32 {
    t.border.gamma_multiply(0.3)
}

/// The rail's card.
const RAIL_CARD: f32 = 56.0;
/// The card's top above the first item: the main menu and the line under it.
const RAIL_HEAD: f32 = 72.0;
/// The room under the last item, so its label clears the card's rounded corners.
const RAIL_FOOT: f32 = 12.0;
/// The rail's column, the floating card and the space on each side of it, at its narrowest.
pub const RAIL_WIDTH: f32 = RAIL_CARD + 2.0 * crate::theme::WORKSPACE_INSET;
/// The column with English labels, where "Variables" widens it (RSB-75).
#[cfg(test)]
pub const RAIL_WIDTH_EN: f32 = RAIL_WIDTH + 8.0;
/// The room left of the widest label and right of it.
const RAIL_PAD: f32 = 8.0;
/// The widest the card grows for a long label; past that the label is cut.
const RAIL_CARD_MAX: f32 = 112.0;
/// Size of the rail's tab icons: 20 pt, which `icons::paint` draws at 20 pt at 100 % and 200 %
/// display scale.
const RAIL_ICON: f32 = 20.0;
/// The round indicator of the active rail item (the design's `rail/indicator-size`).
const RAIL_INDICATOR: f32 = 40.0;
/// One rail item's height (the design's `rail/item-height`).
const RAIL_ITEM: f32 = 68.0;

/// A boolean operation's icon.
pub fn op_icon(op: reissbrett_doc::BoolOp) -> Icon {
    match op {
        reissbrett_doc::BoolOp::Union => Icon::Union,
        reissbrett_doc::BoolOp::Subtract => Icon::Subtract,
        reissbrett_doc::BoolOp::Intersect => Icon::Intersect,
        reissbrett_doc::BoolOp::Exclude => Icon::Exclude,
    }
}

pub fn node_icon(doc: &Document, id: NodeId) -> Icon {
    let Some(n) = doc.node(id) else { return Icon::Rectangle };
    // An operand combining by an operation other than its group's shows that operation.
    if let Some(op) = reissbrett_engine::booleans::distinct_op(doc, id) {
        return op_icon(op);
    }
    match &n.kind {
        NodeKind::Page { .. } => Icon::Page,
        NodeKind::Frame if reissbrett_engine::components::is_slot(doc, id) => Icon::Slot,
        NodeKind::Frame => {
            if let Some(l) = &n.layout {
                match l.mode {
                    reissbrett_doc::LayoutMode::Vertical => Icon::LayerStack,
                    reissbrett_doc::LayoutMode::Grid => Icon::LayoutGrid,
                    _ => Icon::LayerRow,
                }
            } else {
                Icon::LayerFrame
            }
        }
        NodeKind::Group => Icon::Group,
        NodeKind::Section { .. } => Icon::Section,
        NodeKind::Rectangle => {
            if n.fills.iter().any(|f| matches!(f.kind, reissbrett_color::PaintKind::Image(_))) {
                Icon::Image
            } else {
                Icon::Rectangle
            }
        }
        NodeKind::Ellipse { .. } => Icon::Ellipse,
        NodeKind::Polygon { .. } => Icon::Polygon,
        NodeKind::Star { .. } => Icon::Star,
        NodeKind::Line => {
            if n.stroke.cap_end.is_arrow() {
                Icon::Arrow
            } else {
                Icon::Line
            }
        }
        NodeKind::Vector { .. } => Icon::Vector,
        NodeKind::Text(_) => Icon::LayerText,
        NodeKind::BooleanOp { op } => op_icon(*op),
        NodeKind::Component { .. } => Icon::MainComponent,
        NodeKind::ComponentSet { .. } => Icon::ComponentSet,
        NodeKind::Instance { .. } => Icon::Instance,
        NodeKind::Slice => Icon::Slice,
    }
}

/// What the rail holds below the main menu: each item's icon, name and the panel it opens
/// (`None`: the variables window).
fn rail_items(app: &FigApp) -> Vec<(Icon, &'static str, Option<LeftTab>)> {
    let mut items = vec![
        (Icon::Page, tr("File"), Some(LeftTab::File)),
        (Icon::Assets, tr("Assets"), Some(LeftTab::Assets)),
        (Icon::ContextNote, tr("Context"), Some(LeftTab::Context)),
        (Icon::Variables, tr("Variables"), None),
    ];
    // The Agent sits with the file tabs on the desktop: it takes the whole panel while it is open.
    #[cfg(not(target_arch = "wasm32"))]
    items.insert(2, (Icon::Comment, tr("Agent"), Some(LeftTab::Agent)));
    // The browser build has the tab too, and says there that icon libraries need the desktop app.
    items.insert(2, (Icon::Star, tr("Icons"), Some(LeftTab::Icons)));
    if crate::dialogs::plugins_ui::any_docked(app) {
        items.push((Icon::Actions, tr("Plugins"), Some(LeftTab::Plugins)));
    }
    items
}

/// The card for a widest label `widest` wide in a window `window` wide: the label and its
/// padding, at least the design's width, at most a fifth of the window.
fn card_width(widest: f32, window: f32) -> f32 {
    (widest + 2.0 * RAIL_PAD).ceil().min(RAIL_CARD_MAX).min(window * 0.2).max(RAIL_CARD)
}

/// The rail's column, as wide as the widest label it shows needs in the language and scale on
/// screen (RSB-75).
pub(crate) fn rail_width(app: &FigApp, ctx: &egui::Context) -> f32 {
    let measure = |label: &str| ctx.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), regular(11.0), Color32::PLACEHOLDER).size().x);
    let widest = rail_items(app).into_iter().map(|(_, label, _)| measure(label)).fold(0.0, f32::max);
    card_width(widest, ctx.content_rect().width()) + 2.0 * crate::theme::WORKSPACE_INSET
}

/// The rail's floating card in its `column`: inset from the window's edge and as high as what it
/// holds (never past the column).
pub(crate) fn rail_card(app: &FigApp, column: Rect) -> Rect {
    let inset = crate::theme::WORKSPACE_INSET;
    let height = RAIL_HEAD + RAIL_ITEM * rail_items(app).len() as f32 + RAIL_FOOT;
    let top = column.min.y + inset;
    let height = height.min((column.max.y - inset - top).max(0.0));
    let width = (column.width() - 2.0 * inset).max(RAIL_CARD);
    Rect::from_min_size(pos2(column.center().x - width / 2.0, top), vec2(width, height))
}

/// The slim icon rail at the far left, a floating card: main menu, File, Assets, Variables. Returns
/// whether one of its controls has the keyboard.
pub fn rail(app: &mut FigApp, ui: &mut Ui) -> bool {
    let t = Tokens::get(ui.ctx());
    let card = rail_card(app, ui.max_rect());
    let radius = crate::theme::RADIUS_PANEL;
    ui.painter().add(crate::surface::fill(ui.ctx(), card, radius, crate::surface::Material::Panel));
    crate::theme::float_outline(ui.painter(), card, radius, &t);
    // What the card holds is centred in it and stays in it.
    let r = card;
    ui.shrink_clip_rect(card);
    let mut y = card.min.y + 16.0;
    // Main menu (logo).
    let lr = Rect::from_center_size(pos2(r.center().x, y + 16.0), vec2(36.0, 32.0));
    let lresp = ui.interact(lr, ui.scope_id().with("rail_menu"), Sense::click()).tip(tr("Main menu"));
    crate::anim::wash_on(ui, &lresp, app.ui.main_menu, lr, CornerRadius::same(6), t.rail_hover);
    icons::paint(ui.painter(), Rect::from_center_size(lr.center(), vec2(18.0, 18.0)), Icon::Logo, t.icon);
    let mut focused = lresp.has_focus();
    if lresp.clicked() {
        app.ui.main_menu = !app.ui.main_menu;
    }
    if app.ui.main_menu {
        a11y::popup(&mut app.ui.nav, lresp.id, crate::menus::main_menu_id());
    }
    y += 44.0;
    ui.painter().line_segment([pos2(r.min.x + 12.0, y), pos2(r.max.x - 12.0, y)], Stroke::new(1.0, t.separator));
    y += 12.0;
    let items = rail_items(app);
    for (icon, label, tab) in items {
        // The design's 68 pt slot: a 40 pt round indicator 4 pt in, the label under it.
        let ir = Rect::from_center_size(pos2(r.center().x, y + 24.0), Vec2::splat(RAIL_INDICATOR));
        let hit = Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, y + RAIL_ITEM));
        let resp = ui.interact(hit, ui.scope_id().with(("rail", label)), Sense::click()).tip(label);
        focused |= resp.has_focus();
        let active = tab.is_some_and(|tb| tb == app.ui.left_tab && !app.ui.left_collapsed && !app.ui.versions.open);
        if tab.is_some() {
            a11y::tab(&resp, label, active);
        }
        // The light rail is as light as the selected row: its active circle is the hover tone
        // there, so it still shows (colour alone must not carry the state).
        let round = CornerRadius::same((RAIL_INDICATOR / 2.0) as u8);
        crate::anim::state_wash(
            ui,
            &resp,
            active,
            ir,
            round,
            if t.dark { t.selected_row } else { t.rail_hover },
            if t.dark { t.rail_hover } else { t.rail_hover.gamma_multiply(0.55) },
        );
        icons::paint(ui.painter(), Rect::from_center_size(ir.center(), Vec2::splat(RAIL_ICON)), icon, if active { t.accent_text } else { t.icon });
        let shown = crate::widgets::elide_font(ui, label, (r.width() - 2.0 * RAIL_PAD).max(0.0), regular(11.0));
        ui.painter().text(pos2(r.center().x, y + 56.5), Align2::CENTER_CENTER, shown, regular(11.0), if active { t.text } else { t.text_secondary });
        if resp.clicked() {
            match tab {
                Some(tb) => {
                    // Leaving the version history shows the tab rather than collapsing it.
                    if active {
                        app.ui.close_left_panel();
                    } else {
                        app.ui.left_tab = tb;
                        app.ui.open_left_panel();
                    }
                    app.ui.versions = Default::default();
                    // Remember whether the window should open on the Agent tab next time.
                    #[cfg(not(target_arch = "wasm32"))]
                    app.chat.remember_tab(tb == LeftTab::Agent && !app.ui.left_collapsed);
                }
                None => {
                    app.ui.variables.get_or_insert_with(Default::default);
                }
            }
        }
        y += RAIL_ITEM;
    }
    focused
}

/// Draw the left panel: versions when open, otherwise the file/Assets header with in-place
/// file rename, branch/version menu and collapse control, followed by Pages and Layers or Assets.
pub fn left_panel(app: &mut FigApp, ui: &mut Ui) {
    if app.ui.versions.open {
        crate::versions::panel(app, ui);
        return;
    }
    // The Agent tab is the conversation alone: no file header, Pages or Layers.
    #[cfg(not(target_arch = "wasm32"))]
    if app.ui.left_tab == LeftTab::Agent {
        crate::chat::panel(app, ui);
        return;
    }
    let t = Tokens::get(ui.ctx());
    let full = ui.max_rect();
    // Header: file name (or "Assets") + branch menu + collapse.
    let (head, _) = ui.allocate_exact_size(vec2(full.width(), 64.0), Sense::hover());
    // Laid out left to right, mirrored inside the header in a right-to-left window.
    let rtl = crate::widgets::rtl(ui);
    let align = if rtl { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    let fx = |x: f32| crate::widgets::flip_x(rtl, head, x);
    if let Some(title) = match app.ui.left_tab {
        LeftTab::Assets => Some(tr("Assets")),
        LeftTab::Plugins => Some(tr("Plugins")),
        // Reached only in the browser build, where the tab has no conversation.
        LeftTab::Agent => Some(tr("Agent")),
        LeftTab::Icons => Some(tr("Icons")),
        LeftTab::Context => Some(tr("Context documents")),
        LeftTab::File => None,
    } {
        ui.painter().text(pos2(fx(head.min.x + 16.0), head.min.y + 24.0), align, title, semibold(13.0), t.text);
    } else {
        let main_idx = reissbrett_engine::branches::file_tab(&app.session);
        let on_branch = app.session.ds().ok().is_some_and(|d| d.branch_of.is_some());
        let nr = Rect::from_min_max(pos2(head.min.x + 14.0, head.min.y + 14.0), pos2(head.max.x - 52.0, head.min.y + 34.0));
        let nr = crate::widgets::flip_rect(rtl, head, nr);
        let start = std::mem::take(&mut app.ui.rename_file);
        if on_branch {
            let main_name = app.session.docs.get(main_idx).map(|d| d.doc.name.clone()).unwrap_or_default();
            let text_w = (nr.width() - 4.0).max(0.0);
            let shown = crate::widgets::elide_font(ui, &main_name, text_w, semibold(13.0));
            let tx = if rtl { nr.max.x - 2.0 } else { nr.min.x + 2.0 };
            ui.painter().text(pos2(tx, nr.center().y), align, &shown, semibold(13.0), t.text);
            let resp = ui.interact(nr, ui.scope_id().with("branch_main_name"), Sense::hover());
            a11y::label(&resp, &main_name);
            if shown != main_name {
                resp.on_hover_text(&main_name);
            }
        } else {
            let name = app.session.doc().map(|d| d.name.clone()).unwrap_or_default();
            if let (Some(new), _) = crate::widgets::rename_field(ui, Id::unique("filename"), &name, nr, semibold(13.0), start) {
                app.run("file.rename", json!({"name": new}));
            }
        }
        branch_header(app, ui, head, rtl);
    }
    let hr = Rect::from_center_size(pos2(fx(head.max.x - 16.0 - 12.0), head.min.y + 24.0), vec2(24.0, 24.0));
    // Minimize, by the file name: "click Minimize next to the file name to collapse the
    // navigation bar, left sidebar, and right sidebar" (Explore the navigation bar and left sidebar).
    let hresp = ui.interact(hr, ui.scope_id().with("hideui"), Sense::click()).tip(tr("Minimize"));
    crate::anim::wash(ui, &hresp, hr, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(hr), Icon::Panels, t.icon);
    if hresp.clicked() {
        app.run("view.minimize", json!({}));
    }
    // The divider has a 16 pt side inset (the panel's rounded surface is not crossed edge to edge).
    ui.painter().line_segment([head.left_bottom() + vec2(16.0, 0.0), head.right_bottom() - vec2(16.0, 0.0)], Stroke::new(1.0, t.border));
    match app.ui.left_tab {
        // The browser build has no agent: its tab shows the file.
        LeftTab::File | LeftTab::Agent => {
            pages(app, ui);
            layers(app, ui);
        }
        #[cfg(not(target_arch = "wasm32"))]
        LeftTab::Icons => crate::icons_panel::show(app, ui),
        // Icon libraries are downloaded to a folder, which a page doesn't have.
        #[cfg(target_arch = "wasm32")]
        LeftTab::Icons => {
            let t = Tokens::get(ui.ctx());
            let note = tr("Icon libraries aren't available in the browser. They are downloaded to a folder on your computer; use the desktop app.");
            crate::widgets::note(ui, note, t.text_secondary);
            crate::icon_sets_panel::show(app, ui);
        }
        LeftTab::Assets => crate::assets_panel::show(app, ui),
        LeftTab::Context => crate::context_panel::show(app, ui),
        LeftTab::Plugins => crate::dialogs::plugins_ui::docked(app, ui),
    }
}

/// Branch and version control trigger below the file name: shows Main or the active branch,
/// with a menu to switch or create branches, review and merge, save a version, or open history.
fn branch_header(app: &mut FigApp, ui: &mut Ui, head: Rect, rtl: bool) {
    use reissbrett_engine::branches::BranchState;

    enum MenuAction {
        SwitchMain(u64),
        OpenBranch(String),
        Review,
        Archive,
        CreateBranch(u64, bool),
        SaveVersion,
        ShowHistory,
        Retry,
    }

    let t = Tokens::get(ui.ctx());
    let main_idx = reissbrett_engine::branches::file_tab(&app.session);
    let current_branch_id: Option<String> = app.session.ds().ok().and_then(|d| d.branch_of.as_ref().map(|(_, id)| id.clone()));
    let (main_uid, main_name, branches): (u64, String, Vec<(String, String, BranchState)>) = app
        .session
        .docs
        .get(main_idx)
        .map(|m| (m.uid, m.doc.name.clone(), m.branches.iter().map(|b| (b.id.clone(), b.name.clone(), b.state)).collect()))
        .unwrap_or_default();
    let main_in_window = app.shows(main_uid);
    // The server has not yet said which branches the file has: what is listed is unfinished, so
    // neither "no branches" nor a count is claimed until it has (RSB-184).
    let list = app.session.branch_list(main_uid);
    let loading = list == BranchList::Loading;
    let unavailable = list == BranchList::Unavailable;
    let slow = loading && branches_slow(ui, main_uid);
    if !loading {
        branches_settled(ui, main_uid);
    }
    let active_count = branches.iter().filter(|(_, _, s)| *s == BranchState::Active).count();
    let current_branch = current_branch_id.as_deref().and_then(|id| branches.iter().find(|(bid, _, _)| bid == id));

    let state_label = |state: BranchState| match state {
        BranchState::Active => tr("Active"),
        BranchState::Merged => tr("Merged"),
        BranchState::Archived => tr("Archived"),
    };

    let (label, on_active_branch, font, text_col, icon_col) = match current_branch {
        None if loading => (tr("Main").to_string(), false, regular(11.0), t.text_secondary, t.icon_secondary),
        Some((_, bname, BranchState::Active)) => (bname.clone(), true, semibold(11.0), t.accent_text, t.accent_text),
        Some((_, bname, st)) => (format!("{bname} · {}", state_label(*st)), false, regular(11.0), t.text_secondary, t.icon_secondary),
        None if active_count > 0 => {
            (trf("Main · {n}", &[("n", &active_count.to_string())]), false, regular(11.0), t.text_secondary, t.icon_secondary)
        }
        None => (tr("Main").to_string(), false, regular(11.0), t.text_secondary, t.icon_secondary),
    };

    const ICON_W: f32 = 12.0;
    const CHEV_W: f32 = 10.0;
    const PAD_X: f32 = 6.0;
    const GAP: f32 = 4.0;
    let max_pill_w = (head.width() - 24.0).max(40.0);
    let max_label_w = (max_pill_w - PAD_X * 2.0 - ICON_W - CHEV_W - GAP * 2.0).max(16.0);
    let shown = crate::widgets::elide_font(ui, &label, max_label_w, font.clone());
    let galley = ui.painter().layout_no_wrap(shown, font, Color32::PLACEHOLDER);
    let pill_w = (PAD_X * 2.0 + ICON_W + GAP + galley.size().x + GAP + CHEV_W).min(max_pill_w);
    let pill_ltr = Rect::from_min_size(pos2(head.min.x + 10.0, head.min.y + 35.0), vec2(pill_w, 24.0));
    let pill = crate::widgets::flip_rect(rtl, head, pill_ltr);

    let tip = match current_branch {
        Some(_) => trf("Branch of {file}", &[("file", &main_name)]),
        None if loading => tr("Loading branches …").to_string(),
        None if unavailable => tr("Branches may be out of date").to_string(),
        None => tr("Branches and version history").to_string(),
    };
    let resp = ui.interact(pill, Id::unique("branch_menu_button"), Sense::click()).tip(&tip);
    let open = a11y::menu_open(&resp);
    let a11y_label = if loading {
        trf("{label}, loading branches", &[("label", &label)])
    } else if unavailable {
        trf("{label}, branches may be out of date", &[("label", &label)])
    } else {
        trf("{label}, branches and version history", &[("label", &label)])
    };
    a11y::menu_button(&resp, &a11y_label, open);
    a11y::ring_around(ui, pill, &resp);

    crate::anim::state_wash(ui, &resp, open, pill, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.selected_row, t.hover);

    let (text_col, icon_col, chev_col) = if open { (t.accent_text, t.accent_text, t.accent_text) } else { (text_col, icon_col, t.icon_secondary) };
    let cy = pill.center().y;
    if rtl {
        let icon_x = pill.max.x - PAD_X - ICON_W / 2.0;
        let text_x = pill.max.x - PAD_X - ICON_W - GAP - galley.size().x;
        let chev_x = pill.min.x + PAD_X + CHEV_W / 2.0;
        icons::paint(ui.painter(), Rect::from_center_size(pos2(icon_x, cy), Vec2::splat(ICON_W)), Icon::Branch, icon_col);
        ui.painter().galley(pos2(text_x, cy - galley.size().y / 2.0), galley, text_col);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(chev_x, cy), Vec2::splat(CHEV_W)), Icon::Chevron, chev_col);
    } else {
        let icon_x = pill.min.x + PAD_X + ICON_W / 2.0;
        let text_x = pill.min.x + PAD_X + ICON_W + GAP;
        let chev_x = pill.max.x - PAD_X - CHEV_W / 2.0;
        icons::paint(ui.painter(), Rect::from_center_size(pos2(icon_x, cy), Vec2::splat(ICON_W)), Icon::Branch, icon_col);
        ui.painter().galley(pos2(text_x, cy - galley.size().y / 2.0), galley, text_col);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(chev_x, cy), Vec2::splat(CHEV_W)), Icon::Chevron, chev_col);
    }

    let mut chosen = None;
    let save_key = crate::shortcuts::shortcut("file.saveVersion").unwrap_or("");
    crate::right::menu_popup(&resp).width(220.0).show(|ui| {
        if crate::right::menu_check(ui, current_branch_id.is_none(), tr("Main"), "") {
            if current_branch_id.is_some() {
                chosen = Some(MenuAction::SwitchMain(main_uid));
            }
            ui.close();
        }
        if loading {
            branches_loading_rows(ui, branches.is_empty(), slow);
        }
        if unavailable && branches_unavailable_rows(ui) {
            chosen = Some(MenuAction::Retry);
            ui.close();
        }
        for (id, bname, st) in &branches {
            let is_cur = current_branch_id.as_deref() == Some(id.as_str());
            if *st != BranchState::Active && !is_cur {
                continue;
            }
            let row_label = if *st == BranchState::Active { bname.clone() } else { format!("{bname} · {}", state_label(*st)) };
            if crate::right::menu_check(ui, is_cur, &row_label, "") {
                if !is_cur {
                    chosen = Some(MenuAction::OpenBranch(id.clone()));
                }
                ui.close();
            }
        }
        ui.separator();
        if on_active_branch {
            if crate::right::menu_item_beside_checks(ui, tr("Review and merge"), "") {
                chosen = Some(MenuAction::Review);
                ui.close();
            }
            if crate::right::menu_item_beside_checks(ui, tr("Archive branch"), "") {
                chosen = Some(MenuAction::Archive);
                ui.close();
            }
            ui.separator();
        }
        if main_in_window && crate::right::menu_item_beside_checks(ui, tr("Create branch…"), "") {
            chosen = Some(MenuAction::CreateBranch(main_uid, current_branch_id.is_some()));
            ui.close();
        }
        if crate::right::menu_item_beside_checks(ui, tr("Save to version history…"), save_key) {
            chosen = Some(MenuAction::SaveVersion);
            ui.close();
        }
        if crate::right::menu_item_beside_checks(ui, tr("Show version history"), "") {
            chosen = Some(MenuAction::ShowHistory);
            ui.close();
        }
    });

    match chosen {
        Some(MenuAction::SwitchMain(uid)) => crate::windows::focus_doc(app, ui.ctx(), uid),
        Some(MenuAction::OpenBranch(id)) => {
            let open_uid = reissbrett_engine::branches::tab_of(&app.session, main_uid, &id).and_then(|i| app.session.docs.get(i)).map(|d| d.uid);
            if let Some(uid) = open_uid
                && !app.shows(uid)
            {
                crate::windows::focus_doc(app, ui.ctx(), uid);
            } else {
                app.run("branch.open", json!({"id": id}));
            }
        }
        Some(MenuAction::Review) => crate::branch_ui::open(app, None),
        Some(MenuAction::Archive) => {
            if app.run("branch.archive", json!({})).is_some() {
                app.toast(tr("Branch archived"));
            }
        }
        Some(MenuAction::CreateBranch(uid, from_branch)) => {
            if from_branch {
                crate::windows::focus_doc(app, ui.ctx(), uid);
            }
            crate::versions::start_branch(app);
        }
        Some(MenuAction::Retry) => {
            app.run("collab.reconnect", json!({}));
        }
        Some(MenuAction::SaveVersion) => crate::versions::start_save(app),
        Some(MenuAction::ShowHistory) => {
            app.run("file.versionHistory", json!({}));
        }
        None => {}
    }
}

/// The branch menu while the server has not said which branches there are: a status line that
/// screen readers announce once, and, with none known yet, stable placeholder bars. Branches that
/// are known stay listed below it (RSB-184).
fn branches_loading_rows(ui: &mut Ui, none_known: bool, slow: bool) {
    crate::loading::busy_line(ui, if slow { tr("Still loading branches …") } else { tr("Loading branches …") });
    if none_known {
        for w in [0.7, 0.45, 0.6] {
            crate::loading::skeleton_line(ui, ui.available_width() * w, 8.0);
            ui.add_space(4.0);
        }
    }
}

/// How long the branch list may load before the menu says it takes longer than usual.
const BRANCHES_SLOW_AFTER_S: f64 = 8.0;

/// Whether the branch list of `uid` has been loading for [`BRANCHES_SLOW_AFTER_S`]. The start is
/// kept per file in the egui memory and forgotten by [`branches_settled`].
fn branches_slow(ui: &Ui, uid: u64) -> bool {
    let now = ui.input(|i| i.time);
    let since = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("branches-loading-since").with(uid), || now));
    now - since > BRANCHES_SLOW_AFTER_S
}

/// The branch list of `uid` is no longer loading: the next load counts from its own start.
fn branches_settled(ui: &Ui, uid: u64) {
    ui.data_mut(|d| d.remove::<f64>(Id::unique("branches-loading-since").with(uid)));
}

/// The branch menu when the connection to the session is lost for good: what is listed may be
/// out of date, and a retry joins the session again. True when the retry was chosen.
fn branches_unavailable_rows(ui: &mut Ui) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tr("Branches may be out of date")).font(regular(12.0)).color(t.text_secondary));
    let retry = crate::right::menu_item_beside_checks(ui, tr("Try again"), "");
    ui.separator();
    retry
}

/// Draw the page list with open/search/add controls, filtering, selection, rename,
/// reorder/drag and layer drop-to-page; Dev Mode allows opening pages but blocks mutations.
fn pages(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // Dev Mode only inspects: rows open pages, but don't add, rename, reorder, duplicate or delete.
    let dev = app.ui.right_tab == crate::RightTab::Inspect;
    if dev {
        app.ui.rename_page = None;
    }
    let w = ui.available_width();
    let (hr, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    let rtl = crate::widgets::rtl(ui);
    let fx = |x: f32| crate::widgets::flip_x(rtl, hr, x);
    let toggle = crate::widgets::flip_rect(rtl, hr, Rect::from_min_size(hr.min, vec2(w - 40.0, 40.0)));
    let tresp = ui.interact(toggle, ui.scope_id().with("pages_toggle"), Sense::click());
    a11y::toggle(&tresp, tr("Pages"), app.ui.pages_open);
    let start = if rtl { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    ui.painter().text(pos2(fx(hr.min.x + 16.0), hr.center().y), start, tr("Pages"), semibold(SECTION_FONT), t.text);
    if tresp.clicked() {
        app.ui.pages_open = !app.ui.pages_open;
    }
    let sr = Rect::from_center_size(pos2(fx(hr.max.x - 50.0), hr.center().y), vec2(24.0, 24.0));
    let sresp = ui.interact(sr, ui.scope_id().with("lsearch"), Sense::click()).tip(tr("Search pages"));
    crate::anim::wash_on(ui, &sresp, app.ui.page_search, sr, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(sr), Icon::Search, t.icon);
    let search_id = Id::unique("page_search_field");
    if sresp.clicked() {
        app.ui.page_search = !app.ui.page_search;
        app.ui.page_filter.clear();
        if app.ui.page_search {
            app.ui.pages_open = true;
        }
    }
    let ar = Rect::from_center_size(pos2(fx(hr.max.x - 22.0), hr.center().y), vec2(24.0, 24.0));
    let aresp = ui.interact(ar, ui.scope_id().with("addpage"), Sense::click()).tip(tr("Add new page"));
    crate::anim::wash(ui, &aresp, ar, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(ar), Icon::Plus, t.icon);
    if aresp.clicked() {
        app.ui.pages_focus = app.session.ds().ok().map(|d| d.uid);
        if !crate::menus::dev_mode_refuses(app, "page.add") {
            app.run("page.add", json!({}));
        }
    }
    if !app.ui.pages_open {
        return;
    }
    if app.ui.page_search {
        search_field(ui, w, search_id, tr("Search pages"), &mut app.ui.page_filter, &mut app.ui.page_search, sresp.clicked());
    }
    let Ok(ds) = app.session.ds() else { return };
    let pages: Vec<(NodeId, String, bool)> =
        ds.doc.pages.iter().filter_map(|p| ds.doc.node(*p).map(|n| (*p, n.name.clone(), ds.doc.is_divider(*p)))).collect();
    let filter = app.ui.page_filter.trim().to_lowercase();
    let filtering = !filter.is_empty();
    let cur = ds.page;
    let uid = ds.uid;
    let sel = ds.selection.clone();
    let mut select = None;
    let mut rename_done: Option<(NodeId, String)> = None;
    // Layers dragged from the list onto another page move there.
    let dragging: Option<NodeId> = ui.data(|d| d.get_temp(layer_drag_id()));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut move_to: Option<(NodeId, String)> = None;
    // Pages are dragged up and down the list to reorder them.
    let mut reorder = crate::list_drag::ListDrag::in_order(ui, "pages");
    let page_key = (uid, cur);
    let scroll_to_cur = app.ui.pages_seen_page != Some(page_key);
    let mut current_row_rendered = false;
    // A long list scrolls in its own area, so the layers keep their room below it.
    let max_h = pages_list_height(app.ui.pages_height, ui.available_height());
    let mut moved = egui::ScrollArea::vertical().id_salt("pages_list").max_height(max_h).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = LAYER_GAP;
        for (k, (id, name, divider)) in pages.iter().cloned().enumerate() {
            if filtering && (divider || !name.to_lowercase().contains(&filter)) {
                continue;
            }
            let sense = if filtering { Sense::click() } else { Sense::click_and_drag() };
            let (r, resp) = ui.allocate_exact_size(vec2(w, LAYER_ROW), sense);
            if dev && resp.drag_started() {
                crate::menus::dev_mode_refuses(app, "page.move");
            }
            if id == cur {
                current_row_rendered = true;
                if scroll_to_cur {
                    ui.scroll_to_rect(r, None);
                }
            }
            if !filtering && !dev {
                reorder.row_by(&resp, k, r, || if divider { tr("Divider").to_string() } else { name.clone() });
            }
            a11y::list_item(&resp, if divider { tr("Divider") } else { &name }, id == cur);
            let r = r.shrink2(vec2(8.0, 0.0));
            a11y::ring_around(ui, r, &resp);
            let renaming = app.ui.rename_page.as_ref().is_some_and(|(i, _)| *i == id);
            if divider && !renaming {
                // A divider is a line between pages: it opens nothing and takes no layers.
                ui.painter().line_segment([pos2(r.min.x + 10.0, r.center().y), pos2(r.max.x - 10.0, r.center().y)], Stroke::new(1.0, t.border));
            } else {
                crate::anim::wash_on(ui, &resp, id == cur, r, row_radius(), t.hover);
            }
            if dragging.is_some()
                && id != cur
                && !divider
                // The gap between rows counts too.
                && pointer.is_some_and(|p| resp.interact_rect.expand2(vec2(0.0, 3.0)).contains(p))
            {
                ui.painter().rect_stroke(r, row_radius(), Stroke::new(2.0, crate::theme::MARK), egui::StrokeKind::Inside);
                if ui.input(|i| i.pointer.any_released()) {
                    move_to = Some((id, name.clone()));
                }
            }
            if renaming {
                let tr = Rect::from_min_max(pos2(r.min.x + 8.0, r.min.y + 4.0), pos2(r.max.x - 4.0, r.max.y - 4.0));
                let tr = crate::widgets::flip_rect(rtl, r, tr);
                let start = ui.data_mut(|d| d.remove_temp::<bool>(page_rename_start_id())).unwrap_or(false);
                let font = regular(LAYER_FONT);
                let (out, open) = crate::widgets::rename_field(ui, Id::unique(("pagename", id)), &name, tr, font, start);
                if let Some(new) = out {
                    rename_done = Some((id, new));
                } else if !open {
                    // Cancelled, or committed unchanged: the row goes back to its name, or the idle
                    // field would catch the next click and a click wouldn't open this page.
                    app.ui.rename_page = None;
                }
            } else if !divider {
                let font = regular(LAYER_FONT);
                let at = pos2(crate::widgets::flip_x(rtl, r, r.min.x + 10.0), r.center().y);
                crate::bidi::paint_name_from(ui.painter(), at, rtl, &name, font, t.text, r.width() - 14.0);
            }
            if resp.clicked() && !divider {
                select = Some(id);
                app.ui.pages_focus = Some(uid);
                app.ui.layers_focus = false;
            }
            if resp.double_clicked() && !crate::menus::dev_mode_refuses(app, "page.rename") {
                app.ui.rename_page = Some((id, name.clone()));
                // The field takes the focus next frame, once it's drawn: focusing it now would put a
                // node that isn't there yet in the screen reader tree, which AccessKit aborts on.
                ui.data_mut(|d| d.insert_temp(page_rename_start_id(), true));
            }
            crate::right::context_popup(&resp).show(|ui| {
                if ui.button(tr("Rename page")).clicked() {
                    if !crate::menus::dev_mode_refuses(app, "page.rename") {
                        app.ui.rename_page = Some((id, name.clone()));
                        ui.data_mut(|d| d.insert_temp(page_rename_start_id(), true));
                    }
                    ui.close();
                }
                if ui.button(tr("Duplicate page")).clicked() {
                    if !crate::menus::dev_mode_refuses(app, "page.duplicate") {
                        app.run("page.duplicate", json!({"id": id}));
                    }
                    ui.close();
                }
                // Copy link to page (#2379); a divider can't be linked.
                if !divider && ui.button(tr("Copy link to page")).clicked() {
                    crate::menus::copy_link(app, id);
                    ui.close();
                }
                // The page the file opens on, for everyone (#1817); a divider can't be one.
                if !divider && ui.button(tr("Set as opening page")).clicked() {
                    if !crate::menus::dev_mode_refuses(app, "page.setOpening") {
                        app.run("page.setOpening", json!({"id": id}));
                    }
                    ui.close();
                }
                if ui.button(tr("Delete page")).clicked() {
                    if !crate::menus::dev_mode_refuses(app, "page.delete") {
                        delete_page(app, id);
                    }
                    ui.close();
                }
            });
        }
        reorder.finish(ui)
    });
    if current_row_rendered {
        app.ui.pages_seen_page = Some(page_key);
    }
    // A drop outside the list's visible area (and the row gap at its edges) isn't on a page row,
    // even one scrolled out of view.
    if !ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| moved.inner_rect.expand2(vec2(0.0, 3.0)).contains(p)) {
        moved.inner = None;
        move_to = None;
    }
    if let Some((from, to)) = moved.inner
        && let Some((id, ..)) = pages.get(from)
        && !crate::menus::dev_mode_refuses(app, "page.move")
    {
        app.run("page.move", json!({"id": id, "index": to}));
    }
    if let Some((id, new)) = rename_done {
        app.ui.rename_page = None;
        app.run("page.rename", json!({"id": id, "name": new}));
    }
    if let Some((page, name)) = move_to
        && !crate::menus::dev_mode_refuses(app, "object.moveToPage")
    {
        let ids = dragged_layers(dragging, &sel);
        if app.run("object.moveToPage", json!({"ids": ids, "page": page})).is_some() {
            app.toast(trf("Moved to {name}", &[("name", &name)]));
        }
    }
    if let Some(p) = select
        && p != cur
    {
        app.run("page.select", json!({"id": p}));
    }
    // `inner_rect` is the room the list was given; a short list shrinks to its rows.
    pages_edge(app, ui, moved.inner_rect.height().min(moved.content_size.y));
}

/// The Pages list has the keyboard: a page row (or the add-page button) of the open file was
/// clicked last, and the list is still on screen.
pub(crate) fn pages_have_keyboard(app: &FigApp) -> bool {
    let Ok(ds) = app.session.ds() else { return false };
    app.ui.pages_focus == Some(ds.uid) && app.ui.pages_open && !app.ui.left_collapsed && !ds.view.ui_hidden && app.ui.left_tab == LeftTab::File
}

/// Delete `page` (no confirmation: Undo brings it back) and say so.
pub(crate) fn delete_page(app: &mut FigApp, page: NodeId) {
    if app.run("page.delete", json!({"id": page})).is_some() {
        app.toast(tr("Page deleted"));
    }
}

/// The pages list's height in a panel with `avail` below the Pages header: the height asked for
/// (by default 40% of it), at least three rows, and leaving the layers their header and three rows.
pub(crate) fn pages_list_height(asked: Option<f32>, avail: f32) -> f32 {
    let least = 3.0 * ROW;
    let most = (avail - 40.0 - 3.0 * ROW).max(least);
    asked.filter(|h| h.is_finite()).unwrap_or(avail * 0.4).clamp(least, most)
}

/// The line between the pages and the layers: dragging it sizes the pages list (`shown`: its
/// height now), a double-click puts back the default. The main window keeps it in the preferences.
fn pages_edge(app: &mut FigApp, ui: &mut Ui, shown: f32) {
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    let grab = ui.style().interaction.resize_grab_radius_side;
    let id = Id::unique("pages_edge");
    // Not focusable, like the side panels' edges: Tab/F6 must not stop on an unnamed drag handle.
    let resp = ui.interact(line.expand2(vec2(0.0, grab)), id, Sense::CLICK | Sense::DRAG);
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let (width, colour) = if active { (2.0, crate::theme::MARK) } else { (1.0, t.border) };
    ui.painter().line_segment([line.left_center(), line.right_center()], Stroke::new(width, colour));
    let asked = if resp.double_clicked() {
        Some(None)
    } else if resp.dragged() {
        // The edge stays under the pointer where it was grabbed.
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(id, shown));
        }
        let from: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(shown);
        let moved = ui.input(|i| Some(i.pointer.latest_pos()?.y - i.pointer.press_origin()?.y)).unwrap_or(0.0);
        Some(Some(from + moved))
    } else {
        None
    };
    if let Some(h) = asked
        && h != app.ui.pages_height
    {
        app.ui.pages_height = h;
        if app.windows.current == 0 {
            app.session.prefs.pages_height = h;
            app.panels_unsaved = true;
        }
    }
}

/// A page rename just asked for by a double click: its field takes the focus when drawn (temp data).
fn page_rename_start_id() -> Id {
    Id::unique("page_rename_start")
}

/// The layer row being dragged in the panel (temp data).
fn layer_drag_id() -> Id {
    Id::unique("layer_drag")
}

/// A press on a row's eye or padlock dragged across other rows: every row passed gets the state the
/// first one switched to, in one step on release (temp data).
#[derive(Clone)]
struct Sweep {
    lock: bool,
    /// Hidden for the eye, locked for the padlock.
    on: bool,
    ids: Vec<NodeId>,
}

/// Stable egui id for the eye/padlock sweep state.
fn sweep_id() -> Id {
    Id::unique("layer_toggle_sweep")
}

/// What a drag of row `dragging` moves: the selection when the row is in it, else the row.
fn dragged_layers(dragging: Option<NodeId>, sel: &[NodeId]) -> Vec<NodeId> {
    match dragging {
        Some(dg) if sel.contains(&dg) => sel.to_vec(),
        Some(dg) => vec![dg],
        None => Vec::new(),
    }
}

#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) id: NodeId,
    depth: usize,
    has_kids: bool,
    /// Not shown on the canvas because of an ancestor (hidden, or a section hiding its contents).
    dimmed: bool,
    /// Locked because an ancestor is.
    locked_above: bool,
}

/// The layer rows of the last frame and what they were built from, so a frame where neither the
/// document, the page, the expanded set nor the filter changed doesn't walk the tree again.
#[derive(Clone, Default)]
struct RowCache {
    doc: Option<Arc<Document>>,
    page: Option<NodeId>,
    expanded: u64,
    filter: String,
    rows: Arc<Vec<Row>>,
}

fn hash_expanded(expanded: &BTreeSet<NodeId>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    expanded.hash(&mut h);
    h.finish()
}

/// The rows to list: the expanded tree, or the layers matching `filter` (lowercase).
pub(crate) fn rows_for(ui: &Ui, doc: &Arc<Document>, page: NodeId, expanded: &BTreeSet<NodeId>, filter: &str) -> Arc<Vec<Row>> {
    let ex = if filter.is_empty() { hash_expanded(expanded) } else { 0 };
    let id = Id::unique("layer_rows");
    let fresh = ui
        .data(|d| d.get_temp::<RowCache>(id))
        .filter(|c| c.doc.as_ref().is_some_and(|d| Arc::ptr_eq(d, doc)) && c.page == Some(page) && c.expanded == ex && c.filter == filter);
    if let Some(c) = fresh {
        return c.rows;
    }
    let rows = Arc::new(listed_rows(doc, page, expanded, filter));
    ui.data_mut(|d| {
        d.insert_temp(id, RowCache { doc: Some(doc.clone()), page: Some(page), expanded: ex, filter: filter.to_string(), rows: rows.clone() })
    });
    rows
}

/// A name is laid out this wide at most: a name of thousands of characters (#1650) ends in an
/// ellipsis here. 520 pt holds a long variant name
/// (`Size=small, Type=primary, State=default, Icon=leading, Width=full`) in full at the 13 pt rows.
pub(crate) const NAME_ROOM: f32 = 520.0;

/// A row's name: the layer's, or its kind's label when it has none.
fn row_name(n: &reissbrett_doc::Node) -> &str {
    if n.name.is_empty() { tr(n.kind.label()) } else { &n.name }
}

/// The font a row's name is drawn in: one cut for every row, so no layer looks like a heading
/// (a top-level frame is told apart by its icon and its place, not by weight or size).
fn name_font() -> egui::FontId {
    regular(LAYER_FONT)
}

/// The row whose cut name is being read along, and since when the pointer has rested on it.
#[derive(Clone, Copy)]
struct Reading {
    id: NodeId,
    since: f64,
}

fn reading_id() -> Id {
    Id::unique("layer_name_reading")
}

/// How far a name `overflow` points too long has moved after `t` seconds under the pointer:
/// nothing for [`SCROLL_DELAY`], then once to its end, where it stays. Returns the offset and how
/// long until the next frame is wanted (`None`: it is at its end).
fn read_along(overflow: f32, t: f64) -> (f32, Option<f64>) {
    if t < SCROLL_DELAY {
        return (0.0, Some(SCROLL_DELAY - t));
    }
    let run = (f64::from(overflow) / SCROLL_SPEED).max(0.3);
    let p = ((t - SCROLL_DELAY) / run).min(1.0) as f32;
    (overflow * p * p * (3.0 - 2.0 * p), (p < 1.0).then_some(0.0))
}

/// `galley` (laid out in the placeholder colour) in `color`, fading out towards the edges of `area`
/// it runs past, its left end at `x`. The fade is in the glyphs' own alpha, so it reads the same on
/// every row background.
fn faded(galley: &Arc<egui::Galley>, color: Color32, x: f32, area: Rect) -> Arc<egui::Galley> {
    let (left, right) = (x < area.min.x - 0.5, x + galley.size().x > area.max.x + 0.5);
    let mut g = (**galley).clone();
    for placed in &mut g.rows {
        let from = x + placed.pos.x;
        for v in &mut Arc::make_mut(&mut placed.row).visuals.mesh.vertices {
            let at = from + v.pos.x;
            let mut a = 1.0_f32;
            if left {
                a = a.min((at - area.min.x) / NAME_FADE);
            }
            if right {
                a = a.min((area.max.x - at) / NAME_FADE);
            }
            // A colour glyph (an emoji) keeps its own colour.
            let own = if v.color == Color32::PLACEHOLDER { color } else { v.color };
            v.color = own.gamma_multiply(a.clamp(0.0, 1.0));
        }
    }
    Arc::new(g)
}

/// Paint a layer's name in `area`, on one line. One that fits sits at the row's start. One that
/// doesn't shows its own start (a right-to-left name its right end) and fades at the cut; under a
/// resting pointer (`reading`: for how long) it moves once to its other end. Returns whether it is
/// cut.
fn paint_row_name(ui: &Ui, area: Rect, rtl: bool, name: &str, color: Color32, reading: Option<f64>) -> bool {
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(area));
    let galley = crate::bidi::name_galley(&painter, name, name_font(), Color32::PLACEHOLDER, NAME_ROOM);
    let size = galley.size();
    let overflow = size.x - area.width();
    let y = area.center().y - size.y / 2.0;
    if overflow <= 0.5 {
        let x = if rtl { area.max.x - size.x } else { area.min.x };
        painter.galley(pos2(x, y), galley, color);
        return false;
    }
    let offset = match reading {
        Some(t) => {
            let (offset, again) = read_along(overflow, t);
            if let Some(wait) = again {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
            offset
        }
        None => 0.0,
    };
    let from_right = galley.rows.first().is_some_and(|r| r.rtl_paragraph);
    let x = if from_right { area.max.x - size.x + offset } else { area.min.x - offset };
    painter.galley(pos2(x, y), faded(&galley, color, x, area), color);
    true
}

/// The names of the layers above `id`, outermost first (none on the page itself).
fn layer_path(doc: &Document, id: NodeId, page: NodeId) -> Option<String> {
    let mut names: Vec<&str> = doc.ancestors(id).into_iter().filter(|a| *a != page).filter_map(|a| doc.node(a)).map(row_name).collect();
    names.reverse();
    (!names.is_empty()).then(|| names.join(" \u{203a} "))
}

/// The tooltip of a row whose name is cut or whose depth its indent no longer shows.
fn name_tip(ui: &mut Ui, name: &str, path: Option<&str>) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(name).font(regular(12.0)));
    if let Some(path) = path {
        ui.label(egui::RichText::new(path).font(regular(11.0)).color(t.text_secondary));
    }
}

/// The rows to list, uncached: the expanded tree, or the layers matching `filter` (lowercase).
fn listed_rows(doc: &Document, page: NodeId, expanded: &BTreeSet<NodeId>, filter: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    if filter.is_empty() {
        collect(doc, page, 0, false, false, expanded, &mut rows);
    } else {
        matching(doc, page, filter, &mut rows);
    }
    rows
}

/// Whether the children of `n` don't show on the canvas (given whether `n` itself doesn't).
fn hides_children(n: &reissbrett_doc::Node, dimmed: bool) -> bool {
    dimmed || !n.visible || n.hides_contents()
}

fn vertical_flow(n: &reissbrett_doc::Node) -> bool {
    n.layout.as_ref().is_some_and(|layout| layout.mode == reissbrett_doc::LayoutMode::Vertical)
}

/// Follow a vertical flow from top to bottom; elsewhere start at the top of the stacking order.
fn panel_children(n: &reissbrett_doc::Node) -> impl Iterator<Item = &NodeId> {
    let mut children = n.children.iter();
    let forward = vertical_flow(n);
    std::iter::from_fn(move || if forward { children.next() } else { children.next_back() })
}

fn collect(doc: &Document, id: NodeId, depth: usize, dimmed: bool, locked: bool, expanded: &BTreeSet<NodeId>, out: &mut Vec<Row>) {
    let Some(n) = doc.node(id) else { return };
    let dim_kids = !n.is_page() && hides_children(n, dimmed);
    let lock_kids = locked || n.locked;
    for c in panel_children(n) {
        let Some(cn) = doc.node(*c) else { continue };
        let has_kids = !cn.children.is_empty() || matches!(cn.kind, NodeKind::BooleanOp { .. });
        out.push(Row { id: *c, depth, has_kids, dimmed: dim_kids, locked_above: lock_kids });
        if expanded.contains(c) && depth < 64 {
            collect(doc, *c, depth + 1, dim_kids, lock_kids, expanded, out);
        }
    }
}

/// Layers whose name contains `q` (lowercase), in panel order as a flat list.
fn matching(doc: &Document, id: NodeId, q: &str, out: &mut Vec<Row>) {
    let Some(n) = doc.node(id) else { return };
    for c in panel_children(n) {
        let Some(cn) = doc.node(*c) else { continue };
        let name = if cn.name.is_empty() { cn.kind.label() } else { cn.name.as_str() };
        if name.to_lowercase().contains(q) {
            let above: Vec<&reissbrett_doc::Node> = doc.ancestors(*c).iter().filter_map(|a| doc.node(*a)).filter(|a| !a.is_page()).collect();
            let dimmed = above.iter().any(|a| hides_children(a, false));
            out.push(Row { id: *c, depth: 0, has_kids: false, dimmed, locked_above: above.iter().any(|a| a.locked) });
        }
        if out.len() < 5000 {
            matching(doc, *c, q, out);
        }
    }
}

/// The range anchor while it is still part of the selection: selected itself, or covered by a
/// selected frame (a range across parents selects the frame and not its children).
fn live_anchor(app: &FigApp, sel: &[NodeId]) -> Option<NodeId> {
    let a = app.ui.layer_anchor?;
    let covered = || app.session.ds().is_ok_and(|ds| ds.doc.ancestors(a).iter().any(|p| sel.contains(p)));
    (sel.contains(&a) || covered()).then_some(a)
}

/// Arrow keys while the layers panel has the keyboard: Up/Down select the row above or below
/// (Shift extends the range from the anchor), Left collapses a row or goes to its parent, Right
/// expands a row or goes to its first child. Returns whether the key was used.
pub(crate) fn key_nav(app: &mut FigApp, key: egui::Key, shift: bool) -> bool {
    use egui::Key;
    if !matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight) {
        return false;
    }
    let Ok(ds) = app.session.ds() else { return false };
    let (doc, page, sel) = (ds.doc.clone(), ds.page, ds.selection.clone());
    // The rows as listed: the expanded tree, or the search results.
    let filter = app.ui.layer_filter.trim().to_lowercase();
    let rows = listed_rows(&doc, page, &app.ui.expanded, &filter);
    let select = |app: &mut FigApp, ids: Vec<NodeId>, anchor: NodeId| {
        app.ui.layer_anchor = Some(anchor);
        app.run("select.set", json!({"ids": ids}));
    };
    let Some((i, row)) = sel.last().and_then(|c| rows.iter().enumerate().find(|(_, r)| r.id == *c)) else {
        // Nothing listed is selected: Down starts at the top, Up at the bottom.
        let first = if key == Key::ArrowUp { rows.last() } else { rows.first() };
        if let Some(r) = first.filter(|_| matches!(key, Key::ArrowUp | Key::ArrowDown)) {
            select(app, vec![r.id], r.id);
        }
        return true;
    };
    let (cur, depth, has_kids) = (row.id, row.depth, row.has_kids);
    match key {
        Key::ArrowUp | Key::ArrowDown => {
            let j = if key == Key::ArrowUp { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < rows.len()) };
            let Some((j, next)) = j.and_then(|j| rows.get(j).map(|r| (j, r.id))) else { return true };
            if shift {
                // The rows from the anchor to the new one, with the moving end last.
                let anchor = live_anchor(app, &sel).unwrap_or(cur);
                let a = rows.iter().position(|r| r.id == anchor).unwrap_or(i);
                let ids: Vec<NodeId> = if a <= j {
                    rows.get(a..=j).unwrap_or_default().iter().map(|r| r.id).collect()
                } else {
                    rows.get(j..=a).unwrap_or_default().iter().rev().map(|r| r.id).collect()
                };
                select(app, ids, anchor);
            } else {
                select(app, vec![next], next);
            }
        }
        Key::ArrowLeft => {
            if has_kids && filter.is_empty() && app.ui.expanded.contains(&cur) {
                app.ui.expanded.remove(&cur);
            } else if let Some(p) = doc.node(cur).and_then(|n| n.parent).filter(|p| *p != page) {
                select(app, vec![p], p);
            }
        }
        _ => {
            if has_kids && filter.is_empty() {
                if !app.ui.expanded.contains(&cur) {
                    app.ui.expanded.insert(cur);
                } else if let Some(c) = rows.get(i + 1).filter(|r| r.depth == depth + 1).map(|r| r.id) {
                    select(app, vec![c], c);
                }
            }
        }
    }
    true
}

/// A layer being renamed in the layers panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rename {
    pub id: NodeId,
    /// The rename just started: its field takes the keyboard (and its row scrolls into view) the
    /// next time the panel draws.
    pub start: bool,
}

/// Start renaming a layer in the layers panel (Cmd/Ctrl+R): the topmost listed of `ids`, which
/// becomes the selection. Shows the panel and opens the rows above the layer.
pub(crate) fn start_rename(app: &mut FigApp, ids: &[NodeId]) {
    let Ok(ds) = app.session.ds() else { return };
    let (doc, page) = (ds.doc.clone(), ds.page);
    for a in ids.iter().flat_map(|i| doc.ancestors(*i)).filter(|a| *a != page) {
        app.ui.expanded.insert(a);
    }
    let rows = listed_rows(&doc, page, &app.ui.expanded, &app.ui.layer_filter.trim().to_lowercase());
    let Some(id) = rows.iter().map(|r| r.id).find(|r| ids.contains(r)) else { return };
    app.ui.left_tab = LeftTab::File;
    app.ui.open_left_panel();
    rename_layer(app, id);
}

/// Collapse layers: every row closes except those leading to the selection.
pub(crate) fn collapse_all(app: &mut FigApp) {
    app.ui.expanded.clear();
    let Ok(ds) = app.session.ds() else { return };
    app.ui.expanded.extend(ds.selection.iter().flat_map(|s| ds.doc.ancestors(*s)).filter(|a| *a != ds.page));
}

/// Rename `id` in its row, selected.
fn rename_layer(app: &mut FigApp, id: NodeId) {
    app.ui.rename = Some(Rename { id, start: true });
    if app.session.selection() != [id] {
        app.run("select.set", json!({"ids": [id]}));
    }
    app.ui.layer_anchor = Some(id);
    // The rename scrolls its row into view itself.
    app.ui.layers_seen_sel = app.session.selection();
}

/// Stable egui id for a layer row's rename field.
fn rename_id(id: NodeId) -> Id {
    Id::unique(("rename", id))
}

/// Left edge of a row's contents (disclosure triangle) in the row's inner rect `rr`: indented by
/// the depth up to [`INDENT_LEVELS`], by less in a panel too narrow to leave a name its room.
fn row_x0(rr: Rect, depth: usize) -> f32 {
    let most = (rr.width() - LAYER_PAD - NAME_AT - NAME_KEEPS - 4.0).clamp(0.0, INDENT_LEVELS as f32 * LAYER_INDENT);
    rr.min.x + LAYER_PAD + depth.min(INDENT_LEVELS) as f32 * most / INDENT_LEVELS as f32
}

/// The line beside a row nested deeper than its indent shows, joined to the rows like it above and
/// below (`joins`).
fn depth_guide(ui: &Ui, t: &Tokens, r: Rect, rr: Rect, x0: f32, joins: [bool; 2]) {
    let x = crate::widgets::flip_x(crate::widgets::rtl(ui), rr, x0 - 4.0);
    let top = if joins[0] { r.min.y - TREE_GAP } else { r.min.y + 6.0 };
    let bottom = if joins[1] { r.max.y } else { r.max.y - 6.0 };
    ui.painter().line_segment([pos2(x, top), pos2(x, bottom)], Stroke::new(1.0, t.icon_secondary.gamma_multiply(0.5)));
}

/// The name field of the row being renamed (row rect `r`): the new name once committed. The
/// rename ends when the field lets go of the keyboard.
fn rename_field(app: &mut FigApp, ui: &mut Ui, id: NodeId, depth: usize, name: &str, r: Rect) -> Option<String> {
    let rr = r.shrink2(vec2(8.0, 0.0));
    let rect = Rect::from_min_max(pos2(row_x0(rr, depth) + NAME_AT - 4.0, r.min.y + 2.0), pos2(rr.max.x - 4.0, r.max.y - 2.0));
    let rect = crate::widgets::flip_rect(crate::widgets::rtl(ui), rr, rect);
    let start = app.ui.rename.is_some_and(|x| x.start);
    let (out, open) = crate::widgets::rename_field(ui, rename_id(id), name, rect, regular(LAYER_FONT), start);
    // Tab and Shift+Tab are the rename's own: they go on to the next and previous rows' names. The
    // filter holds from the pass the field takes the keyboard, which `TextEdit::lock_focus` doesn't.
    let editor = rename_id(id).with("te");
    let keeps = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false };
    ui.memory_mut(|m| {
        if m.has_focus(editor) {
            m.request_focus_with_filter(editor, keeps);
        }
    });
    app.ui.rename = open.then_some(Rename { id, start: false });
    out
}

/// Expand or collapse `id` and everything inside it (Alt-click on a disclosure triangle).
fn set_expanded_deep(doc: &Document, id: NodeId, open: bool, expanded: &mut BTreeSet<NodeId>) {
    let mut stack = vec![id];
    while let Some(n) = stack.pop() {
        if open {
            expanded.insert(n);
        } else {
            expanded.remove(&n);
        }
        if let Some(node) = doc.node(n) {
            stack.extend(node.children.iter().copied());
        }
    }
}

/// The search row under the Pages or Layers header: a live filter `text`, taking the keyboard when
/// `focus` (just opened). Escape in it clears it and closes the row (`open`), and goes no further
/// (the canvas keeps its selection).
fn search_field(ui: &mut Ui, w: f32, id: Id, hint: &str, text: &mut String, open: &mut bool, focus: bool) {
    let (fr, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    let field = Rect::from_min_max(pos2(fr.min.x + 12.0, fr.min.y + 4.0), pos2(fr.max.x - 12.0, fr.max.y - 4.0));
    let r = crate::widgets::search_box(ui, field, id, text, hint);
    // After the field: the click that opened it ends elsewhere, which would take the focus back.
    if focus {
        r.request_focus();
    }
    if (r.has_focus() || r.lost_focus()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        *open = false;
        text.clear();
    }
}

/// Dragging near the list's top or bottom edge scrolls it, faster closer to the edge.
fn drag_autoscroll(ui: &mut Ui, dragging: bool) {
    if dragging && let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
        const EDGE: f32 = 28.0;
        let view = ui.clip_rect();
        let dy = if p.y < view.min.y + EDGE {
            (view.min.y + EDGE - p.y).min(EDGE)
        } else if p.y > view.max.y - EDGE {
            -(p.y - (view.max.y - EDGE)).min(EDGE)
        } else {
            0.0
        };
        if dy != 0.0 && view.x_range().contains(p.x) {
            ui.scroll_with_delta(vec2(0.0, dy * 0.5));
            ui.ctx().request_repaint();
        }
    }
}

/// Whether a layer is a component, a variant set or an instance: its rows take the component tint.
fn is_component(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Component { .. } | NodeKind::ComponentSet { .. } | NodeKind::Instance { .. })
}

/// A row's icon or name colour: the theme's component tint when shown (it reads at AA on the
/// panel and on the selected row, where the canvas purple doesn't, #1903), else `normal` or, when
/// hidden, `faded` (halving the tint's alpha would drop it to about 2.2:1, under the 3:1 floor
/// for dim text).
fn row_color(t: &Tokens, component: bool, shown: bool, normal: Color32, faded: Color32) -> Color32 {
    if !shown {
        faded
    } else if component {
        t.component
    } else {
        normal
    }
}

/// The pointer `p` over row `rects` = [row, padded row]: the drop zone it shows (-1 above, 0 into,
/// 1 below), whether holding there should open the collapsed row, and whether the button was released.
fn drop_zone(ui: &mut Ui, p: egui::Pos2, rects: [Rect; 2], x0: f32, id: NodeId, collapsed: bool, n: &reissbrett_doc::Node) -> (i8, bool, bool) {
    let [r, rr] = rects;
    let mut open = false;
    let rel = (p.y - r.min.y) / r.height();
    let into = n.kind.is_container() && !matches!(n.kind, NodeKind::Instance { .. }) && (0.25..0.75).contains(&rel);
    let zone: i8 = if into {
        0
    } else if rel < 0.5 {
        -1
    } else {
        1
    };
    let y = match zone {
        -1 => r.min.y,
        1 => r.max.y,
        _ => r.center().y,
    };
    if zone == 0 {
        ui.painter().rect_stroke(
            rr,
            CornerRadius::same(crate::theme::RADIUS_CONTROL),
            Stroke::new(2.0, crate::theme::MARK),
            egui::StrokeKind::Inside,
        );
        // Holding over a collapsed group or frame opens it, to drop deeper inside.
        if collapsed {
            open = hold_opens(ui, id);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    } else {
        // From the row's indent to its end: mirrored, from its end on the left to the indent.
        let (a, b) = if crate::widgets::rtl(ui) { (rr.min.x, crate::widgets::flip_x(true, rr, x0)) } else { (x0, rr.max.x) };
        crate::widgets::insertion_line(ui.painter(), a, b, y);
    }
    (zone, open, ui.input(|i| i.pointer.any_released()))
}

/// True once the pointer has stayed over row `id` for 0.6 s (the timer then restarts).
fn hold_opens(ui: &mut Ui, id: NodeId) -> bool {
    let hold_id = Id::unique("layer_drag_hold");
    let now = ui.input(|i| i.time);
    match ui.data(|d| d.get_temp::<(NodeId, f64)>(hold_id)) {
        Some((held, since)) if held == id => {
            if now - since > 0.6 {
                ui.data_mut(|d| d.remove::<(NodeId, f64)>(hold_id));
                return true;
            }
        }
        _ => {
            ui.data_mut(|d| d.insert_temp(hold_id, (id, now)));
        }
    }
    false
}

/// Applies a finished sweep across the eyes or padlocks, or keeps it going while the button is down.
fn finish_sweep(app: &mut FigApp, ui: &mut Ui, sw: Sweep) {
    let (released, down) = ui.input(|i| (i.pointer.any_released(), i.pointer.primary_down()));
    if released {
        let (cmd, key) = if sw.lock { ("object.toggleLock", "locked") } else { ("object.toggleVisible", "visible") };
        // A sweep started in the design can end after a switch to Dev Mode.
        if !crate::menus::dev_mode_refuses(app, cmd) {
            app.run(cmd, json!({"ids": sw.ids, key: if sw.lock { sw.on } else { !sw.on }}));
        }
    }
    // A sweep whose release the panel never saw (it wasn't shown) is dropped.
    if released || !down {
        ui.data_mut(|d| d.remove::<Sweep>(sweep_id()));
    } else {
        ui.data_mut(|d| d.insert_temp(sweep_id(), sw));
    }
}

/// A click on row `id`: plain selects it, Shift extends from the anchor, Cmd (or Shift without an
/// anchor) toggles it.
fn select_clicked(app: &mut FigApp, rows: &[Row], sel: &[NodeId], id: NodeId, m: egui::Modifiers) {
    app.ui.layers_focus = true;
    app.ui.pages_focus = None;
    let order: Vec<NodeId> = rows.iter().map(|r| r.id).collect();
    let pos = |x: NodeId| order.iter().position(|o| *o == x);
    let live = live_anchor(app, sel);
    let anchor = live.and_then(pos);
    if m.shift
        && let (Some(ai), Some(bi)) = (anchor, pos(id))
    {
        // Shift: the visible rows from the anchor to here (added to the selection with Cmd).
        let (lo, hi) = (ai.min(bi), ai.max(bi));
        let mut s: Vec<NodeId> = if m.command { sel.to_vec() } else { vec![] };
        for x in order.get(lo..=hi).unwrap_or_default() {
            if !s.contains(x) {
                s.push(*x);
            }
        }
        // A layer under a selected ancestor is covered by it, not a member of its own.
        if let Ok(ds) = app.session.ds() {
            let all = s.clone();
            s.retain(|x| !ds.doc.ancestors(*x).iter().any(|a| all.contains(a)));
        }
        app.run("select.set", json!({"ids": s}));
    } else if m.shift || m.command {
        let mut s = sel.to_vec();
        if let Some(pos) = s.iter().position(|x| *x == id) {
            s.remove(pos);
        } else {
            s.push(id);
        }
        app.ui.layer_anchor = Some(id);
        app.run("select.set", json!({"ids": s}));
    } else {
        app.ui.layer_anchor = Some(id);
        app.run("select.set", json!({"ids": [id]}));
    }
    // A click in the panel needs no reveal scroll.
    app.ui.layers_seen_sel = app.session.selection();
    if let Ok(ds) = app.session.ds_mut()
        && ds.text_edit.is_some()
    {
        let _ = reissbrett_engine::textedit::end(&mut app.session);
    }
}

/// Drops `moving` on `target` (`zone`: 0 into it, -1 above, 1 below), unless Dev Mode refuses
/// (a drag started in the design can end after a switch to it).
fn drop_layers(app: &mut FigApp, doc: &Document, rows: &[Row], moving: &[NodeId], target: NodeId, zone: i8) {
    if crate::menus::dev_mode_refuses(app, "node.reparent") {
        return;
    }
    let parent = if zone == 0 { Some(target) } else { doc.node(target).and_then(|n| n.parent) };
    let Some(parent) = parent.and_then(|id| doc.node(id)) else { return };
    let forward = vertical_flow(parent);
    let mut pending: BTreeSet<_> = moving.iter().copied().collect();
    let index = (zone != 0).then(|| {
        let idx = doc.index_in_parent(target).unwrap_or(0);
        // Above means before the target in a vertical flow, after it in a stack.
        let gap = if (zone < 0) != forward { idx + 1 } else { idx };
        // `index` is the final position: the dragged layers below the gap leave it.
        let below = parent.children.iter().take(gap).filter(|c| pending.contains(c)).count();
        gap - below
    });
    // Keep the displayed order of the moved rows. A selection can include a layer outside
    // the current list (for example, under a collapsed row); include it after the listed rows.
    let mut ids: Vec<_> = rows.iter().map(|row| row.id).chain(moving.iter().copied()).filter(|id| pending.remove(id)).collect();
    if !forward {
        ids.reverse();
    }
    app.run("layers.reparent", json!({"ids": ids, "parent": parent.id, "index": index}));
}

/// Whether row `r`'s layer shows as hidden and as locked: what a sweep in progress sets for the rows
/// it took in, else the layer's own state. The row joins the sweep when the pointer is on it.
fn swept_state(ui: &Ui, r: Rect, row: &Row, n: &reissbrett_doc::Node, sweep: &mut Option<Sweep>) -> (bool, bool) {
    // A sweep across the eyes or padlocks takes in the rows the pointer passes.
    if let Some(sw) = sweep.as_mut()
        && !sw.ids.contains(&row.id)
        // A padlock sweep leaves the children of a locked layer alone (their padlock is inert).
        && !(sw.lock && row.locked_above)
        && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| r.y_range().contains(p.y))
    {
        sw.ids.push(row.id);
    }
    let swept = |lock: bool| sweep.as_ref().filter(|sw| sw.lock == lock && sw.ids.contains(&row.id)).map(|sw| sw.on);
    (swept(false).unwrap_or(!n.visible), swept(true).unwrap_or(n.locked))
}

/// The eye and padlock of a row, shown `hidden` and `locked` ([`swept_state`]): painted when hovered
/// (`over`, false in Dev Mode) or set, and, outside Dev Mode, clickable; a drag over them starts a
/// sweep. Returns the layers whose eye / padlock was clicked.
fn eye_lock(
    ui: &mut Ui,
    t: &Tokens,
    rects: [Rect; 2],
    row: &Row,
    n: &reissbrett_doc::Node,
    (hidden, locked): (bool, bool),
    over: bool,
    dev: bool,
    sweep: &mut Option<Sweep>,
) -> (Option<NodeId>, Option<NodeId>) {
    let [r, rr] = rects;
    let (mut vis, mut lock) = (None, None);
    // Lock / eye on hover (or when set); a layer in a locked one shows a faint padlock.
    // In Dev Mode they only show what is set.
    let show_lock = over || locked || row.locked_above;
    let show_eye = over || hidden;
    // At the row's end: its left in a mirrored panel.
    let fx = |x: f32| crate::widgets::flip_x(crate::widgets::rtl(ui), rr, x);
    let er = Rect::from_center_size(pos2(fx(rr.max.x - 14.0), r.center().y), vec2(20.0, 20.0));
    let lr = Rect::from_center_size(pos2(fx(rr.max.x - 36.0), r.center().y), vec2(20.0, 20.0));
    if show_eye {
        icons::paint(ui.painter(), er.shrink(3.0), if hidden { Icon::EyeOff } else { Icon::Eye }, t.icon_secondary);
    }
    if show_eye && !dev {
        let eresp = ui.interact(er, ui.scope_id().with(("eye", row.id)), Sense::click_and_drag());
        a11y::toggle(&eresp, tr("Hidden"), hidden);
        if eresp.clicked() {
            vis = Some(row.id);
        }
        if eresp.drag_started() {
            *sweep = Some(Sweep { lock: false, on: n.visible, ids: vec![row.id] });
        }
    }
    if show_lock {
        let col = if locked || !row.locked_above { t.icon_secondary } else { t.text_tertiary };
        icons::paint(ui.painter(), lr.shrink(3.0), if locked || row.locked_above { Icon::Lock } else { Icon::Unlock }, col);
    }
    if show_lock && !dev {
        // A child of a locked layer can't be locked or unlocked on its own while the parent is
        // locked (Lock and unlock layers): its padlock is inert.
        let sense = if row.locked_above { Sense::hover() } else { Sense::click_and_drag() };
        let lresp = ui.interact(lr, ui.scope_id().with(("lock", row.id)), sense);
        a11y::toggle(&lresp, tr("Locked"), locked || row.locked_above);
        if row.locked_above {
            a11y::disabled(&lresp);
        } else {
            if lresp.clicked() {
                lock = Some(row.id);
            }
            if lresp.drag_started() {
                *sweep = Some(Sweep { lock: true, on: !n.locked, ids: vec![row.id] });
            }
        }
    }
    (vis, lock)
}

/// Expands the ancestors of a selection not seen yet (once, so manual collapsing sticks); whether it was new.
fn reveal_selection(app: &mut FigApp, doc: &Document, page: NodeId, sel: &[NodeId]) -> bool {
    let reveal = sel != app.ui.layers_seen_sel;
    if reveal {
        for s in sel {
            for a in doc.ancestors(*s) {
                if a != page {
                    app.ui.expanded.insert(a);
                }
            }
        }
        app.ui.layers_seen_sel = sel.to_vec();
    }
    reveal
}

/// The outermost selected layer owning a row's continuous hierarchy highlight.
fn selection_root(doc: &Document, sel: &BTreeSet<NodeId>, id: NodeId) -> Option<NodeId> {
    if sel.is_empty() {
        return None;
    }
    doc.ancestors(id).into_iter().rev().find(|a| sel.contains(a)).or_else(|| sel.contains(&id).then_some(id))
}

fn hierarchy_bg(roots: &[Option<NodeId>], i: usize, mut rr: Rect, gap: f32) -> Option<(Rect, CornerRadius)> {
    let root = roots.get(i).copied().flatten()?;
    let joins = |neighbor: &Option<NodeId>| *neighbor == Some(root);
    let above = i.checked_sub(1).and_then(|j| roots.get(j)).is_some_and(joins);
    let below = roots.get(i + 1).is_some_and(joins);
    if below {
        rr.max.y += gap;
    }
    let round = row_radius().nw;
    let top = if above { 0 } else { round };
    let bottom = if below { 0 } else { round };
    Some((rr, CornerRadius { nw: top, ne: top, sw: bottom, se: bottom }))
}

/// A row's background: selected, inside a selected layer, or filled lighter when hovered.
/// `state` is [selected, in_selected, component]: a selected component's row takes the component
/// tint, not the plain selection's; the rows inside it are tinted by the caller (#1903).
fn paint_row_bg(ui: &Ui, t: &Tokens, rr: Rect, state: [bool; 3], hovered: bool) {
    let [selected, in_selected, is_comp] = state;
    if selected {
        ui.painter().rect_filled(rr, row_radius(), if is_comp { t.component_row } else { selected_fill(t) });
    } else if !in_selected && hovered {
        // A hovered row is filled, not outlined in the accent: lighter than the selected one and than the rows inside it.
        ui.painter().rect_filled(rr, row_radius(), if is_comp { t.component_row_child } else { hover_fill(t) });
    }
}

/// Swap in the open rows and the last revealed selection of the file `uid`: each open file keeps
/// its own (layer ids repeat from file to file). Collapsed rows stay per page, ids being unique
/// within a file.
fn keep_per_file(app: &mut FigApp, uid: u64) {
    if app.ui.layers_of == Some(uid) {
        return;
    }
    if let Some(old) = app.ui.layers_of.replace(uid) {
        let (expanded, seen) = app.ui.layers_kept.remove(&uid).unwrap_or_default();
        let left = (std::mem::replace(&mut app.ui.expanded, expanded), std::mem::replace(&mut app.ui.layers_seen_sel, seen));
        app.ui.layers_kept.insert(old, left);
    }
}

/// A row double-clicked: on its icon it zooms to the layer and renames nothing (measured in Figma's
/// web app, 2026-11-12), elsewhere on the row it renames. Whether it zoomed.
fn double_clicked(app: &mut FigApp, resp: &egui::Response, icon: Rect, sel: &[NodeId], id: NodeId) -> bool {
    if resp.interact_pointer_pos().is_some_and(|p| icon.contains(p)) {
        if sel != [id] {
            app.run("select.set", json!({"ids": [id]}));
        }
        app.run("view.zoomSelection", json!({}));
        // The layer is the anchor of the next Shift-click's range.
        app.ui.layer_anchor = Some(id);
        return true;
    }
    if !crate::menus::dev_mode_refuses(app, "object.rename") {
        app.ui.rename = Some(Rename { id, start: true });
    }
    false
}

/// The triangle that opens and closes a row, centred `at`. When clicked: whether with Alt, which
/// takes everything below along.
fn disclosure(ui: &mut Ui, t: &Tokens, at: Pos2, id: NodeId, open: bool, rtl: bool) -> Option<bool> {
    let tri = Rect::from_center_size(at, vec2(14.0, 14.0));
    let resp = ui.interact(tri, ui.scope_id().with(("tri", id)), Sense::click());
    a11y::button(&resp, if open { tr("Collapse") } else { tr("Expand") });
    icons::paint(ui.painter(), tri.shrink(1.0), crate::widgets::disclosure_icon(open, rtl), t.icon_secondary);
    resp.clicked().then(|| ui.input(|i| i.modifiers.alt))
}

/// What the list says when it has no rows.
fn empty_hint(ui: &mut Ui, t: &Tokens, unfiltered: bool) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        let hint = if unfiltered { tr("Add a frame (F) or a shape (R) to get started") } else { tr("No matching layers") };
        ui.add(egui::Label::new(egui::RichText::new(hint).font(regular(11.0)).color(t.text_secondary)).wrap());
    });
}

/// Draw the layer tree with search, cached rows, reveal-selection expansion and scrolling,
/// rename/Tab navigation, selection and drag/drop, sweep toggles and Dev Mode restrictions.
fn layers(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // Dev Mode only inspects: rows select and expand, but don't rename, reorder, hide or lock.
    let dev = app.ui.right_tab == crate::RightTab::Inspect;
    if dev {
        app.ui.rename = None;
    }
    let w = ui.available_width();
    let (hr, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    let rtl = crate::widgets::rtl(ui);
    let fx = |x: f32| crate::widgets::flip_x(rtl, hr, x);
    let start = if rtl { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    ui.painter().text(pos2(fx(hr.min.x + 16.0), hr.center().y), start, tr("Layers"), semibold(SECTION_FONT), t.text);
    let sr = Rect::from_center_size(pos2(fx(hr.max.x - 22.0), hr.center().y), vec2(24.0, 24.0));
    let sresp = ui.interact(sr, ui.scope_id().with("layer_search_btn"), Sense::click()).tip(tr("Search layers"));
    crate::anim::wash_on(ui, &sresp, app.ui.layer_search, sr, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
    icons::paint(ui.painter(), crate::widgets::icon_glyph_rect(sr), Icon::Search, t.icon);
    let search_id = Id::unique("layer_search_field");
    if sresp.clicked() {
        app.ui.layer_search = !app.ui.layer_search;
        app.ui.layer_filter.clear();
    }
    if app.ui.layer_search {
        search_field(ui, w, search_id, tr("Find layers"), &mut app.ui.layer_filter, &mut app.ui.layer_search, sresp.clicked());
    }
    let Ok(ds) = app.session.ds() else { return };
    let doc = ds.doc.clone();
    let page = ds.page;
    let sel = ds.selection.clone();
    let hover = ds.hover;
    let uid = ds.uid;
    keep_per_file(app, uid);
    // Reveal a new selection: expand its ancestors and scroll its row into view, once, so
    // "Collapse layers" and manual collapsing stick.
    let reveal = reveal_selection(app, &doc, page, &sel);
    let filter = app.ui.layer_filter.trim().to_lowercase();
    let rows = rows_for(ui, &doc, page, &app.ui.expanded, &filter);
    let mut scroll_to = if reveal { sel.first().and_then(|s| rows.iter().position(|r| r.id == *s)) } else { None };
    // A rename in progress ends when its layer isn't listed any more; Tab / Shift+Tab commit it and
    // go on to the next / previous row.
    let mut rename_row: Option<(usize, NodeId, usize)> = None;
    let mut rename_next: Option<NodeId> = None;
    let renaming = app.ui.rename.is_some();
    if let Some(rn) = app.ui.rename {
        match rows.iter().position(|r| r.id == rn.id) {
            None => app.ui.rename = None,
            Some(i) => {
                if rn.start {
                    scroll_to = Some(i);
                } else if let Some(back) = crate::widgets::take_tab(ui) {
                    ui.memory_mut(|m| m.surrender_focus(rename_id(rn.id).with("te")));
                    // Tab on the last row wraps to the first (measured in Figma's web app); Shift+Tab
                    // on the first row ends the rename (not measured).
                    rename_next = if back { i.checked_sub(1).and_then(|j| rows.get(j)) } else { rows.get(i + 1).or(rows.first()) }.map(|r| r.id);
                }
                rename_row = rows.get(i).map(|r| (i, r.id, r.depth));
            }
        }
    }
    let mut clicked: Option<(NodeId, egui::Modifiers)> = None;
    let mut toggle: Option<NodeId> = None;
    let mut deep: Option<(NodeId, bool)> = None;
    let mut vis: Option<NodeId> = None;
    let mut lock: Option<NodeId> = None;
    let mut rename_done: Option<(NodeId, String)> = None;
    let mut hovered_row: Option<NodeId> = None;
    let drag_id = layer_drag_id();
    // Escape cancels a drag.
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<NodeId>(drag_id));
    }
    let dragging: Option<NodeId> = ui.data(|d| d.get_temp(drag_id));
    let mut sweep: Option<Sweep> = ui.data(|d| d.get_temp(sweep_id()));
    let moving = dragged_layers(dragging, &sel);
    // A layer can't go into itself or its own descendants.
    let blocked = |id: NodeId| moving.contains(&id) || doc.ancestors(id).iter().any(|a| moving.contains(a));
    let mut drop: Option<(NodeId, i8)> = None;
    // The row under a resting pointer, whose cut name moves along.
    let now = ui.input(|i| i.time);
    let resting = ui.input(|i| !i.pointer.any_down()) && dragging.is_none() && !renaming;
    let still = crate::motion::reduced(ui.ctx());
    let was_reading: Option<Reading> = ui.data(|d| d.get_temp(reading_id()));
    let mut reading: Option<Reading> = None;
    // The drag is over a row that takes no drop: the not-allowed cursor shows.
    let mut refused = false;
    // Only the rows in view are laid out and drawn; the rest is empty scroll space.
    // Up and down only (a long name is cut in its row), with its own scroll position per file and
    // page.
    egui::ScrollArea::vertical().id_salt(("layer_list", uid, page)).auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        ui.spacing_mut().item_spacing.y = TREE_GAP;
        let pitch = TREE_ROW + TREE_GAP;
        let top = ui.max_rect().top();
        let left = ui.max_rect().left();
        let total = rows.len() as f32 * pitch;
        let row_w = w.max(viewport.width());
        ui.set_height(total.max(viewport.height()));
        ui.set_width(row_w);
        if let Some(i) = scroll_to {
            // Only as far as it takes: a row in view stays where it is.
            ui.scroll_to_rect(Rect::from_min_size(pos2(left, top + i as f32 * pitch), vec2(row_w, TREE_ROW)), None);
        }
        if rows.is_empty() {
            empty_hint(ui, &t, filter.is_empty());
        }
        drag_autoscroll(ui, dragging.is_some());
        let first = ((viewport.min.y / pitch).floor().max(0.0) as usize).min(rows.len());
        let last = ((viewport.max.y / pitch).ceil().max(0.0) as usize).saturating_add(1).min(rows.len());
        // Compute each visible row's root once, plus one neighbor outside each end
        // so scrolling never rounds a seam in the middle of a selected subtree.
        let selected_ids: BTreeSet<_> = sel.iter().copied().collect();
        let roots_start = first.saturating_sub(1);
        let roots: Vec<_> = rows.iter().take(last.saturating_add(1)).skip(roots_start).map(|r| selection_root(&doc, &selected_ids, r.id)).collect();
        let band = Rect::from_x_y_ranges(left..=(left + row_w), (top + first as f32 * pitch)..=(top + last as f32 * pitch));
        let mut band_ui = ui.new_child(egui::UiBuilder::new().max_rect(band));
        // Stable widget ids for a row wherever the list is scrolled.
        band_ui.skip_ahead_auto_ids(first);
        let ui = &mut band_ui;
        for (i, row) in rows.iter().enumerate().take(last).skip(first) {
            let Some(n) = doc.node(row.id) else { continue };
            let (r, resp) = ui.allocate_exact_size(vec2(row_w, TREE_ROW), Sense::click_and_drag());
            let selected = selected_ids.contains(&row.id);
            a11y::layer_row(&mut app.ui.nav, &resp);
            if sel.last() == Some(&row.id) {
                a11y::prefer(&mut app.ui.nav, Region::Layers, resp.id);
            }
            let info = RowInfo {
                kind: tr(n.kind.label()),
                depth: row.depth,
                selected,
                expanded: row.has_kids.then(|| app.ui.expanded.contains(&row.id)),
                hidden: !n.visible,
                locked: n.locked,
            };
            a11y::tree_item(&resp, if n.name.is_empty() { tr(n.kind.label()) } else { &n.name }, &info);
            let is_comp = is_component(&n.kind);
            let rr = r.shrink2(vec2(8.0, 0.0));
            let bg = hierarchy_bg(&roots, i - roots_start, rr, pitch - TREE_ROW);
            let in_selected = !selected && bg.is_some();
            if let Some((rect, corners)) = bg {
                // Inside a selected component, variant set or instance the rows take its tint.
                let in_comp = roots.get(i - roots_start).copied().flatten().and_then(|r| doc.node(r)).is_some_and(|r| is_component(&r.kind));
                ui.painter().rect_filled(rect, corners, if in_comp { t.component_row_child } else { child_fill(&t) });
            }
            a11y::ring_around(ui, rr, &resp);
            // Over the row, its eye and padlock included (they sit on top of it).
            let over = resp.contains_pointer();
            paint_row_bg(ui, &t, rr, [selected, in_selected, is_comp], over || hover == Some(row.id));
            if over {
                hovered_row = Some(row.id);
            }
            let x0 = row_x0(rr, row.depth);
            if row.depth > INDENT_LEVELS {
                let deep = |j: Option<usize>| j.and_then(|j| rows.get(j)).is_some_and(|r| r.depth > INDENT_LEVELS);
                depth_guide(ui, &t, r, rr, x0, [deep(i.checked_sub(1)), deep(Some(i + 1))]);
            }
            // Expand triangle.
            let fx = |x: f32| crate::widgets::flip_x(rtl, rr, x);
            if row.has_kids {
                let open = app.ui.expanded.contains(&row.id);
                match disclosure(ui, &t, pos2(fx(x0 + 6.0), r.center().y), row.id, open, rtl) {
                    Some(true) => deep = Some((row.id, !open)),
                    Some(false) => toggle = Some(row.id),
                    None => {}
                }
            }
            let icon = node_icon(&doc, row.id);
            let shown = n.visible && !row.dimmed;
            let icon_col = row_color(&t, is_comp || icon == Icon::Slot, shown, t.icon, t.text_tertiary);
            let icon_rect = Rect::from_center_size(pos2(fx(x0 + ICON_AT + LAYER_ICON / 2.0), r.center().y), vec2(LAYER_ICON, LAYER_ICON));
            icons::paint(ui.painter(), icon_rect, icon, icon_col);
            let name_x = x0 + NAME_AT;
            let toggles = swept_state(ui, r, row, n, &mut sweep);
            if app.ui.rename.is_some_and(|rn| rn.id == row.id) {
                if let Some(new) = rename_field(app, ui, row.id, row.depth, &n.name, r) {
                    rename_done = Some((row.id, new));
                }
            } else {
                let col = row_color(&t, is_comp, shown, t.text, t.text_tertiary);
                let name = row_name(n);
                // Up to the lock and eye buttons while they show: the name's start never moves.
                let buttons_shown = (over && !dev) || toggles.0 || toggles.1 || row.locked_above;
                let end = rr.max.x - if buttons_shown { 48.0 } else { 4.0 };
                let area = Rect::from_x_y_ranges(name_x..=end.max(name_x + 1.0), r.y_range());
                let area = crate::widgets::flip_rect(rtl, rr, area);
                let on_name = over && resting && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| area.x_range().contains(p.x));
                if on_name {
                    let since = was_reading.filter(|w| w.id == row.id).map_or(now, |w| w.since);
                    reading = Some(Reading { id: row.id, since });
                }
                // With reduced motion nothing moves: the whole name is in the tooltip at once.
                let t_read = reading.filter(|x| x.id == row.id && !still).map(|x| now - x.since);
                let cut = paint_row_name(ui, area, rtl, name, col, t_read);
                if cut || row.depth > INDENT_LEVELS {
                    let path = layer_path(&doc, row.id, page);
                    let tip = |ui: &mut Ui| name_tip(ui, name, path.as_deref());
                    if (resp.has_focus() && app.ui.nav.keyboard) || (on_name && still) {
                        resp.show_tooltip_ui(tip);
                    } else if on_name {
                        resp.clone().on_hover_ui(tip);
                    }
                }
            }
            let (v, l) = eye_lock(ui, &t, [r, rr], row, n, toggles, over && !dev, dev, &mut sweep);
            vis = v.or(vis);
            lock = l.or(lock);
            if resp.clicked() {
                clicked = Some((row.id, ui.input(|i| i.modifiers)));
            }
            if resp.double_clicked() && double_clicked(app, &resp, icon_rect, &sel, row.id) {
                // The release is also a click: it must not toggle or extend the selection.
                clicked = None;
            }
            if resp.secondary_clicked() {
                if !sel.contains(&row.id) {
                    clicked = Some((row.id, egui::Modifiers::NONE));
                }
                let pos = ui.input(|i| i.pointer.hover_pos()).unwrap_or(r.center());
                app.ui.context_menu = Some((pos, vec![row.id]));
                app.ui.context_menu_shown = false;
            }
            // Drag to reorder.
            if resp.drag_started() && !crate::menus::dev_mode_refuses(app, "node.reparent") {
                ui.data_mut(|d| d.insert_temp(drag_id, row.id));
            }
            // In the row and in the list's view.
            let clip = ui.clip_rect();
            let over = dragging.is_some() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| r.contains(p) && clip.contains(p));
            // What is inside the dragged layers, and inside an instance, takes no drop.
            refused |= over
                && (doc.ancestors(row.id).iter().any(|a| moving.contains(a))
                    || n.parent.is_some_and(|p| reissbrett_engine::components::structure_locked(&doc, p)));
            if dragging.is_some()
                && !blocked(row.id)
                && let Some(p) = ui.input(|i| i.pointer.hover_pos())
                && r.contains(p)
                && clip.contains(p)
            {
                let collapsed = row.has_kids && !app.ui.expanded.contains(&row.id);
                let (zone, open, released) = drop_zone(ui, p, [r, rr], x0, row.id, collapsed, n);
                if open {
                    toggle = Some(row.id);
                }
                if released {
                    drop = Some((row.id, zone));
                }
            }
        }
        // The field of a rename scrolled out of view stays (unseen), so the rename goes on.
        if let Some((i, id, depth)) = rename_row.filter(|(i, ..)| !(first..last).contains(i))
            && let Some(n) = doc.node(id)
        {
            let r = Rect::from_min_size(pos2(band.min.x, top + i as f32 * pitch), vec2(row_w, TREE_ROW));
            if let Some(new) = rename_field(app, ui, id, depth, &n.name, r) {
                rename_done = Some((id, new));
            }
        }
        // Empty space below clears selection.
        let rest = Rect::from_x_y_ranges(band.x_range(), (top + total)..=(top + total.max(viewport.max.y)));
        // A click target for the pointer only (no stop for the keyboard).
        if rest.height() > 0.0 && ui.interact(rest, Id::unique("layers_empty_space"), Sense::CLICK).clicked() {
            app.run("select.none", json!({}));
        }
    });
    ui.data_mut(|d| match reading {
        Some(x) => {
            d.insert_temp(reading_id(), x);
        }
        None => d.remove::<Reading>(reading_id()),
    });
    // The dragged layers' name follows the pointer.
    if let (Some(dg), Some(p)) = (dragging, ui.input(|i| i.pointer.hover_pos())) {
        let label = match moving.len() {
            1 => doc.node(dg).map(|n| n.name.clone()).unwrap_or_default(),
            n => trn("{n} layers", n, &[]),
        };
        let galley = crate::bidi::name_galley(ui.painter(), &label, regular(11.0), t.text, 240.0);
        crate::widgets::drag_ghost(ui.ctx(), p, galley);
        // Over a row that takes no drop (the dragged layers themselves and what is in them).
        if refused {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        }
    }
    if let Some(sw) = sweep {
        finish_sweep(app, ui, sw);
    }
    if ui.input(|i| i.pointer.any_released()) {
        ui.data_mut(|d| {
            d.remove::<NodeId>(drag_id);
            d.remove::<(NodeId, f64)>(Id::unique("layer_drag_hold"));
        });
        if let (Some(_), Some((target, zone))) = (dragging, drop) {
            drop_layers(app, &doc, &rows, &moving, target, zone);
        }
    }
    if let Ok(ds) = app.session.ds_mut() {
        let h = hovered_row;
        if h.is_some() && ds.hover != h {
            ds.hover = h;
        }
    }
    if let Some(id) = toggle
        && !app.ui.expanded.remove(&id)
    {
        app.ui.expanded.insert(id);
    }
    if let Some((id, open)) = deep {
        set_expanded_deep(&doc, id, open, &mut app.ui.expanded);
    }
    if let Some(id) = vis {
        app.run("object.toggleVisible", json!({"ids": [id]}));
    }
    if let Some(id) = lock {
        app.run("object.toggleLock", json!({"ids": [id]}));
    }
    if let Some((id, new)) = rename_done {
        app.run("object.rename", json!({"ids": [id], "name": new}));
    }
    if let Some(id) = rename_next {
        // Only the rename moves: the selection stays on the layer first renamed (measured in
        // Figma's web app, 2026-11-12).
        app.ui.rename = Some(Rename { id, start: true });
    }
    if renaming && app.ui.rename.is_none() {
        a11y::refocus_row(&mut app.ui.nav);
    }
    if let Some((id, m)) = clicked {
        select_clicked(app, &rows, &sel, id, m);
    }
}

#[cfg(test)]
mod rail_tests {
    use super::{RAIL_CARD, RAIL_CARD_MAX, card_width};

    #[test]
    fn the_rail_holds_its_widest_label_with_room_and_stays_within_the_window() {
        assert_eq!(card_width(20.0, 1440.0), RAIL_CARD, "never narrower than the design");
        assert_eq!(card_width(64.5, 1440.0), 81.0, "the label and 8 pt on each side");
        assert_eq!(card_width(400.0, 1440.0), RAIL_CARD_MAX, "a very long label is cut");
        assert_eq!(card_width(90.0, 400.0), 80.0, "a narrow window keeps most of itself");
        assert_eq!(card_width(90.0, 200.0), RAIL_CARD);
    }
}
