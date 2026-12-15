//! Design tokens (UI3 light and dark) and fonts.

use std::sync::{Arc, OnceLock};

use crate::palette::{self, ZINC_50, ZINC_100, ZINC_200, ZINC_300, ZINC_400, ZINC_500, ZINC_600, ZINC_700, ZINC_800, ZINC_900, ZINC_950};
use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    /// Dim text: disabled controls, placeholders, hints. At least 3:1 against the panels, fields
    /// and selected rows, yet dimmer than `text_secondary`.
    pub text_tertiary: Color32,
    pub icon: Color32,
    pub icon_secondary: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub field: Color32,
    pub field_hover_border: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_on: Color32,
    pub accent_text: Color32,
    pub selected_row: Color32,
    pub selected_row_child: Color32,
    /// Component, variant and instance names and icons in the panels: at least 4.5:1 (WCAG AA
    /// for text) on the panel, on a hovered row and on `component_row`. The canvas keeps
    /// [`COMPONENT`] for its outlines and labels.
    pub component: Color32,
    /// The motion timeline's violet: the playhead, its time chip, keyframes (design: #A78BFA dark,
    /// a deeper violet on light for 3:1 on the panel).
    pub motion: Color32,
    /// A selected component's row in the Layers panel.
    pub component_row: Color32,
    /// The rows inside a selected component: a tone of its row (`selected_row_child` is the plain
    /// selection's).
    pub component_row_child: Color32,
    pub danger: Color32,
    /// Red lettering (a licence warning, an error line): at least 4.5:1 on the panel and on a
    /// field. [`DANGER`] stays for fills, outlines and the canvas guides.
    pub danger_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub guide: Color32,
    /// Auto layout padding grips on the canvas.
    pub padding_grip: Color32,
    /// Contrasting edge around padding grips, including their dimmed state.
    pub padding_grip_border: Color32,
    pub tab_bar: Color32,
    pub tab_active: Color32,
    pub shadow: Color32,
    pub menu: Color32,
    pub menu_text: Color32,
    pub menu_hover: Color32,
    pub menu_dim: Color32,
    /// The ring around the control with the keyboard (keyboard navigation): at least 3:1 against
    /// the panels and the canvas.
    pub focus: Color32,
    /// The global icon rail (and, on Home, the main menu): outside the workspace, darker than the
    /// canvas. Dark: Zinc 950; light: Zinc 200 (the design's `UI/rail`).
    pub rail: Color32,
    /// A hovered item on the rail: it must stand out from [`Tokens::rail`], which the ordinary
    /// `hover` tone does not in the light theme.
    pub rail_hover: Color32,
    /// The app's outer shell: the top bar and the 8 pt gutter around the workspace (the design's
    /// `UI/app-chrome`).
    pub chrome: Color32,
    /// Semi-transparent panel surface (dark 90 %, light 90 %) for a material that lets what is
    /// behind show through (the design's `UI/glass-panel`, which says 72 % dark). Not blurred: egui
    /// cannot blur what is behind a surface, so the glass is the translucency alone (RSB-172). The
    /// dark panel floats over the page's own background, which can be light, so its alpha is higher
    /// than the design's until the blur exists: at 72 % the secondary text fell below 4.5:1.
    pub glass_panel: Color32,
    /// The dialogs' and popovers' surface (dark 93 %, light 97 %). The design says 84 % and 95 %
    /// with a blur of 40; until the blur exists (RSB-172) the alpha is higher so text behind stays unreadable.
    pub glass_dialog: Color32,
    /// What marks the active tool, a checked box or a chosen radio: Zinc 50 on the dark theme,
    /// Zinc 900 on the light one (the design's `UI/tool-selected`). Neutral: cyan is no general
    /// accent any more.
    pub tool_selected: Color32,
    /// Ink on [`Tokens::tool_selected`] (`UI/tool-selected-on`).
    pub tool_selected_on: Color32,
    /// The 1 px edge of a text field: Zinc 700 on the dark theme; on the light one a grey that
    /// keeps 3:1 against the surface (RSB-174).
    pub field_edge: Color32,
    /// What the edge brightens to as the pointer comes near (Zinc 400 on the dark theme, Zinc 800
    /// on the light one); see `widgets::paint_field_edge`.
    pub field_edge_hot: Color32,
    /// A checked box's fill (Zinc 700 on the dark theme, the tool colour on the light one) and
    /// the tick on it (RSB-174).
    pub check_fill: Color32,
    pub check_mark: Color32,
    /// The thin outline of a floating surface: a panel, a popover, the toolbar (`UI/edge`).
    pub edge: Color32,
    /// A divider line (`UI/separator`): Zinc 400 or 500 at 20 %.
    pub separator: Color32,
    /// The veil behind a modal dialog (`UI/modal-backdrop`): the editor stays recognisable.
    pub modal_backdrop: Color32,
}

