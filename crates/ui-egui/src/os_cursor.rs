//! The pointer's look: the cursor set in `assets/cursor/*.svg` (white edge, black body) as real
//! operating-system cursors, in place of the system's own. egui asks for an icon (`CursorIcon`) as
//! it always did; once a frame this module turns that icon into a bitmap cursor (`Context::
//! set_cursor_image`). The icon stays as the fallback: where the integration takes no bitmap (the
//! browser, which takes the same bitmap as a CSS cursor, see [`css`]) or an icon has no drawing here, the system's cursor shows. Cursors drawn by the canvas
//! itself (`canvas/cursors.rs`: pen, eyedropper, rotate...) ask for no icon and are not touched.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use egui::{CursorIcon, CustomCursorImage};

/// The side of a cursor in pixels: an operating system takes the bitmap as it is. 29 is a tenth
/// less than 32, the size of the systems' own large cursors.
pub const SIZE: u16 = 29;

/// The drawings run 256 units on a side.
const VIEW: f64 = 256.0;

macro_rules! svg {
    ($name:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/cursor/", $name, ".svg"))
    };
}

/// An icon's drawing and its hot spot (the point that clicks), in drawing units.
struct Look {
    svg: &'static str,
    hot: (f64, f64),
}

const C: (f64, f64) = (VIEW / 2.0, VIEW / 2.0);

/// The drawing for `icon`; none for the icons the set has nothing for (and for `None`).
fn look(icon: CursorIcon) -> Option<Look> {
    let (svg, hot) = match icon {
        CursorIcon::Default => (svg!("default"), (54.0, 40.0)),
        CursorIcon::ContextMenu => (svg!("context-menu"), (54.0, 40.0)),
        CursorIcon::Help => (svg!("help"), (54.0, 40.0)),
        CursorIcon::PointingHand => (svg!("pointer"), (118.0, 40.0)),
        CursorIcon::Progress => (svg!("progress"), (54.0, 40.0)),
        CursorIcon::Wait => (svg!("wait"), C),
        CursorIcon::Cell => (svg!("cell"), C),
        CursorIcon::Crosshair => (svg!("crosshair"), C),
        CursorIcon::Text => (svg!("text"), C),
        CursorIcon::VerticalText => (svg!("vertical-text"), C),
        CursorIcon::Alias => (svg!("alias"), (54.0, 40.0)),
        CursorIcon::Copy => (svg!("copy"), (54.0, 40.0)),
        CursorIcon::Move => (svg!("move"), C),
        CursorIcon::NoDrop => (svg!("no-drop"), (54.0, 40.0)),
        CursorIcon::NotAllowed => (svg!("not-allowed"), C),
        CursorIcon::Grab => (svg!("grab"), C),
        CursorIcon::Grabbing => (svg!("grabbing"), C),
        CursorIcon::AllScroll => (svg!("all-scroll"), C),
        CursorIcon::ResizeHorizontal => (svg!("ew-resize"), C),
        CursorIcon::ResizeVertical => (svg!("ns-resize"), C),
        CursorIcon::ResizeNeSw => (svg!("nesw-resize"), C),
        CursorIcon::ResizeNwSe => (svg!("nwse-resize"), C),
        CursorIcon::ResizeColumn => (svg!("col-resize"), C),
        CursorIcon::ResizeRow => (svg!("row-resize"), C),
        CursorIcon::ResizeEast => (svg!("e-resize"), C),
        CursorIcon::ResizeNorth => (svg!("n-resize"), C),
        CursorIcon::ResizeNorthEast => (svg!("ne-resize"), C),
        CursorIcon::ResizeNorthWest => (svg!("nw-resize"), C),
        CursorIcon::ResizeSouth => (svg!("s-resize"), C),
        CursorIcon::ResizeSouthEast => (svg!("se-resize"), C),
        CursorIcon::ResizeSouthWest => (svg!("sw-resize"), C),
        CursorIcon::ResizeWest => (svg!("w-resize"), C),
        CursorIcon::ZoomIn => (svg!("zoom-in"), (104.0, 104.0)),
        CursorIcon::ZoomOut => (svg!("zoom-out"), (104.0, 104.0)),
        CursorIcon::None => return None,
    };
    Some(Look { svg, hot })
}

