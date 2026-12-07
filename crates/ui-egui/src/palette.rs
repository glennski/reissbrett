//! The UI's colour palette: the Tailwind CSS `zinc` scale (the eleven whole steps, 50 to 950) and
//! the `cyan` scale with the steps between.
//!
//! The `zinc` steps are Tailwind CSS v4's published colours (`packages/tailwindcss/theme.css`),
//! given there in OKLCH and rounded here to sRGB; the `cyan` whole steps (50, 100, 200 … 900, 950)
//! are Tailwind CSS v3.4's published sRGB values (`src/public/colors.js` at tag v3.4.17). Both MIT
//! licence, Copyright (c) Tailwind Labs, Inc.; see `ATTRIBUTION.md` and `NOTICE`. The cyan steps
//! ending in 25 or 75 (150, 250 … 850, 925, and 75) are the midpoint of the two neighbouring
//! whole steps (and 675 that of 650 and 700), mixed in OKLab (the perceptual space of
//! `reissbrett_color::Oklch`) and rounded to sRGB; the tests below recompute them. The neutral
//! scale has no steps between: a colour that is not one of its eleven steps is a new role to name,
//! not a new grey. Every colour of [`crate::theme::Tokens`] that is not a status or component hue
//! is one of these names.

use egui::Color32;

/// Tailwind `zinc`, light to dark: the neutral scale of the whole interface.
pub const ZINC_50: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
pub const ZINC_100: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf5);
pub const ZINC_200: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe7);
pub const ZINC_300: Color32 = Color32::from_rgb(0xd4, 0xd4, 0xd8);
pub const ZINC_400: Color32 = Color32::from_rgb(0x9f, 0x9f, 0xa9);
pub const ZINC_500: Color32 = Color32::from_rgb(0x71, 0x71, 0x7b);
pub const ZINC_600: Color32 = Color32::from_rgb(0x52, 0x52, 0x5c);
pub const ZINC_700: Color32 = Color32::from_rgb(0x3f, 0x3f, 0x46);
pub const ZINC_800: Color32 = Color32::from_rgb(0x27, 0x27, 0x2a);
pub const ZINC_900: Color32 = Color32::from_rgb(0x18, 0x18, 0x1b);
pub const ZINC_950: Color32 = Color32::from_rgb(0x09, 0x09, 0x0b);

/// Tailwind `cyan`, light to dark: Reißbrett's signature colour.
pub const CYAN_50: Color32 = Color32::from_rgb(0xec, 0xfe, 0xff);
pub const CYAN_75: Color32 = Color32::from_rgb(0xde, 0xfc, 0xff); // OKLab midpoint of its neighbours
pub const CYAN_100: Color32 = Color32::from_rgb(0xcf, 0xfa, 0xfe);
pub const CYAN_150: Color32 = Color32::from_rgb(0xbb, 0xf7, 0xfd); // OKLab midpoint of its neighbours
pub const CYAN_200: Color32 = Color32::from_rgb(0xa5, 0xf3, 0xfc);
pub const CYAN_250: Color32 = Color32::from_rgb(0x89, 0xee, 0xfb); // OKLab midpoint of its neighbours
pub const CYAN_300: Color32 = Color32::from_rgb(0x67, 0xe8, 0xf9);
pub const CYAN_350: Color32 = Color32::from_rgb(0x4b, 0xde, 0xf4); // OKLab midpoint of its neighbours
pub const CYAN_400: Color32 = Color32::from_rgb(0x22, 0xd3, 0xee);
pub const CYAN_450: Color32 = Color32::from_rgb(0x16, 0xc4, 0xe1); // OKLab midpoint of its neighbours
pub const CYAN_500: Color32 = Color32::from_rgb(0x06, 0xb6, 0xd4);
pub const CYAN_550: Color32 = Color32::from_rgb(0x07, 0xa3, 0xc3); // OKLab midpoint of its neighbours
pub const CYAN_600: Color32 = Color32::from_rgb(0x08, 0x91, 0xb2);
pub const CYAN_650: Color32 = Color32::from_rgb(0x0c, 0x82, 0xa1); // OKLab midpoint of its neighbours
/// The OKLab midpoint of 650 and 700: the one colour that reads at 4.5:1 under white text and at
/// 3:1 on the dark theme's panels ([`crate::theme::ACCENT`]); neither neighbour does both.
pub const CYAN_675: Color32 = Color32::from_rgb(0x0d, 0x7b, 0x98);
pub const CYAN_700: Color32 = Color32::from_rgb(0x0e, 0x74, 0x90);
pub const CYAN_750: Color32 = Color32::from_rgb(0x12, 0x69, 0x82); // OKLab midpoint of its neighbours
pub const CYAN_800: Color32 = Color32::from_rgb(0x15, 0x5e, 0x75);
pub const CYAN_850: Color32 = Color32::from_rgb(0x16, 0x56, 0x6c); // OKLab midpoint of its neighbours
pub const CYAN_900: Color32 = Color32::from_rgb(0x16, 0x4e, 0x63);
pub const CYAN_925: Color32 = Color32::from_rgb(0x0f, 0x40, 0x53); // OKLab midpoint of its neighbours
pub const CYAN_950: Color32 = Color32::from_rgb(0x08, 0x33, 0x44);