/// `c` with its opacity set to `alpha` (0 to 1), for the glass tokens.
fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Radius of a compact control: a field, button, dropdown or menu row (the design's `radius/control`).
pub const RADIUS_CONTROL: u8 = 8;
/// Radius of a panel's visible surface inside the workspace: [`RADIUS_WORKSPACE`] less
/// [`WORKSPACE_INSET`] (the design's `radius/panel`).
pub const RADIUS_PANEL: u8 = 20;
/// Radius of the workspace's clip and of Home's content area (the design's `radius/panel-clip`).
pub const RADIUS_WORKSPACE: u8 = 28;
/// The gutter between the outer shell and the workspace, and between a pane and its visible
/// surface (the design's `shell/workspace-inset`).
pub const WORKSPACE_INSET: f32 = 8.0;
/// Radius of a menu, flyout or popover surface (the design's `Menus/*` and `Popovers/*`: R20).
pub const RADIUS_MENU: u8 = RADIUS_PANEL;
/// The gap between a menu's edge and its rows (the design's 8 pt menu padding).
pub const MENU_INSET: f32 = 8.0;
/// The inset of a panel's header from its pane (the design's `panel/heading-inset`): the surface's
/// own inset plus 16 pt inside it.
pub const HEADING_INSET: f32 = 24.0;

/// The radius of a surface nested in one of radius `outer`, `inset` in from it: `max(0, outer -
/// inset)`, never more than half the shorter edge of the nested surface (`shorter_edge`), so both
/// outlines share one centre of curvature.
pub fn concentric_radius(outer: f32, inset: f32, shorter_edge: f32) -> f32 {
    (outer - inset).max(0.0).min((shorter_edge / 2.0).max(0.0))
}

/// The radius of a row in a menu, flyout or popover: the surface's R20 less [`MENU_INSET`] (12).
pub fn menu_row_radius() -> egui::CornerRadius {
    concentric(RADIUS_MENU, MENU_INSET, 28.0)
}

/// [`concentric_radius`] as the radius a painter takes.
pub fn concentric(outer: u8, inset: f32, shorter_edge: f32) -> egui::CornerRadius {
    egui::CornerRadius::same(concentric_radius(f32::from(outer), inset, shorter_edge).round().clamp(0.0, 255.0) as u8)
}

/// The soft shadow of a surface that floats over the workspace. Paint it BEFORE the surface: the
/// shadow shape is a blurred filled rectangle, so painted after, it would darken the surface.
pub fn float_shadow(painter: &egui::Painter, rect: egui::Rect, radius: u8, t: &Tokens) {
    let shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 70 } else { 28 }) };
    painter.add(shadow.as_shape(rect, egui::CornerRadius::same(radius)));
}

/// The hairline of [`Tokens::edge`] inside the edge of a floating surface, painted over it.
pub fn float_outline(painter: &egui::Painter, rect: egui::Rect, radius: u8, t: &Tokens) {
    painter.rect_stroke(rect, egui::CornerRadius::same(radius), Stroke::new(1.0, t.edge), egui::StrokeKind::Inside);
}

/// How much the shadow of [`float_shadow`] darkens the point `p` (0 none, 1 black), computed: the
/// shadow is a rounded rectangle shifted down by its offset, whose edge fades over its blur width.
/// Used where the shadow has to be drawn into a shape of its own (the corners of [`round_corners_over`]).
/// `colour` with its rgb scaled by `keep` (1 unchanged, 0 black), its alpha kept.
fn darken(colour: Color32, keep: f32) -> Color32 {
    let [r, g, b, a] = colour.to_array();
    let f = |v: u8| (f32::from(v) * keep).round() as u8;
    Color32::from_rgba_premultiplied(f(r), f(g), f(b), a)
}

fn float_shadow_alpha(rect: egui::Rect, radius: f32, p: egui::Pos2, t: &Tokens) -> f32 {
    const OFFSET_Y: f32 = 4.0;
    const BLUR: f32 = 14.0;
    let peak = f32::from(if t.dark { 70u8 } else { 28u8 }) / 255.0;
    let c = rect.center() + egui::vec2(0.0, OFFSET_Y);
    let half = rect.size() / 2.0 - egui::Vec2::splat(radius);
    let q = (p - c).abs() - half;
    let outside = q.max(egui::Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius;
    let k = (0.5 - outside / BLUR).clamp(0.0, 1.0);
    peak * k * k * (3.0 - 2.0 * k)
}

/// Round the four corners of `rect` (radius `radius`, at most half its shorter edge) by painting
/// what lies outside the rounded outline in `outside`, the colour of the surface behind. egui
/// clips only to rectangles, so a rounded clip is drawn this way, over everything the rectangle
/// holds: call it after the contents. The edge is softened with a hairline in the same colour.
pub fn round_corners(painter: &egui::Painter, rect: egui::Rect, radius: f32, outside: Color32) {
    round_corners_over(painter, rect, radius, outside, None, None);
}

/// [`round_corners`] with `behind`, a texture laid over its screen rect, painted into the corners
/// instead of the flat colour (what the workspace's gutters show: the canvas, not the page colour),
/// and `shadow`, the tokens of a floating surface whose [`float_shadow`] reaches into the corners:
/// the shadow is darkened into them, so it follows the rounded outline instead of stopping at the
/// corner's square, where the corner shape would otherwise have painted it over.
pub fn round_corners_over(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    outside: Color32,
    behind: Option<(egui::TextureId, egui::Rect)>,
    shadow: Option<&Tokens>,
) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    if r < 0.5 || outside == Color32::TRANSPARENT {
        return;
    }
    const STEPS: usize = 10;
    // Rings from the arc to the corner point: the shadow changes along them, so the corner's
    // triangles are cut up to follow it.
    const RINGS: usize = 4;
    let corners = [
        (rect.left_top(), egui::pos2(rect.min.x + r, rect.min.y + r), std::f32::consts::PI),
        (egui::pos2(rect.max.x, rect.min.y), egui::pos2(rect.max.x - r, rect.min.y + r), std::f32::consts::PI * 1.5),
        (rect.right_bottom(), egui::pos2(rect.max.x - r, rect.max.y - r), 0.0),
        (egui::pos2(rect.min.x, rect.max.y), egui::pos2(rect.min.x + r, rect.max.y - r), std::f32::consts::FRAC_PI_2),
    ];
    let mut mesh = egui::epaint::Mesh::default();
    let vertex = |mesh: &mut egui::epaint::Mesh, p: egui::Pos2| {
        let dark = shadow.map_or(0.0, |t| float_shadow_alpha(rect, r, p, t));
        let keep = 1.0 - dark;
        match behind {
            Some((texture, at)) if at.is_positive() => {
                mesh.texture_id = texture;
                let uv = egui::pos2(((p.x - at.min.x) / at.width()).clamp(0.0, 1.0), ((p.y - at.min.y) / at.height()).clamp(0.0, 1.0));
                mesh.vertices.push(egui::epaint::Vertex { pos: p, uv, color: Color32::from_gray((255.0 * keep).round() as u8) });
            }
            _ => mesh.colored_vertex(p, darken(outside, keep)),
        }
    };
    for (corner, centre, from) in corners {
        let arc: Vec<egui::Pos2> = (0..=STEPS)
            .map(|i| {
                let a = from + std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
                centre + egui::vec2(a.cos(), a.sin()) * r
            })
            .collect();
        let base = mesh.vertices.len() as u32;
        for p in &arc {
            for k in 0..=RINGS {
                vertex(&mut mesh, p.lerp(corner, k as f32 / RINGS as f32));
            }
        }
        let at = |i: usize, k: usize| base + (i * (RINGS + 1) + k) as u32;
        for i in 0..STEPS {
            for k in 0..RINGS {
                mesh.add_triangle(at(i, k), at(i + 1, k), at(i, k + 1));
                mesh.add_triangle(at(i + 1, k), at(i + 1, k + 1), at(i, k + 1));
            }
        }
        // A hairline along the arc, so its edge is antialiased.
        if behind.is_none() && shadow.is_none() {
            painter.add(egui::Shape::line(arc, Stroke::new(1.0, outside)));
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Reißbrett's signature cyan for solid surfaces on dark ones (cyan 400).
pub const BRAND: Color32 = palette::CYAN_400;
/// Contrast-safe cyan (cyan 675) for thin selection outlines and white-on-cyan labels.
/// It reaches 4.5:1 on white and 3:1 on the dark theme's panels and canvas.
pub const ACCENT: Color32 = palette::CYAN_675;
/// The neutral mark of the interface's own thin selections and drop lines (Zinc 500: 3:1 on both
/// themes' panels). Cyan is no general accent any more (RSB-139); [`ACCENT`] stays for the canvas.
pub const MARK: Color32 = palette::ZINC_500;
/// Ink on the bright cyan surfaces (white would not have enough contrast).
pub const ACCENT_ON: Color32 = palette::ZINC_950;

/// Id of the canvas overlays' cyan for this frame ([`set_canvas_page`]).
const CANVAS_ACCENT: &str = "reissbrett-canvas-accent";
/// Id of the page colour the canvas shows this frame ([`set_canvas_page`]).
const CANVAS_PAGE: &str = "reissbrett-canvas-page";

/// Remember the page colour the canvas shows. Its overlays (outlines, handles, arrows) take
/// whichever cyan contrasts more with it: the bright one on a dark page, the darker on a light one.
pub fn set_canvas_page(ctx: &Context, page: Color32) {
    let pick = if c(BRAND).contrast(c(page)) > c(ACCENT).contrast(c(page)) { BRAND } else { ACCENT };
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(CANVAS_ACCENT), pick);
        d.insert_temp(egui::Id::unique(CANVAS_PAGE), page);
    });
}

