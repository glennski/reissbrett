//! The materials the floating surfaces are made of, painted one way everywhere: glass over the
//! blurred canvas, and the same tint opaque where there is no blurred image to lie over (before
//! the first render, in pixel preview, on the home screen).
//!
//! Shadow and outline stay with the kind of surface (a panel floats, a dialog is a window); only
//! the fill is shared here.

use egui::{Color32, Context, CornerRadius, Rect, Shape};

use crate::theme::Tokens;

/// The toolbar's glass is a thinner tint than a panel's: it covers less of the canvas.
const TOOLBAR_GLASS: f32 = 0.85;

/// What a floating surface is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    /// The side panels and the dock.
    Panel,
    /// The bottom toolbar.
    Toolbar,
    /// Dialogs and popups: a denser tint, their text has to stay readable over anything.
    Dialog,
}

impl Material {
    fn tint(self, t: &Tokens) -> Color32 {
        match self {
            Material::Panel => t.glass_panel,
            Material::Toolbar => t.glass_panel.gamma_multiply(TOOLBAR_GLASS),
            Material::Dialog => t.glass_dialog,
        }
    }
}

/// The fill of a surface in `rect` with corners of `radius`, as one shape. The blurred image is
/// the one the canvas published this pass or the one before (`canvas::publish_frost`), so a
/// surface needs no access to the app and is never blurred twice.
pub(crate) fn fill(ctx: &Context, rect: Rect, radius: u8, material: Material) -> Shape {
    let tint = material.tint(&Tokens::get(ctx));
    let radius_px = CornerRadius::same(radius);
    match crate::canvas::published_frost_shape(ctx, rect, radius) {
        Some(frost) => Shape::Vec(vec![frost, Shape::rect_filled(rect, radius_px, tint)]),
        None => Shape::rect_filled(rect, radius_px, tint.to_opaque()),
    }
}