#[cfg(test)]
mod tests {
    use super::*;
    use reissbrett_color::{Color, Oklch, oklab_cones, srgb_from_oklab_cones};

    macro_rules! scale {
        ($($step:literal => $c:ident),* $(,)?) => {
            [$(($step, $c)),*]
        };
    }

    /// The neutral scale, light to dark, as (Tailwind step, colour).
    fn zinc() -> [(u16, Color32); 11] {
        scale![50 => ZINC_50, 100 => ZINC_100, 200 => ZINC_200, 300 => ZINC_300, 400 => ZINC_400, 500 => ZINC_500, 600 => ZINC_600,
            700 => ZINC_700, 800 => ZINC_800, 900 => ZINC_900, 950 => ZINC_950]
    }

    /// Every step of the cyan scale in order, light to dark, as (Tailwind step, colour); the odd
    /// entries lie between two whole steps.
    fn cyan() -> [(u16, Color32); 21] {
        scale![50 => CYAN_50, 75 => CYAN_75, 100 => CYAN_100, 150 => CYAN_150, 200 => CYAN_200, 250 => CYAN_250, 300 => CYAN_300,
            350 => CYAN_350, 400 => CYAN_400, 450 => CYAN_450, 500 => CYAN_500, 550 => CYAN_550, 600 => CYAN_600, 650 => CYAN_650,
            700 => CYAN_700, 750 => CYAN_750, 800 => CYAN_800, 850 => CYAN_850, 900 => CYAN_900, 925 => CYAN_925, 950 => CYAN_950]
    }

    fn color(x: Color32) -> Color {
        Color::new(f32::from(x.r()) / 255.0, f32::from(x.g()) / 255.0, f32::from(x.b()) / 255.0, 1.0)
    }

    fn lightness(x: Color32) -> f32 {
        Oklch::from_color(color(x)).l
    }

    #[test]
    fn each_scale_darkens_step_by_step() {
        for (name, steps) in [("zinc", zinc().to_vec()), ("cyan", cyan().to_vec())] {
            for pair in steps.windows(2) {
                assert!(pair[0].0 < pair[1].0, "{name}: steps in order");
                assert!(lightness(pair[0].1) > lightness(pair[1].1), "{name} {} is lighter than {}", pair[0].0, pair[1].0);
            }
        }
    }

    /// The sRGB channels (0 to 255) of the OKLab midpoint of `lo` and `hi`.
    fn midpoint(lo: Color32, hi: Color32) -> [f32; 3] {
        let cones = |c: Color32| oklab_cones([c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0));
        let (a, b) = (cones(lo), cones(hi));
        srgb_from_oklab_cones(std::array::from_fn(|k| (a[k] + b[k]) / 2.0)).map(|v| (v * 255.0).round())
    }

    #[test]
    fn the_cyan_steps_between_are_the_oklab_midpoint_of_their_neighbours() {
        let steps = cyan();
        for i in (1..steps.len()).step_by(2) {
            let ((step, c), lo, hi) = (steps[i], steps[i - 1].1, steps[i + 1].1);
            for (got, want) in [c.r(), c.g(), c.b()].into_iter().zip(midpoint(lo, hi)) {
                assert!((f32::from(got) - want).abs() <= 1.0, "cyan {step}: {c:?} is not the OKLab midpoint of {lo:?} and {hi:?}");
            }
            assert!(lightness(lo) > lightness(c) && lightness(c) > lightness(hi), "cyan {step} lies between its neighbours");
        }
    }

    #[test]
    fn cyan_675_is_the_oklab_midpoint_of_650_and_700() {
        for (got, want) in [CYAN_675.r(), CYAN_675.g(), CYAN_675.b()].into_iter().zip(midpoint(CYAN_650, CYAN_700)) {
            assert!((f32::from(got) - want).abs() <= 1.0, "{CYAN_675:?} is not the OKLab midpoint of {CYAN_650:?} and {CYAN_700:?}");
        }
        assert!(lightness(CYAN_650) > lightness(CYAN_675) && lightness(CYAN_675) > lightness(CYAN_700));
    }
}