/// `text` for lettering drawn straight on the page (frame names): the page's colour is part of the
/// file, so a light interface over a dark page (or the reverse) would leave it unreadable. When
/// `text` reaches 4.5:1 on the page it stays, else the other theme's `pick` of it is used.
pub fn on_canvas_page(ctx: &Context, text: Color32, pick: impl Fn(&Tokens) -> Color32) -> Color32 {
    let Some(page) = ctx.data(|d| d.get_temp::<Color32>(egui::Id::unique(CANVAS_PAGE))) else { return text };
    if c(text).contrast(c(page)) >= 4.5 {
        return text;
    }
    let other = pick(&if Tokens::get(ctx).dark { Tokens::light() } else { Tokens::dark() });
    if c(other).contrast(c(page)) > c(text).contrast(c(page)) { other } else { text }
}

/// `x` (opaque) as a document colour, for its contrast with another.
fn c(x: Color32) -> reissbrett_color::Color {
    reissbrett_color::Color::new(f32::from(x.r()) / 255.0, f32::from(x.g()) / 255.0, f32::from(x.b()) / 255.0, 1.0)
}

/// The cyan for overlays drawn on the page ([`set_canvas_page`]); [`ACCENT`] before a page shows.
pub fn canvas_accent(ctx: &Context) -> Color32 {
    ctx.data(|d| d.get_temp(egui::Id::unique(CANVAS_ACCENT))).unwrap_or(ACCENT)
}

/// A fill under white text: the darker cyan stands in for the bright one.
pub fn under_white(c: Color32) -> Color32 {
    if c == BRAND { ACCENT } else { c }
}

/// An AI agent attached over MCP: its avatar and the outline of the layers it works on (none of
/// the people colours, so it never looks like someone in a live session).
pub const AGENT: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);

pub const COMPONENT: Color32 = Color32::from_rgb(0x97, 0x47, 0xFF);
// Status and component hues, kept outside the zinc and cyan scales so they stay apart from the
// accent (`theme_contrast_tests`).
/// Errors, destructive actions and the canvas guides.
pub const DANGER: Color32 = Color32::from_rgb(0xF2, 0x48, 0x22);
/// Red lettering in the light theme (5.5:1 on white, 4.7:1 on the page grey).
const DANGER_TEXT_LIGHT: Color32 = Color32::from_rgb(0xC5, 0x30, 0x0E);
/// The same in the dark theme (6.5:1 on the panel, 4.5:1 on a hovered row or a field).
const DANGER_TEXT_DARK: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x6E);
/// Dim text in the dark theme: dimmer than secondary text, 3.2:1 on a pressed row (`ZINC_400`
/// reaches 2.9:1 there).
const TEXT_TERTIARY_DARK: Color32 = Color32::from_rgb(0xA5, 0xA5, 0xAE);
pub const WARNING: Color32 = Color32::from_rgb(0xFF, 0xCD, 0x29);
/// Auto layout padding grips on the canvas.
pub const PADDING_GRIP: Color32 = Color32::from_rgb(0xF2, 0x48, 0x8C);
/// Component, variant and instance names in the light theme, and the rows of a selected one.
const COMPONENT_TEXT_LIGHT: Color32 = Color32::from_rgb(0x86, 0x38, 0xF0);
const COMPONENT_ROW_LIGHT: Color32 = Color32::from_rgb(0xF1, 0xE9, 0xFF);
const COMPONENT_ROW_CHILD_LIGHT: Color32 = Color32::from_rgb(0xF8, 0xF4, 0xFF);
/// The same in the dark theme.
const COMPONENT_TEXT_DARK: Color32 = Color32::from_rgb(0xDC, 0x8C, 0xFF);
const COMPONENT_ROW_DARK: Color32 = Color32::from_rgb(0x3E, 0x30, 0x52);
const COMPONENT_ROW_CHILD_DARK: Color32 = Color32::from_rgb(0x36, 0x2B, 0x47);
/// Handoff status badges (white text on these, in both themes).
pub const DEV_READY: Color32 = Color32::from_rgb(0x08, 0x7D, 0x4F);
pub const DEV_CHANGED: Color32 = Color32::from_rgb(0xA7, 0x5B, 0x00);
pub const DEV_COMPLETED: Color32 = Color32::from_rgb(0x6E, 0x6E, 0x73);

