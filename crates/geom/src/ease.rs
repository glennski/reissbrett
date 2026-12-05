//! Easing curves for animation: the timing function that turns the linear progress `0..=1` between
//! two keyframes into the eased progress the value is mixed with, plus the plain interpolation
//! helpers a track uses.
//!
//! All functions are pure and total: a NaN or out-of-range progress is clamped, a curve with
//! out-of-range control points is clamped to what a timing function may be (`x1` and `x2` in
//! `0..=1`, so the curve is a function of time), and `apply(0)` is 0 and `apply(1)` is 1 for every
//! curve, so a segment always starts on its first keyframe's value and ends on the next one's.

use serde::{Deserialize, Serialize};

/// Most steps a [`Easing::Step`] may have.
pub const MAX_EASING_STEPS: u32 = 1024;

/// How the progress between two keyframes is shaped. The curve belongs to the keyframe the segment
/// starts at (CSS `animation-timing-function` on a keyframe).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Easing {
    /// Constant speed.
    #[default]
    Linear,
    /// Starts slowly (`cubic-bezier(0.42, 0, 1, 1)`).
    EaseIn,
    /// Ends slowly (`cubic-bezier(0, 0, 0.58, 1)`).
    EaseOut,
    /// Starts and ends slowly (`cubic-bezier(0.42, 0, 0.58, 1)`).
    EaseInOut,
    /// A cubic Bézier through `(0,0)` and `(1,1)` with the control points `(x1,y1)` and `(x2,y2)`;
    /// `y` may leave `0..=1` (overshoot).
    CubicBezier { x1: f64, y1: f64, x2: f64, y2: f64 },
    /// `steps` equal jumps: at the end of each interval, or (`jump_start`) at its start.
    #[serde(rename_all = "camelCase")]
    Step {
        steps: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        jump_start: bool,
    },
}

impl Easing {
    /// The curves with a name of their own, as [`name`](Self::name) and [`parse`](Self::parse) spell them.
    pub const NAMES: [&'static str; 4] = ["linear", "ease-in", "ease-out", "ease-in-out"];

    /// This curve with its numbers made valid: Bézier `x1`/`x2` in `0..=1`, every number finite
    /// (NaN reads as 0), `steps` in `1..=`[`MAX_EASING_STEPS`].
    pub fn sanitized(self) -> Easing {
        let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
        match self {
            Easing::CubicBezier { x1, y1, x2, y2 } => Easing::CubicBezier {
                x1: fin(x1).clamp(0.0, 1.0),
                y1: fin(y1).clamp(-10.0, 10.0),
                x2: fin(x2).clamp(0.0, 1.0),
                y2: fin(y2).clamp(-10.0, 10.0),
            },
            Easing::Step { steps, jump_start } => Easing::Step { steps: steps.clamp(1, MAX_EASING_STEPS), jump_start },
            other => other,
        }
    }

    /// Whether the numbers of this curve are already valid (`self == self.sanitized()`).
    pub fn is_valid(self) -> bool {
        self == self.sanitized()
    }

    /// The eased progress for the linear progress `t`. `t` is clamped to `0..=1`; the result is 0
    /// at 0 and 1 at 1 for every curve.
    pub fn apply(self, t: f64) -> f64 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        match self.sanitized() {
            Easing::Linear => t,
            Easing::EaseIn => bezier(0.42, 0.0, 1.0, 1.0, t),
            Easing::EaseOut => bezier(0.0, 0.0, 0.58, 1.0, t),
            Easing::EaseInOut => bezier(0.42, 0.0, 0.58, 1.0, t),
            Easing::CubicBezier { x1, y1, x2, y2 } => bezier(x1, y1, x2, y2, t),
            Easing::Step { steps, jump_start } => {
                let n = f64::from(steps);
                if jump_start { (t * n).ceil() / n } else { (t * n).floor() / n }
            }
        }
    }

