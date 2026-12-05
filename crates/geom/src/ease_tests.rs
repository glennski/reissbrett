use super::ease::{Easing, MAX_EASING_STEPS, lerp, lerp_angle};

fn curves() -> Vec<Easing> {
    vec![
        Easing::Linear,
        Easing::EaseIn,
        Easing::EaseOut,
        Easing::EaseInOut,
        Easing::CubicBezier { x1: 0.2, y1: 0.8, x2: 0.7, y2: 0.1 },
        Easing::CubicBezier { x1: 0.3, y1: -0.5, x2: 0.6, y2: 1.5 },
        Easing::Step { steps: 4, jump_start: false },
        Easing::Step { steps: 3, jump_start: true },
    ]
}

#[test]
fn every_curve_starts_at_zero_and_ends_at_one() {
    for e in curves() {
        assert_eq!(e.apply(0.0), 0.0, "{}", e.name());
        assert_eq!(e.apply(1.0), 1.0, "{}", e.name());
        // Out of range and NaN progress stay inside the segment.
        assert_eq!(e.apply(-3.0), 0.0, "{}", e.name());
        assert_eq!(e.apply(7.0), 1.0, "{}", e.name());
        assert_eq!(e.apply(f64::NAN), 0.0, "{}", e.name());
    }
}

#[test]
fn curves_with_control_points_in_range_never_go_backwards() {
    let monotone = [
        Easing::Linear,
        Easing::EaseIn,
        Easing::EaseOut,
        Easing::EaseInOut,
        Easing::CubicBezier { x1: 0.1, y1: 0.0, x2: 0.9, y2: 1.0 },
        Easing::Step { steps: 5, jump_start: false },
        Easing::Step { steps: 5, jump_start: true },
    ];
    for e in monotone {
        let mut last = 0.0;
        for i in 0..=200 {
            let v = e.apply(f64::from(i) / 200.0);
            assert!(v >= last - 1e-9, "{} went back at {i}: {v} < {last}", e.name());
            assert!((-1e-9..=1.0 + 1e-9).contains(&v), "{} left 0..=1 at {i}: {v}", e.name());
            last = v;
        }
    }
}

#[test]
fn ease_in_is_behind_and_ease_out_ahead_of_linear_in_the_middle() {
    assert!(Easing::EaseIn.apply(0.3) < 0.3);
    assert!(Easing::EaseOut.apply(0.3) > 0.3);
    let (a, b) = (Easing::EaseInOut.apply(0.2), Easing::EaseInOut.apply(0.8));
    assert!(a < 0.2 && b > 0.8, "ease-in-out is slow at both ends");
    // A curve with the identity's control points is the identity.
    let diag = Easing::CubicBezier { x1: 0.25, y1: 0.25, x2: 0.75, y2: 0.75 };
    assert!((diag.apply(0.4) - 0.4).abs() < 1e-6);
}

#[test]
fn a_bezier_may_overshoot_but_a_step_only_lands_on_its_steps() {
    let over = Easing::CubicBezier { x1: 0.3, y1: -0.5, x2: 0.6, y2: 1.5 };
    let values: Vec<f64> = (1..100).map(|i| over.apply(f64::from(i) / 100.0)).collect();
    assert!(values.iter().any(|v| *v < 0.0) && values.iter().any(|v| *v > 1.0));
    let end = Easing::Step { steps: 4, jump_start: false };
    let start = Easing::Step { steps: 4, jump_start: true };
    assert_eq!(end.apply(0.1), 0.0);
    assert_eq!(start.apply(0.1), 0.25, "a jump at the start of the first interval");
    assert!(end.apply(0.99) < 1.0 && start.apply(0.99) == 1.0);
}

#[test]
fn invalid_numbers_are_made_valid() {
    let wild = Easing::CubicBezier { x1: -4.0, y1: f64::NAN, x2: 9.0, y2: 0.5 };
    assert!(!wild.is_valid());
    let fixed = wild.sanitized();
    assert!(fixed.is_valid());
    let v = wild.apply(0.5);
    assert!(v.is_finite());
    let zero_steps = Easing::Step { steps: 0, jump_start: false };
    assert!(zero_steps.apply(0.5).is_finite());
    assert!(Easing::Step { steps: u32::MAX, jump_start: false }.sanitized() == Easing::Step { steps: MAX_EASING_STEPS, jump_start: false });
}

#[test]
fn a_curve_reads_back_from_its_name() {
    for e in curves() {
        assert_eq!(Easing::parse(&e.name()), Some(e), "{}", e.name());
    }
    assert_eq!(Easing::parse(" EASE-OUT "), Some(Easing::EaseOut));
    assert_eq!(Easing::parse("steps(6)"), Some(Easing::Step { steps: 6, jump_start: false }));
    for bad in
        ["", "bounce", "cubic-bezier(1,2,3)", "cubic-bezier(2,0,0,1)", "cubic-bezier(a,b,c,d)", "steps(0)", "steps(3, middle)", "steps(3, end, 1)"]
    {
        assert_eq!(Easing::parse(bad), None, "{bad}");
    }
}

#[test]
fn lerp_is_exact_at_both_ends_and_angles_take_the_short_way() {
    assert_eq!(lerp(3.0, 1e9 + 0.1, 0.0), 3.0);
    assert_eq!(lerp(3.0, 1e9 + 0.1, 1.0), 1e9 + 0.1);
    let mid = lerp(0.0, 10.0, 0.5);
    assert!(mid > 0.0 && mid < 10.0);
    let across = lerp_angle(350.0, 10.0, 0.5);
    assert!((across - 360.0).abs() < 1e-9, "350 to 10 passes 0 (360): {across}");
    assert!((lerp_angle(10.0, 350.0, 0.5) - 0.0).abs() < 1e-9);
    assert!((lerp_angle(0.0, 90.0, 0.5) - 45.0).abs() < 1e-9);
}