impl Tokens {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: ZINC_50,
            panel: ZINC_50,
            canvas: ZINC_100,
            border: ZINC_200,
            border_strong: ZINC_300,
            text: ZINC_900,
            // 6.9:1 on fields and hovered rows, 6.4:1 on a selected component row: WCAG AA.
            text_secondary: ZINC_600,
            // Dim text: 4.1:1 on the selected component row (the tightest of the rows it
            // lands on), still dimmer than secondary text.
            text_tertiary: ZINC_500,
            icon: ZINC_900,
            icon_secondary: ZINC_500,
            hover: ZINC_100,
            pressed: ZINC_200,
            field: ZINC_100,
            field_hover_border: ZINC_300,
            // Neutral (the design's `UI/accent`): Zinc 900 with Zinc 50 ink, a shade lighter
            // under the pointer. Cyan is no general action, selection or navigation colour.
            accent: ZINC_900,
            accent_hover: ZINC_700,
            accent_on: ZINC_50,
            accent_text: ZINC_900,
            selected_row: ZINC_200,
            selected_row_child: ZINC_100,
            // A shade darker than the canvas purple: 5.5:1 on white, 4.7:1 on the selected
            // component row and 5.0:1 on a hovered row (the canvas purple reaches 3.8:1 and 4.1:1).
            component: COMPONENT_TEXT_LIGHT,
            motion: Color32::from_rgb(0x7C, 0x3A, 0xED),
            component_row: COMPONENT_ROW_LIGHT,
            component_row_child: COMPONENT_ROW_CHILD_LIGHT,
            danger: DANGER,
            danger_text: DANGER_TEXT_LIGHT,
            success: DEV_READY,
            warning: WARNING,
            guide: DANGER,
            padding_grip: PADDING_GRIP,
            padding_grip_border: Color32::WHITE,
            tab_bar: ZINC_200,
            tab_active: ZINC_50,
            shadow: Color32::from_black_alpha(40),
            // Menus, flyouts and popovers are the theme's own surface (the design's Light
            // elevation), with a neutral highlight: no longer the dark menu of the first UI3.
            menu: ZINC_50,
            menu_text: ZINC_900,
            menu_hover: ZINC_200,
            // 7.4:1 on the menu, so a shortcut or a disabled row still reads.
            menu_dim: ZINC_600,
            // Neutral (`UI/focus-ring`): 7:1 on the panel.
            focus: ZINC_600,
            rail: ZINC_200,
            rail_hover: ZINC_300,
            chrome: ZINC_200,
            glass_panel: with_alpha(ZINC_50, 0.90),
            glass_dialog: with_alpha(ZINC_50, 0.97),
            tool_selected: ZINC_900,
            tool_selected_on: ZINC_50,
            field_edge: ZINC_500,
            field_edge_hot: ZINC_800,
            check_fill: ZINC_900,
            check_mark: ZINC_50,
            edge: with_alpha(ZINC_900, 0.12),
            separator: with_alpha(ZINC_500, 0.20),
            modal_backdrop: with_alpha(ZINC_950, 0.30),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: ZINC_800,
            panel: ZINC_800,
            canvas: ZINC_900,
            border: ZINC_700,
            border_strong: ZINC_600,
            text: ZINC_50,
            text_secondary: ZINC_300,
            text_tertiary: TEXT_TERTIARY_DARK,
            icon: ZINC_100,
            icon_secondary: ZINC_300,
            hover: ZINC_700,
            pressed: ZINC_600,
            // The design's `UI/field`: darker than the panel it sits on.
            field: ZINC_900,
            field_hover_border: ZINC_600,
            accent: ZINC_700,
            accent_hover: ZINC_600,
            accent_on: ZINC_50,
            accent_text: ZINC_100,
            selected_row: ZINC_700,
            // Between the selected row and the panel.
            selected_row_child: Color32::from_rgb(0x33, 0x33, 0x38),
            // 5.6:1 on the panel, 4.6:1 on the selected component row, 4.8:1 on a hovered row
            // (the canvas purple reaches 3.1:1 and 2.7:1, #1903).
            component: COMPONENT_TEXT_DARK,
            motion: Color32::from_rgb(0xA7, 0x8B, 0xFA),
            component_row: COMPONENT_ROW_DARK,
            component_row_child: COMPONENT_ROW_CHILD_DARK,
            danger: DANGER,
            danger_text: DANGER_TEXT_DARK,
            success: DEV_READY,
            warning: WARNING,
            guide: DANGER,
            padding_grip: PADDING_GRIP,
            padding_grip_border: Color32::WHITE,
            tab_bar: ZINC_950,
            tab_active: ZINC_800,
            shadow: Color32::from_black_alpha(90),
            menu: ZINC_800,
            menu_text: ZINC_50,
            menu_hover: ZINC_700,
            menu_dim: ZINC_400,
            focus: ZINC_300,
            rail: ZINC_950,
            rail_hover: ZINC_800,
            chrome: ZINC_950,
            glass_panel: with_alpha(ZINC_900, 0.90),
            glass_dialog: with_alpha(ZINC_900, 0.93),
            tool_selected: ZINC_50,
            tool_selected_on: ZINC_950,
            field_edge: ZINC_700,
            field_edge_hot: ZINC_400,
            check_fill: ZINC_700,
            check_mark: ZINC_50,
            edge: with_alpha(Color32::WHITE, 0.10),
            separator: with_alpha(ZINC_400, 0.20),
            modal_backdrop: with_alpha(ZINC_950, 0.64),
        }
    }

    pub fn get(ctx: &Context) -> Tokens {
        ctx.data(|d| d.get_temp::<Tokens>(tokens_id())).unwrap_or_else(Tokens::light)
    }
}