    /// The curve as text: `linear`, `ease-in`, `ease-out`, `ease-in-out`, `cubic-bezier(x1, y1, x2, y2)`
    /// or `steps(n, end)` / `steps(n, start)`.
    pub fn name(self) -> String {
        match self {
            Easing::Linear => "linear".into(),
            Easing::EaseIn => "ease-in".into(),
            Easing::EaseOut => "ease-out".into(),
            Easing::EaseInOut => "ease-in-out".into(),
            Easing::CubicBezier { x1, y1, x2, y2 } => format!("cubic-bezier({x1}, {y1}, {x2}, {y2})"),
            Easing::Step { steps, jump_start } => format!("steps({steps}, {})", if jump_start { "start" } else { "end" }),
        }
    }

    /// Read a curve from the text [`name`](Self::name) writes (any case; `steps(n)` means `end`).
    /// `None` for anything else, or for numbers a curve may not have.
    pub fn parse(text: &str) -> Option<Easing> {
        let t = text.trim().to_ascii_lowercase();
        let fixed = match t.as_str() {
            "linear" => Some(Easing::Linear),
            "ease-in" | "easein" => Some(Easing::EaseIn),
            "ease-out" | "easeout" => Some(Easing::EaseOut),
            "ease-in-out" | "easeinout" => Some(Easing::EaseInOut),
            _ => None,
        };
        if fixed.is_some() {
            return fixed;
        }
        let args = |head: &str| -> Option<Vec<String>> {
            let inner = t.strip_prefix(head)?.trim_start().strip_prefix('(')?.strip_suffix(')')?;
            Some(inner.split(',').map(|a| a.trim().to_string()).collect())
        };
        if let Some(a) = args("cubic-bezier") {
            let n: Vec<f64> = a.iter().map(|x| x.parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Option<_>>()?;
            let [x1, y1, x2, y2] = n[..] else { return None };
            let e = Easing::CubicBezier { x1, y1, x2, y2 };
            return e.is_valid().then_some(e);
        }
        if let Some(a) = args("steps") {
            let steps = a.first()?.parse::<u32>().ok().filter(|n| (1..=MAX_EASING_STEPS).contains(n))?;
            let jump_start = match a.get(1).map(String::as_str) {
                None | Some("end") => false,
                Some("start") => true,
                Some(_) => return None,
            };
            return (a.len() <= 2).then_some(Easing::Step { steps, jump_start });
        }
        None
    }
}

/// `x` (or `y`) of the Bézier with end points 0 and 1 and control values `a`, `b`, at parameter `s`.
fn cubic(a: f64, b: f64, s: f64) -> f64 {
    let u = 1.0 - s;
    3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
}

/// The derivative of [`cubic`] by `s`.
fn cubic_slope(a: f64, b: f64, s: f64) -> f64 {
    let u = 1.0 - s;
    3.0 * u * u * a + 6.0 * u * s * (b - a) + 3.0 * s * s * (1.0 - b)
}

/// `y` of the curve at the time `t` in `(0,1)`: solve `x(s) = t` for the curve parameter (Newton's
/// method, then bisection where the slope is too flat), then read `y(s)`.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let mut s = t;
    for _ in 0..8 {
        let err = cubic(x1, x2, s) - t;
        if err.abs() < 1e-10 {
            return cubic(y1, y2, s);
        }
        let d = cubic_slope(x1, x2, s);
        if d.abs() < 1e-7 {
            break;
        }
        s = (s - err / d).clamp(0.0, 1.0);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    s = t;
    for _ in 0..60 {
        let x = cubic(x1, x2, s);
        if (x - t).abs() < 1e-10 {
            break;
        }
        if x < t {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    cubic(y1, y2, s)
}

/// `a` at `t = 0`, `b` at `t = 1`, in between along the straight line (not clamped, so an eased
/// overshoot goes past `b`). Exact at both ends.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// Like [`lerp`] for angles in degrees, turning the short way round (`350` to `10` passes `0`).
pub fn lerp_angle(a: f64, b: f64, t: f64) -> f64 {
    let mut d = (b - a).rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    a + d * t
}
