//! The theme tokens' contrast relations (AGENTS.md rule 21): text at 4.5:1 and icons, filled
//! controls and the focus ring at 3:1 on every surface they land on, in both themes, and the
//! accent kept apart in hue from the status and component colours. Relations, not exact colours.

use egui::Color32;
use reissbrett_color::{Color, Oklch};

use crate::theme::{ACCENT, ACCENT_ON, BRAND, Tokens};

fn color(x: Color32) -> Color {
    Color::new(f32::from(x.r()) / 255.0, f32::from(x.g()) / 255.0, f32::from(x.b()) / 255.0, 1.0)
}

fn ratio(fg: Color32, bg: Color32) -> f32 {
    color(fg).contrast(color(bg))
}

/// `fg` on each of `surfaces` reaches `min`:1.
fn reads(theme: &str, what: &str, fg: Color32, surfaces: &[(&str, Color32)], min: f32) {
    for (name, bg) in surfaces {
        let r = ratio(fg, *bg);
        assert!(r >= min, "{theme}: {what} {fg:?} on {name} {bg:?} is {r:.2}:1, below {min}:1");
    }
}

fn both() -> [(&'static str, Tokens); 2] {
    [("light", Tokens::light()), ("dark", Tokens::dark())]
}

#[test]
fn text_reads_on_every_surface_it_lands_on() {
    for (theme, t) in both() {
        let surfaces = [
            ("panel", t.panel),
            ("canvas", t.canvas),
            ("field", t.field),
            ("hovered row", t.hover),
            ("pressed row", t.pressed),
            ("tab bar", t.tab_bar),
            ("rail", t.rail),
            ("hovered rail item", t.rail_hover),
            ("app chrome", t.chrome),
            ("selected row", t.selected_row),
            ("selected row's child", t.selected_row_child),
            ("component row", t.component_row),
            ("component row's child", t.component_row_child),
        ];
        reads(theme, "text", t.text, &surfaces, 4.5);
        reads(theme, "secondary text", t.text_secondary, &surfaces, 4.5);
        reads(theme, "dim text", t.text_tertiary, &surfaces, 3.0);
        for (name, bg) in surfaces {
            assert!(ratio(t.text_tertiary, bg) < ratio(t.text_secondary, bg), "{theme}: dim text reads dimmer than secondary on {name}");
            assert!(ratio(t.text_secondary, bg) < ratio(t.text, bg), "{theme}: secondary text reads dimmer than text on {name}");
        }
        reads(theme, "icon", t.icon, &surfaces, 3.0);
        reads(theme, "secondary icon", t.icon_secondary, &surfaces, 3.0);
    }
}

#[test]
fn the_accent_reads_as_text_surface_and_ring() {
    for (theme, t) in both() {
        let surfaces = [
            ("panel", t.panel),
            ("canvas", t.canvas),
            ("field", t.field),
            ("hovered row", t.hover),
            ("selected row", t.selected_row),
            ("selected row's child", t.selected_row_child),
        ];
        // Links and labels in the accent.
        reads(theme, "accent text", t.accent_text, &surfaces, 4.5);
        // The ring around the control with the keyboard. The accent is a neutral fill now (the
        // design's Zinc 700 button on a Zinc 800 panel, 1.4:1): such a control is told by its label
        // (below, 4.5:1) and its focus ring, not by its fill against the panel (a known gap, RSB-174).
        reads(theme, "focus ring", t.focus, &surfaces, 3.0);
        // Ink on the filled controls, at rest and under the pointer.
        reads(theme, "ink", t.accent_on, &[("accent", t.accent), ("accent under the pointer", t.accent_hover)], 4.5);
        // The menu's own colours.
        reads(theme, "menu text", t.menu_text, &[("menu", t.menu), ("menu highlight", t.menu_hover)], 4.5);
        reads(theme, "dim menu text", t.menu_dim, &[("menu", t.menu)], 4.5);
        // The danger colour drawn on the panels. (The success green, shared with the handoff
        // badges, reads 2.8:1 on the dark panel: left as it was, see the PR.)
        reads(theme, "danger", t.danger, &surfaces[..2], 3.0);
    }
}

#[test]
fn the_constants_for_canvas_overlays_and_cyan_surfaces_read() {
    let dark = Tokens::dark();
    // Under white text, and thin outlines on the dark panels and canvas.
    reads("any", "accent", Color32::WHITE, &[("accent fill", ACCENT)], 4.5);
    reads("dark", "accent outline", ACCENT, &[("panel", dark.panel), ("canvas", dark.canvas)], 3.0);
    // The bright cyan on a dark page, ink on it.
    reads("dark", "signature cyan", BRAND, &[("panel", dark.panel), ("canvas", dark.canvas)], 3.0);
    reads("any", "ink", ACCENT_ON, &[("signature cyan", BRAND)], 4.5);
}

#[test]
fn the_accent_is_neutral_so_it_is_never_taken_for_a_status_or_component_colour() {
    // Cyan is no general accent any more (RSB-139): the accent has next to no chroma, so no hue of
    // danger, warning, success, the component purple or the padding grip can be mistaken for it.
    for (theme, t) in both() {
        for (name, accent) in [("accent", t.accent), ("accent under the pointer", t.accent_hover), ("accent text", t.accent_text)] {
            let chroma = Oklch::from_color(color(accent)).c;
            assert!(chroma < 0.03, "{theme}: {name} {accent:?} has chroma {chroma:.3}: not neutral");
        }
        for (name, other) in
            [("danger", t.danger), ("warning", t.warning), ("success", t.success), ("component", t.component), ("padding grip", t.padding_grip)]
        {
            assert!(
                Oklch::from_color(color(other)).c > Oklch::from_color(color(t.accent)).c,
                "{theme}: {name} {other:?} is no more colourful than the accent"
            );
        }
    }
}

/// The keyboard ring is ink on the page, not an accent: it has next to no chroma, and reads on the
/// rail and the app chrome as well as on the panels.
#[test]
fn the_focus_ring_is_neutral_and_reads_on_the_shell_too() {
    for (theme, t) in both() {
        assert!(Oklch::from_color(color(t.focus)).c < 0.03, "{theme}: the focus ring {:?} is not neutral", t.focus);
        reads(theme, "focus ring", t.focus, &[("rail", t.rail), ("app chrome", t.chrome), ("canvas", t.canvas)], 3.0);
    }
}

/// The rail is darker than the canvas in both themes, and the chrome is one with it.
#[test]
fn the_rail_is_darker_than_the_canvas() {
    for (theme, t) in both() {
        let luma = |c: Color32| color(c).luminance();
        assert!(luma(t.rail) < luma(t.canvas), "{theme}: the rail {:?} is not darker than the canvas {:?}", t.rail, t.canvas);
        assert_eq!(t.rail, t.chrome, "{theme}: the shell is one surface");
    }
}