/// Stable id for temporary theme tokens.
fn tokens_id() -> egui::Id {
    egui::Id::unique("reissbrett_tokens")
}

/// How long egui fades a popup, menu or window in and runs its own hover fades: the dropdown
/// surface time of the micro-animation rules ([`crate::anim`], RSB-162).
const ANIMATION_TIME: f32 = crate::anim::SURFACE_S;

/// Install tokens and egui visuals.
pub fn apply(ctx: &Context, t: Tokens) {
    apply_with(ctx, t, false);
}

/// [`apply`], with egui's own animations (hover fades, openings, smooth scrolling to a target) off
/// when the system or the preferences ask for reduced motion. Prototype transitions still play.
pub fn apply_with(ctx: &Context, t: Tokens, reduce_motion: bool) {
    ctx.data_mut(|d| d.insert_temp(tokens_id(), t));
    ctx.set_visuals(visuals(t));
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        // A compact control is 28 pt high (the design's `control/field-height`).
        s.spacing.interact_size = egui::vec2(24.0, crate::widgets::FIELD_H);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.window_margin = egui::Margin::same(12);
        s.text_styles = [
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(13.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace)),
        ]
        .into();
        s.interaction.tooltip_delay = 0.4;
        s.animation_time = if reduce_motion { 0.0 } else { ANIMATION_TIME };
        s.scroll_animation = if reduce_motion { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
        // Scroll bars: a handle in a tone of the text colour over the panel, never a bright
        // full-strength bar across the panels' controls. (egui's width: the window's resize edge
        // covers the outer 5 points of the bar.)
        s.spacing.scroll.active_handle_opacity = SCROLL_HANDLE_OPACITY;
        s.spacing.scroll.interact_handle_opacity = SCROLL_HANDLE_HOVER_OPACITY;
    });
}

/// How strongly a scroll bar's handle shows over its panel, and while hovered or dragged.
pub(crate) const SCROLL_HANDLE_OPACITY: f32 = 0.5;
pub(crate) const SCROLL_HANDLE_HOVER_OPACITY: f32 = 0.7;

/// egui visuals for tokens `t`.
fn visuals(t: Tokens) -> Visuals {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.panel;
    v.window_fill = t.glass_dialog;
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.hover;
    v.override_text_color = Some(t.text);
    v.window_stroke = Stroke::new(1.0, t.border);
    // A dialog and a menu are panel-sized surfaces (R20): a menu's rows sit 8 in from its edge, so
    // they take the concentric 12 ([`menu_row_radius`]).
    v.window_corner_radius = egui::CornerRadius::same(RADIUS_PANEL);
    v.menu_corner_radius = egui::CornerRadius::same(RADIUS_MENU);
    v.selection.bg_fill = t.accent.gamma_multiply(0.3);
    // Also the colour of selected text on that highlight (and a focused text box's outline): the
    // theme's readable cyan, not the darker one that sinks into the dark theme's highlight.
    v.selection.stroke = Stroke::new(1.0, t.accent_text);
    v.hyperlink_color = t.accent_text;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = egui::CornerRadius::same(RADIUS_CONTROL);
        w.fg_stroke = Stroke::new(1.0, t.text);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.noninteractive.bg_fill = t.panel;
    v.widgets.inactive.bg_fill = t.field;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.field_hover_border);
    v.widgets.active.bg_fill = t.pressed;
    v.widgets.active.weak_bg_fill = t.pressed;
    v.widgets.active.bg_stroke = Stroke::new(1.0, t.border_strong);
    // A window's title bar paints with the "open" fill, so it must match the panel the window body uses.
    v.widgets.open.weak_bg_fill = t.panel;
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: t.shadow };
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: t.shadow };
    v.text_cursor.stroke = Stroke::new(1.0, t.text);
    v
}

/// Draw `f` with the dark tokens and visuals: controls on the dark popovers (the style browser's
/// style editor), whichever theme the app shows.
pub fn on_dark<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let saved = Tokens::get(&ctx);
    let dark = Tokens::dark();
    ctx.data_mut(|d| d.insert_temp(tokens_id(), dark));
    let r = ui
        .scope(|ui| {
            *ui.visuals_mut() = visuals(dark);
            f(ui)
        })
        .inner;
    ctx.data_mut(|d| d.insert_temp(tokens_id(), saved));
    r
}