/// The drawing as an image of [`SIZE`] pixels a side (straight, not premultiplied, RGBA).
fn draw(look: &Look) -> Option<CustomCursorImage> {
    let mut doc = reissbrett_doc::Document::new("cursor");
    let page = doc.first_page()?;
    let frame = reissbrett_svg::import_svg(&mut doc, look.svg.as_bytes(), page, 0.0, 0.0, "cursor").ok()?;
    let scale = f64::from(SIZE) / VIEW;
    let pix = reissbrett_render::render_area(&doc, &[frame], reissbrett_geom::Rect::new(0.0, 0.0, VIEW, VIEW), scale)?;
    let side = usize::from(SIZE);
    if pix.width() as usize != side || pix.height() as usize != side {
        return None;
    }
    let rgba: Vec<u8> = pix
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let hot = |v: f64| (v * scale).round().clamp(0.0, f64::from(SIZE - 1)) as u16;
    Some(CustomCursorImage { rgba: Arc::from(rgba), size: [SIZE, SIZE], hotspot: [hot(look.hot.0), hot(look.hot.1)] })
}

/// The bitmap cursor for `icon`, drawn once and kept (the same `Arc`, so the window system
/// does not upload it again every frame).
pub fn image(icon: CursorIcon) -> Option<CustomCursorImage> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<CustomCursorImage>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    cache.entry(format!("{icon:?}")).or_insert_with(|| look(icon).and_then(|l| draw(&l))).clone()
}

/// The CSS `cursor` value for `icon` in a browser: the bitmap as a data URL with its hot spot, and
/// the browser's own cursor as the fallback. A browser takes a bitmap cursor only from the page,
/// so the web shell sets it on its canvas after each frame (eframe sets a named cursor first).
pub fn css(icon: CursorIcon) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    cache
        .entry(format!("{icon:?}"))
        .or_insert_with(|| {
            use base64::Engine as _;
            use image::ImageEncoder as _;
            let img = image(icon)?;
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&img.rgba, u32::from(img.size[0]), u32::from(img.size[1]), image::ExtendedColorType::Rgba8)
                .ok()?;
            let data = base64::engine::general_purpose::STANDARD.encode(png);
            Some(format!("url(data:image/png;base64,{data}) {} {}, auto", img.hotspot[0], img.hotspot[1]))
        })
        .clone()
}

/// Once a frame, after the UI has asked for its icon: show it as the bitmap.
fn apply(ui: &mut egui::Ui) {
    let ctx = ui.ctx();
    let icon = ctx.output(|o| o.cursor_icon);
    ctx.set_cursor_image(image(icon));
}

/// Make every pass of `ctx` end with [`apply`] (once: each call adds another callback).
pub fn install(ctx: &egui::Context) {
    let id = egui::Id::unique("os_cursor_installed");
    if ctx.data(|d| d.get_temp::<bool>(id)).is_none() {
        ctx.data_mut(|d| d.insert_temp(id, true));
        ctx.on_end_pass("os_cursor", Arc::new(apply));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon the set draws becomes a bitmap with something in it, and its hot spot is inside.
    #[test]
    fn every_drawing_renders_and_keeps_its_hot_spot_inside() {
        for icon in [
            CursorIcon::Default,
            CursorIcon::PointingHand,
            CursorIcon::Text,
            CursorIcon::ResizeNwSe,
            CursorIcon::Grab,
            CursorIcon::NotAllowed,
            CursorIcon::ZoomIn,
            CursorIcon::Help,
            CursorIcon::Wait,
        ] {
            let img = image(icon).unwrap_or_else(|| panic!("{icon:?} has no bitmap"));
            assert_eq!(img.rgba.len(), usize::from(SIZE) * usize::from(SIZE) * 4);
            assert!(img.rgba.chunks(4).any(|p| p[3] > 0), "{icon:?} is empty");
            assert!(img.hotspot[0] < SIZE && img.hotspot[1] < SIZE);
        }
        assert!(image(CursorIcon::None).is_none(), "a hidden cursor stays hidden");
        assert!(css(CursorIcon::None).is_none());
        let css = css(CursorIcon::Default).unwrap();
        assert!(css.starts_with("url(data:image/png;base64,") && css.ends_with(", auto"), "a data URL, then the fallback");
    }

    /// The same icon is the same bitmap: the window system need not load it again.
    #[test]
    fn a_cursor_is_drawn_once() {
        let (a, b) = (image(CursorIcon::Default).unwrap(), image(CursorIcon::Default).unwrap());
        assert!(Arc::ptr_eq(&a.rgba, &b.rgba));
    }

    /// A pass that asked for an icon ends with its bitmap, and one that hid the cursor with none.
    #[test]
    fn a_pass_ends_with_the_bitmap_of_the_icon_it_asked_for() {
        let ctx = egui::Context::default();
        let mut pass = |icon: CursorIcon| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                install(ui.ctx());
                ui.ctx().set_cursor_icon(icon);
            });
            out.textures_delta.clear();
            out
        };
        assert!(pass(CursorIcon::ResizeHorizontal).platform_output.cursor_image.is_some());
        assert!(pass(CursorIcon::ResizeHorizontal).platform_output.cursor_image.is_some(), "again, installed once");
        assert!(pass(CursorIcon::None).platform_output.cursor_image.is_none());
    }
}
