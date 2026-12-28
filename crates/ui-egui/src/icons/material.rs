//! The interface's general icons are Material Symbols Rounded (Google, Apache-2.0; the files, the
//! licence and the upstream commit are in `assets/icons/material-symbols/`). An [`Icon`] listed
//! here is drawn from its symbol; every other icon (layout and design marks, layer kinds, the logo,
//! window buttons) stays drawn in code, which is also what shows should a symbol not rasterize.
//!
//! A symbol is one filled path on a 960-unit square. It is rasterized once per pixel size into a
//! white mask and tinted when painted, so it is sharp at any scale and takes its colour from the
//! theme like the drawn icons.

use egui::{Color32, ColorImage, Id, Mesh, Painter, Rect, Shape, TextureHandle, TextureOptions, emath::Rot2, pos2, vec2};
use kurbo::PathEl;

use super::Icon;

/// The side of a symbol's square in its own units; its viewBox is `0 -960 960 960`.
const UNITS: f64 = 960.0;
/// The largest mask made, in pixels: far beyond any icon of the interface.
const MAX_SIDE: f32 = 256.0;

macro_rules! symbols {
    ($($icon:ident => $name:literal,)*) => {
        /// The SVG of `icon`'s symbol, when it has one.
        fn source(icon: Icon) -> Option<&'static str> {
            match icon {
                $(Icon::$icon => Some(include_str!(concat!("../../../../assets/icons/material-symbols/rounded/", $name, ".svg"))),)*
                _ => None,
            }
        }

        /// The icons drawn from a symbol.
        #[cfg(test)]
        const MAPPED: &[Icon] = &[$(Icon::$icon,)*];
    };
}

symbols! {
    Move => "near_me",
    Frame => "frame_inspect",
    Rectangle => "rectangle",
    Line => "horizontal_rule",
    Arrow => "arrow_right_alt",
    Ellipse => "circle",
    Polygon => "change_history",
    Star => "star",
    Image => "image",
    Text => "text_fields",
    Prototype => "account_tree",
    Variables => "data_object",
    Hand => "pan_tool",
    Pen => "draw",
    Pencil => "edit",
    Comment => "chat_bubble",
    Actions => "bolt",
    Shapes => "category",
    Connector => "conversion_path",
    Stamp => "approval",
    Highlighter => "ink_highlighter",
    Marker => "ink_pen",
    Chevron => "keyboard_arrow_down",
    ChevronRight => "keyboard_arrow_right",
    ChevronLeft => "keyboard_arrow_left",
    ChevronUp => "keyboard_arrow_up",
    Plus => "add",
    Minus => "remove",
    Close => "close",
    Check => "check",
    Search => "search",
    Eye => "visibility",
    EyeOff => "visibility_off",
    Lock => "lock",
    Unlock => "lock_open",
    Menu => "menu",
    Home => "home",
    Bell => "notifications",
    Help => "help",
    Dots => "more_horiz",
    Panels => "view_sidebar",
    Sun => "light_mode",
    Moon => "dark_mode",
    Play => "play_arrow",
    Undo => "undo",
    Redo => "redo",
    Code => "code",
    Assets => "widgets",
    Layers => "layers",
    Library => "menu_book",
    Page => "description",
    ContextNote => "article",
    Adjust => "tune",
    ViewList => "view_list",
    ViewGrid => "grid_view",
    Online => "language",
    Branch => "account_tree",
    Templates => "dashboard",
    Link => "link",
    LayerFrame => "crop_free",
    LayerText => "title",
    LayerStack => "view_agenda",
    LayerRow => "view_column",
}

/// The symbol's alpha mask, `side` pixels square, white premultiplied.
fn raster(svg: &str, side: u32) -> Option<ColorImage> {
    let data = svg.split(" d=\"").nth(1)?.split('"').next()?;
    let path = kurbo::BezPath::from_svg(data).ok()?;
    let k = f64::from(side) / UNITS;
    let at = |p: kurbo::Point| ((p.x * k) as f32, ((p.y + UNITS) * k) as f32);
    let mut out = tiny_skia::PathBuilder::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                let (x, y) = at(p);
                out.move_to(x, y);
            }
            PathEl::LineTo(p) => {
                let (x, y) = at(p);
                out.line_to(x, y);
            }
            PathEl::QuadTo(c, p) => {
                let ((cx, cy), (x, y)) = (at(c), at(p));
                out.quad_to(cx, cy, x, y);
            }
            PathEl::CurveTo(a, b, p) => {
                let ((ax, ay), (bx, by), (x, y)) = (at(a), at(b), at(p));
                out.cubic_to(ax, ay, bx, by, x, y);
            }
            PathEl::ClosePath => out.close(),
        }
    }
    let mut map = tiny_skia::Pixmap::new(side, side)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::WHITE);
    paint.anti_alias = true;
    map.fill_path(&out.finish()?, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    Some(ColorImage::from_rgba_premultiplied([side as usize; 2], map.data()))
}

/// The mask of `icon`'s symbol, `side` pixels square.
#[cfg(test)]
pub(super) fn raster_icon(icon: Icon, side: u32) -> Option<ColorImage> {
    raster(source(icon)?, side)
}

/// Paint `icon`'s symbol centred in `rect`, in `color`, turned by `angle` radians (clockwise);
/// false when it has none.
pub(super) fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32, angle: f32) -> bool {
    let Some(svg) = source(icon) else { return false };
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let side = (rect.width().min(rect.height()) * ppp).round().clamp(1.0, MAX_SIDE);
    let key = Id::unique(("material-symbol", icon, side as u32));
    let texture = match ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        Some(t) => t,
        None => {
            let Some(mask) = raster(svg, side as u32) else { return false };
            let t = ctx.load_texture(format!("material-{icon:?}-{side}"), mask, TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(key, t.clone()));
            t
        }
    };
    // The mask's pixels on the screen's pixels, or it blurs.
    let snap = |v: f32| (v * ppp).round() / ppp;
    let half = side / ppp / 2.0;
    let quad = Rect::from_min_size(pos2(snap(rect.center().x - half), snap(rect.center().y - half)), vec2(side, side) / ppp);
    let mut mesh = Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(quad, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
    if angle != 0.0 {
        mesh.rotate(Rot2::from_angle(angle), quad.center());
    }
    painter.add(Shape::mesh(mesh));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mapped_symbol_rasterizes_at_the_interface_sizes() {
        for &icon in MAPPED {
            let svg = source(icon).expect("mapped");
            for side in [12, 16, 20, 24, 48] {
                let mask = raster(svg, side).unwrap_or_else(|| panic!("{icon:?} at {side}"));
                let covered = mask.pixels.iter().filter(|p| p.a() > 0).count();
                assert!(covered > side as usize / 2 && covered < mask.pixels.len(), "{icon:?} at {side}: {covered} pixels");
            }
        }
    }

    #[test]
    fn layout_marks_and_layer_kinds_stay_drawn() {
        for icon in [Icon::Section, Icon::Group, Icon::AlignLeft, Icon::Union, Icon::CornerRadius, Icon::AutoLayout, Icon::Component, Icon::Logo] {
            assert!(source(icon).is_none(), "{icon:?}");
        }
    }
}