/// UI fonts: Inter and the Archivo wordmark (from the craft-fonts build input) when present;
/// otherwise egui's defaults. With
/// `system`, also system faces for scripts those lack (Hebrew, joined Arabic, Ethiopic, the Indic
/// scripts and the others [`crate::bidi::script_fallbacks`] names) so names in them show,
/// and faces for the CJK scripts in `cjk` ([`crate::cjk`]), and the colour emoji face with its
/// [`crate::cjk::EMOJI`] bit, ahead of egui's monochrome emoji.
///
/// The craft-fonts set embeds Noto Sans Arabic and Noto Sans Hebrew; with `system` off those
/// built-in faces are the whole RTL fallback, so tests and releases do not depend on installed fonts.
pub fn install_fonts(ctx: &Context, system: bool, cjk: u8) {
    let mut fonts = FontDefinitions::default();
    let find = |family: &str, style: &str| reissbrett_text::CRAFT_FONTS.iter().find(|f| f.family == family && f.style == style).map(|f| f.bytes);
    let regular = find("Inter", "Regular");
    let semibold = find("Inter", "SemiBold").or_else(|| find("Inter", "Bold"));
    if let Some(r) = regular {
        fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(r)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "inter".into());
        }
    }
    let sb_name = if let Some(sb) = semibold {
        fonts.font_data.insert("inter-semibold".into(), Arc::new(FontData::from_static(sb)));
        "inter-semibold"
    } else {
        "inter"
    };
    let mut semi: Vec<String> = Vec::new();
    if fonts.font_data.contains_key(sb_name) {
        semi.push(sb_name.into());
    }
    semi.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    // Keep the logo's typeface independent of UI text. System Archivo is used when available;
    // releases with craft-fonts embed it so the wordmark does not depend on installation.
    let archivo = find("Archivo", "SemiBold").map(FontData::from_static).or_else(|| {
        system
            .then(|| reissbrett_text::find_face("Archivo", "SemiBold"))
            .flatten()
            .filter(|face| face.family == "Archivo")
            .map(|face| font_data(&face))
    });
    let mut brand = Vec::new();
    if let Some(data) = archivo {
        fonts.font_data.insert("archivo".into(), Arc::new(data));
        brand.push("archivo".into());
    }
    brand.extend(fonts.families.get(&FontFamily::Name("semibold".into())).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("brand".into()), brand);
    // CJK and other scripts from craft-fonts as fallbacks (Noto Sans CJK only with REISSBRETT_EMBED_CJK).
    const BUILT_IN: [&str; 7] =
        ["Inter", "BIZ UDPGothic", "Noto Sans CJK SC", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Georgian", "Noto Sans Thai"];
    let lang = crate::i18n::current().map_or("en", |l| l.code);
    // A Chinese UI draws Han in a Chinese face: the built-in Japanese one goes after the system faces.
    let late = |family: &str| family == "BIZ UDPGothic" && crate::cjk::language(lang) == crate::cjk::HAN;
    let craft = |last: bool| {
        reissbrett_text::CRAFT_FONTS
            .iter()
            .filter(move |f| f.family != "Inter" && f.style == "Regular" && BUILT_IN.contains(&f.family) && late(f.family) == last)
            .map(|f| (format!("craft-{}", f.family), crate::cjk::ui_font(f.family, FontData::from_static(f.bytes))))
    };
    let mut extra: Vec<(String, FontData)> = craft(false).collect();
    if system {
        // What the built-in faces above already draw.
        let embedded = |c: char| {
            BUILT_IN
                .into_iter()
                .filter(|f| !late(f) && reissbrett_text::CRAFT_FONTS.iter().any(|cf| cf.family == *f))
                .filter_map(|f| reissbrett_text::find_face(f, "Regular"))
                .any(|x| x.has_char(c))
        };
        let mut taken = Vec::new();
        extra.extend(crate::bidi::script_fallbacks(&embedded, &mut taken));
        extra.extend(key_symbol_fallbacks(&embedded, &mut taken));
        extra.extend(crate::cjk::faces(cjk, lang, &embedded).iter().map(|f| {
            let (key, data) = system_font(f);
            (key, crate::cjk::ui_font(&f.family, data))
        }));
    }
    extra.extend(craft(true));
    let emoji = (system && cjk & crate::cjk::EMOJI != 0).then(color_emoji).flatten();
    let emoji_key = emoji.as_ref().map(|(key, _)| key.clone());
    for (key, data) in emoji.into_iter().chain(extra) {
        fonts.font_data.insert(key.clone(), Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Name("semibold".into())] {
            if let Some(list) = fonts.families.get_mut(&fam) {
                // Colour emoji ahead of egui's monochrome ones; the other faces after everything.
                let at = emoji_key.as_ref().filter(|k| **k == key).and_then(|_| list.iter().position(|n| n == "NotoEmoji-Regular"));
                list.insert(at.unwrap_or(list.len()), key.clone());
            }
        }
    }
    // Through the runtime's font loader: it records what framework text reads of the definitions
    // (the semibold family Reißbrett defines above), and a pass that installs them is laid out again.
    craft_ui::fonts::load(ctx, fonts);
}

/// The system's colour emoji face. Desktop only: the web build draws no colour glyphs, and Noto
/// Color Emoji has no outlines to fall back on.
fn color_emoji() -> Option<(String, FontData)> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    reissbrett_text::face_with_char('\u{1F600}', &reissbrett_text::EMOJI_FAMILIES).map(|f| system_font(&f))
}

/// A system face's egui font name and data.
fn system_font(face: &reissbrett_text::Face) -> (String, FontData) {
    (format!("system-{}-{}", face.family, face.style), font_data(face))
}

/// The glyphs macOS shortcuts are written with ([`reissbrett_engine::keymap::display`]).
const KEY_SYMBOLS: &str = "⌃⌥⇧⌘⌫↵⇥⇞⇟←→↑↓";
/// System families that have them, in order of preference.
const KEY_FAMILIES: [&str; 6] = ["Lucida Grande", "Apple Symbols", "Segoe UI Symbol", "DejaVu Sans", "Noto Sans Symbols 2", "FreeSans"];

/// System faces for the shortcut glyphs the UI's own fonts lack (egui's default face has ⌘ but
/// not ⌥ or ↵); `taken` as for [`system_fallbacks`].
fn key_symbol_fallbacks(have: &dyn Fn(char) -> bool, taken: &mut Vec<Arc<reissbrett_text::Face>>) -> Vec<(String, FontData)> {
    system_fallbacks(KEY_SYMBOLS.chars(), &KEY_FAMILIES, have, taken)
}

/// System faces, the first of `families` that has each, for the `samples` neither the UI's own
/// fonts (`have`) nor the faces already `taken` draw. Each face found joins `taken`, so a face that
/// several lists name is added once.
pub(crate) fn system_fallbacks(
    samples: impl IntoIterator<Item = char>,
    families: &[&str],
    have: &dyn Fn(char) -> bool,
    taken: &mut Vec<Arc<reissbrett_text::Face>>,
) -> Vec<(String, FontData)> {
    let mut out = Vec::new();
    for c in samples {
        if have(c) || taken.iter().any(|f| f.has_char(c)) {
            continue;
        }
        let Some(face) = reissbrett_text::face_with_char(c, families) else { continue };
        out.push(system_font(&face));
        taken.push(face);
    }
    out
}

/// egui font data over a face's bytes, without copying them (CJK faces are 10–20 MB). Font
/// database faces are never dropped, so a system face's shared bytes are kept for good: leaking
/// one more reference to them costs a pointer and gives egui the `'static` slice it needs.
pub fn font_data(face: &reissbrett_text::Face) -> FontData {
    let bytes: &'static [u8] = match &face.bytes {
        reissbrett_text::fontdb::FontBytes::Static(b) => b,
        reissbrett_text::fontdb::FontBytes::Shared(v) => Box::leak(Box::new(v.clone())).as_slice(),
    };
    let mut data = FontData::from_static(bytes);
    data.index = face.index;
    data
}

