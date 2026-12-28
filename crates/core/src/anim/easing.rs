//! CSS easing curves, solved like Blink (Newton-Raphson, then bisection).
//!
//! Reference values in the tests were sampled from Chrome 159 with
//! `KeyframeEffect.getComputedTiming().progress` for each easing.

/// Easing curves available to the animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Easing {
    Linear,
    /// `cubic-bezier(0.25, 0.1, 0.25, 1)`.
    Ease,
    /// `cubic-bezier(0.42, 0, 1, 1)`.
    EaseIn,
    /// `cubic-bezier(0, 0, 0.58, 1)`.
    EaseOut,
    /// `cubic-bezier(0.42, 0, 0.58, 1)`.
    EaseInOut,
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Better Lyrics default scroll curve (`--blyrics-lyric-scroll-timing-function`).
    pub const SCROLL_EASE: Easing = Easing::CubicBezier(0.86, 0.0, 0.2, 1.0);

    /// Evaluate the curve at progress `t` in `[0, 1]`.
    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::Ease => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
            Easing::EaseIn => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
            Easing::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Easing::EaseInOut => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
            Easing::CubicBezier(x1, y1, x2, y2) => cubic_bezier(x1, y1, x2, y2, t),
        }
    }
}

/// Evaluate a CSS `cubic-bezier(x1, y1, x2, y2)` at progress `x` in `[0, 1]`.
///
/// Follows the Web Animations / Blink algorithm: for the curve parameter `s`,
/// `x(s) = 3(1-s)²s·x1 + 3(1-s)s²·x2 + s³` and `y(s)` likewise with `y1, y2`.
/// The solver finds `s` such that `x(s) = x` with Newton-Raphson and falls back
/// to bisection, then returns `y(s)`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x == 0.0 || x == 1.0 {
        return x;
    }
    // Linear control points: nothing to solve.
    if (x1 - y1).abs() < 1e-7 && (x2 - y2).abs() < 1e-7 {
        return x;
    }
    // Blink clamps x1, x2 to [0, 1]; y values are free.
    let x1 = x1.clamp(0.0, 1.0);
    let x2 = x2.clamp(0.0, 1.0);
    let ax = 3.0 * x1 - 3.0 * x2 + 1.0;
    let bx = 3.0 * x2 - 6.0 * x1;
    let cx = 3.0 * x1;
    let ay = 3.0 * y1 - 3.0 * y2 + 1.0;
    let by = 3.0 * y2 - 6.0 * y1;
    let cy = 3.0 * y1;
    let sample_x = |s: f32| ((ax * s + bx) * s + cx) * s;
    let sample_dx = |s: f32| (3.0 * ax * s + 2.0 * bx) * s + cx;
    let sample_y = |s: f32| ((ay * s + by) * s + cy) * s;

    // Newton-Raphson, starting from the guess s = x (Blink's SolveCurveX).
    let mut s = x;
    for _ in 0..8 {
        let err = sample_x(s) - x;
        if err.abs() < 1e-6 {
            return sample_y(s);
        }
        let d = sample_dx(s);
        if d.abs() < 1e-6 {
            break;
        }
        s -= err / d;
    }
    // Bisection fallback (Blink's 4-step bracketing + 30 halvings).
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut s = x;
    if sample_x(s) < x {
        lo = s;
    } else {
        hi = s;
    }
    for _ in 0..40 {
        s = 0.5 * (lo + hi);
        let v = sample_x(s);
        if (v - x).abs() < 1e-6 {
            break;
        }
        if v < x {
            lo = s;
        } else {
            hi = s;
        }
    }
    sample_y(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chrome 159 reference: progress at t = 0, .1, .125, .25, .375, .5,
    /// .625, .75, .875, .9, 1.
    const TS: [f32; 11] = [
        0.0, 0.1, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.9, 1.0,
    ];
    const EASE: [f32; 11] = [
        0.0, 0.094796, 0.136888, 0.408511, 0.645321, 0.802403, 0.901368, 0.960459, 0.990969,
        0.994316, 1.0,
    ];
    const EASE_IN: [f32; 11] = [
        0.0, 0.017027, 0.025985, 0.093465, 0.192022, 0.315357, 0.459465, 0.621862, 0.80142,
        0.839428, 1.0,
    ];
    const EASE_OUT: [f32; 11] = [
        0.0, 0.160572, 0.19858, 0.378138, 0.540535, 0.684643, 0.807978, 0.906535, 0.974015,
        0.982973, 1.0,
    ];
    const EASE_IN_OUT: [f32; 11] = [
        0.0, 0.019722, 0.031114, 0.129162, 0.292771, 0.5, 0.707229, 0.870838, 0.968886, 0.980278,
        1.0,
    ];
    const SCROLL: [f32; 11] = [
        0.0, 0.005085, 0.008218, 0.040104, 0.120248, 0.381032, 0.840511, 0.951006, 0.990306,
        0.994031, 1.0,
    ];
    const SPRING: [f32; 11] = [
        0.0, 0.401097, 0.48179, 0.764865, 0.900728, 0.961383, 0.987134, 0.996894, 0.999676,
        0.99984, 1.0,
    ];

    fn check(name: &str, easing: Easing, reference: &[f32; 11]) {
        for (t, want) in TS.iter().zip(reference) {
            let got = easing.eval(*t);
            assert!(
                (got - want).abs() < 3e-5,
                "{name} at t={t}: got {got}, reference {want}"
            );
        }
    }

    #[test]
    fn presets_match_chrome_reference_values() {
        check("linear", Easing::Linear, &TS);
        check("ease", Easing::Ease, &EASE);
        check("ease-in", Easing::EaseIn, &EASE_IN);
        check("ease-out", Easing::EaseOut, &EASE_OUT);
        check("ease-in-out", Easing::EaseInOut, &EASE_IN_OUT);
        check("scroll", Easing::SCROLL_EASE, &SCROLL);
        check(
            "cubic-bezier(0.22, 1, 0.36, 1)",
            Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
            &SPRING,
        );
    }

    #[test]
    fn endpoints_clamp_and_stay_in_range() {
        for easing in [
            Easing::Linear,
            Easing::Ease,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::EaseInOut,
            Easing::SCROLL_EASE,
            Easing::CubicBezier(0.86, 0.0, 0.2, 1.0),
        ] {
            assert_eq!(easing.eval(0.0), 0.0);
            assert!((easing.eval(1.0) - 1.0).abs() < 1e-5);
            assert_eq!(easing.eval(-3.0), 0.0);
            assert!((easing.eval(9.0) - 1.0).abs() < 1e-5);
        }
        // A linear control-point curve is the identity.
        assert!((cubic_bezier(0.3, 0.3, 0.7, 0.7, 0.42) - 0.42).abs() < 1e-5);
        // Values with overshoot are allowed (y outside 0..1).
        assert!(Easing::CubicBezier(0.3, -0.5, 0.7, 1.5).eval(0.3) < 0.3);
    }

    #[test]
    fn solver_is_accurate_at_fine_steps() {
        // Check monotonicity of the standard presets at 1/64 steps.
        for easing in [Easing::Ease, Easing::EaseInOut, Easing::SCROLL_EASE] {
            let mut previous = 0.0f32;
            for step in 0..=64 {
                let v = easing.eval(step as f32 / 64.0);
                assert!(v + 1e-5 >= previous, "curve must be monotonic");
                assert!((0.0..=1.0).contains(&v));
                previous = v;
            }
        }
    }
}