/// The UI's type scale in points (the design's roles: Small 11, Control and Reading 12, List and
/// Label 13, Heading 14, Panel 16; 9 is the micro badge). Sizes in between snap to the nearest
/// step, so half sizes at a call site cannot make neighbouring texts uneven.
pub fn snap_size(size: f32) -> f32 {
    match size {
        s if s < 10.0 => 9.0,
        s if s < 11.25 => 11.0,
        s if s < 12.25 => 12.0,
        s if s < 13.25 => 13.0,
        s if s < 14.5 => 14.0,
        s if s <= 16.0 => 16.0,
        s => s,
    }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(snap_size(size), FontFamily::Name("semibold".into()))
}

pub fn brand(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("brand".into()))
}

/// The two-tone "Reißbrett" wordmark used in the home sidebar and About window.
pub fn paint_wordmark(painter: &egui::Painter, left_center: egui::Pos2, size: f32, t: &Tokens) {
    let font = brand(size);
    let first = painter.layout_no_wrap("Reiß".into(), font.clone(), t.text);
    let first_width = first.size().x;
    painter.galley(egui::pos2(left_center.x, left_center.y - first.size().y / 2.0), first, t.text);
    painter.text(egui::pos2(left_center.x + first_width, left_center.y), egui::Align2::LEFT_CENTER, "brett", font, t.accent_text);
}

/// Paint the owner's original chameleon icon from the existing app asset.
pub fn paint_app_icon(ui: &egui::Ui, rect: egui::Rect) {
    static ICON: OnceLock<Option<egui::ColorImage>> = OnceLock::new();
    let image = ICON.get_or_init(|| {
        let rgba = image::load_from_memory(include_bytes!("../../../assets/app-icon/reissbrett-64.png")).ok()?.to_rgba8();
        Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
    });
    let Some(image) = image else {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(5), BRAND);
        crate::icons::paint(ui.painter(), rect.shrink(rect.width() * 0.22), crate::icons::Icon::Logo, ACCENT_ON);
        return;
    };
    let id = egui::Id::unique("reissbrett_original_app_icon");
    let texture = ui.ctx().data(|data| data.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let texture = ui.ctx().load_texture("reissbrett-original-app-icon", image.clone(), egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

pub fn regular(size: f32) -> FontId {
    FontId::new(snap_size(size), FontFamily::Proportional)
}

pub fn c32(c: reissbrett_color::Color) -> Color32 {
    let [r, g, b, a] = c.to_rgba8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Stable id for the current document-to-screen colour conversion.
fn screen_conversion_id() -> egui::Id {
    egui::Id::unique("reissbrett_screen_conversion")
}

/// Remember the colour profile of the document on screen (once per frame): document colours drawn
/// by the UI ([`doc_c32`]) go from it to the screen's sRGB.
pub fn set_doc_profile(ctx: &Context, profile: reissbrett_color::ColorProfile) {
    let conv = profile.conversion_to(reissbrett_color::ColorProfile::Srgb);
    ctx.data_mut(|d| d.insert_temp(screen_conversion_id(), conv));
}

/// A document colour (a paint, swatch, background) for the screen: converted from the document's
/// colour profile to sRGB. UI chrome colours use [`c32`].
pub fn doc_c32(ctx: &Context, c: reissbrett_color::Color) -> Color32 {
    let conv = ctx.data(|d| d.get_temp::<reissbrett_color::ProfileConversion>(screen_conversion_id()));
    c32(conv.map_or(c, |k| k.apply(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_overlays_take_the_cyan_that_stands_out_on_the_page() {
        let ctx = Context::default();
        assert_eq!(canvas_accent(&ctx), ACCENT, "before any page shows");
        set_canvas_page(&ctx, Color32::from_rgb(0x1E, 0x1E, 0x1E));
        assert_eq!(canvas_accent(&ctx), BRAND, "the bright cyan on a dark page");
        set_canvas_page(&ctx, Color32::WHITE);
        assert_eq!(canvas_accent(&ctx), ACCENT, "the darker cyan on a light page");
        set_canvas_page(&ctx, Color32::from_rgb(0xF5, 0xF5, 0xF5));
        assert_eq!(canvas_accent(&ctx), ACCENT);
        // White text never sits on the bright cyan.
        assert_eq!(under_white(BRAND), ACCENT);
        assert_eq!(under_white(COMPONENT), COMPONENT);
    }

    /// `fill` (premultiplied, maybe translucent) painted over the opaque `bg`.
    fn over(fill: Color32, bg: Color32) -> Color32 {
        let k = 1.0 - f32::from(fill.a()) / 255.0;
        let mix = |f: u8, b: u8| (f32::from(f) + f32::from(b) * k).round().min(255.0) as u8;
        Color32::from_rgb(mix(fill.r(), bg.r()), mix(fill.g(), bg.g()), mix(fill.b(), bg.b()))
    }

    #[test]
    fn lettering_on_the_page_stays_readable_whichever_theme_and_page_colour() {
        let page = Color32::from_rgb(0x1E, 0x1E, 0x1E);
        for (themed, tokens) in [("light", Tokens::light()), ("dark", Tokens::dark())] {
            let ctx = Context::default();
            apply(&ctx, tokens);
            assert_eq!(on_canvas_page(&ctx, tokens.text_secondary, |t| t.text_secondary), tokens.text_secondary, "no page shown yet");
            for page in [page, Color32::WHITE] {
                set_canvas_page(&ctx, page);
                let ink = on_canvas_page(&ctx, tokens.text_secondary, |t| t.text_secondary);
                assert!(c(ink).contrast(c(page)) >= 4.5, "{themed} theme on page {page:?}: {ink:?}");
            }
        }
    }

    #[test]
    fn disabled_and_selected_text_stay_readable_in_both_themes() {
        for t in [Tokens::light(), Tokens::dark()] {
            let theme = if t.dark { "dark" } else { "light" };
            // Disabled text (a disabled button's label, placeholders) on panels, fields and
            // selected rows, still dimmer than secondary text.
            for bg in [t.panel, t.field, t.hover, t.selected_row, t.selected_row_child, t.component_row, t.component_row_child] {
                let ratio = c(t.text_tertiary).contrast(c(bg));
                assert!(ratio >= 3.0, "{theme}: dim text {:?} on {bg:?} is {ratio:.2}:1", t.text_tertiary);
                assert!(ratio < c(t.text_secondary).contrast(c(bg)), "{theme}: dim text reads dimmer than secondary text");
            }
            // Selected text (renaming a page or layer, any text box) on the selection highlight.
            let v = visuals(t);
            for bg in [t.panel, t.field] {
                let highlight = over(v.selection.bg_fill, bg);
                let ratio = c(v.selection.stroke.color).contrast(c(highlight));
                assert!(ratio >= 3.0, "{theme}: selected text on {highlight:?} is {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn red_lettering_reads_on_every_surface_in_both_themes() {
        for t in [Tokens::light(), Tokens::dark()] {
            let theme = if t.dark { "dark" } else { "light" };
            for bg in [t.panel, t.field, t.hover, t.canvas] {
                let ratio = c(t.danger_text).contrast(c(bg));
                assert!(ratio >= 4.5, "{theme}: red text on {bg:?} is {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn a_window_title_bar_takes_the_panel_colour_in_both_themes() {
        for t in [Tokens::light(), Tokens::dark()] {
            let open = visuals(t).widgets.open;
            assert_eq!(open.weak_bg_fill, t.panel, "title bar fill (dark: {})", t.dark);
        }
    }

    #[test]
    fn ui_font_draws_every_mac_shortcut_glyph() {
        reissbrett_text::scan_system_fonts();
        let lacking: String = KEY_SYMBOLS.chars().filter(|c| reissbrett_text::face_with_char(*c, &KEY_FAMILIES).is_none()).collect();
        if !lacking.is_empty() {
            eprintln!("no system face here draws {lacking}; skipping");
            return;
        }
        let ctx = Context::default();
        install_fonts(&ctx, true, 0);
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0))), ..Default::default() };
        ctx.run_ui(input, |_| {}).textures_delta.clear();
        ctx.fonts_mut(|f| {
            for c in KEY_SYMBOLS.chars() {
                for font in [regular(11.0), semibold(11.0)] {
                    assert!(f.has_glyphs(&font, &c.to_string()), "UI font draws {c:?}");
                }
            }
        });
    }

    #[test]
    fn ui_font_draws_thai_with_the_built_in_thai_face() {
        // The web build has no system fonts: Thai layer names, frame labels and field text are drawn
        // by craft-fonts' Noto Sans Thai, a built-in fallback, when the build embeds it.
        if !reissbrett_text::CRAFT_FONTS.iter().any(|f| f.family == "Noto Sans Thai") {
            eprintln!("built without craft-fonts' Noto Sans Thai; skipping");
            return;
        }
        let ctx = Context::default();
        install_fonts(&ctx, false, 0);
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0))), ..Default::default() };
        ctx.run_ui(input, |_| {}).textures_delta.clear();
        // "ภาษาไทย" (the Thai language) and "น้ำ" (water: a tone mark over SARA AM).
        let thai = "\u{0E20}\u{0E32}\u{0E29}\u{0E32}\u{0E44}\u{0E17}\u{0E22} \u{0E19}\u{0E49}\u{0E33}";
        ctx.fonts_mut(|f| {
            for font in [regular(11.0), semibold(11.0)] {
                assert!(f.has_glyphs(&font, thai), "UI font draws {thai:?}");
            }
        });
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    /// Whatever size a call site asks for lands on a step of the scale, never between two, and a
    /// larger ask never gives a smaller text.
    #[test]
    fn sizes_snap_to_the_scale_in_order() {
        const STEPS: [f32; 6] = [9.0, 11.0, 12.0, 13.0, 14.0, 16.0];
        let mut last = 0.0;
        for tenth in 80..=160 {
            let size = tenth as f32 / 10.0;
            let got = snap_size(size);
            assert!(STEPS.contains(&got), "{size} gave {got}");
            assert!(got >= last, "{size} gave {got}, smaller than the size below it");
            last = got;
        }
    }
}

#[cfg(test)]
mod corner_tests {
    use super::*;

    /// The corners of a panel that floats over the canvas show the canvas's image, not the page colour.
    #[test]
    fn corners_over_a_texture_are_painted_from_it() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 80.0));
        let texture = egui::TextureId::User(7);
        let mesh_texture = |behind| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| round_corners_over(ui.painter(), rect, 12.0, Color32::RED, behind, None));
            out.textures_delta.clear();
            out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Mesh(m) => Some(m.texture_id),
                _ => None,
            })
        };
        assert_eq!(mesh_texture(Some((texture, rect.expand(50.0)))), Some(texture));
        assert_ne!(mesh_texture(None), Some(texture));
    }

    /// A floating panel's shadow reaches into the corner shapes: they are darker with it than without,
    /// and darkest where the corner shape meets the rounded outline.
    #[test]
    fn corners_carry_the_shadow_of_the_panel() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 80.0));
        let tokens = Tokens::light();
        let corner_colours = |shadow: Option<&Tokens>| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| round_corners_over(ui.painter(), rect, 12.0, Color32::WHITE, None, shadow));
            out.textures_delta.clear();
            out.shapes
                .iter()
                .find_map(|c| match &c.shape {
                    egui::Shape::Mesh(m) => Some(m.vertices.iter().map(|v| (v.pos, v.color.r())).collect::<Vec<_>>()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let plain = corner_colours(None);
        let shaded = corner_colours(Some(&tokens));
        assert!(plain.iter().all(|(_, r)| *r == 255), "without a shadow the corners are the colour behind");
        assert!(shaded.iter().any(|(_, r)| *r < 255), "with one they are darkened");
        // Near the arc, below the panel's bottom corner, the shadow is stronger than at the corner point.
        let at = |x: f32, y: f32| shaded.iter().filter(|(p, _)| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01).map(|(_, r)| *r).min().unwrap();
        assert!(
            at(rect.max.x - 12.0 + 12.0 * std::f32::consts::FRAC_1_SQRT_2, rect.max.y - 12.0 + 12.0 * std::f32::consts::FRAC_1_SQRT_2)
                < at(rect.max.x, rect.max.y)
        );
    }
}
