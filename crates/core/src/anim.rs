//! Animation math for the lyrics overlay.
//!
//! The values come from the Better Lyrics theme reference (`STYLING.md`, the
//! `MaterialPulse` and `Default` RICS themes) and from the Braccato rendering
//! engine (`packages/core/src/engine/wordAnimations.ts`, `theme.rs`):
//!
//! | Effect | Source value | Use here |
//! |---|---|---|
//! | Line focus opacity | `1 0.9 0.73 0.48 0.25` | [`FocusConfig::default`] |
//! | Line focus blur | `0 0 0 0.4px 1px` | [`FocusConfig::default`] |
//! | Line scale | resting `0.94`, active `1`, `360ms` transition | [`LINE_REST_SCALE`], [`LINE_SCALE_MS`] |
//! | Word sweep | `start-from: -0.08`, `feather: 0.08` | [`SWEEP_START`], [`SWEEP_FEATHER`] |
//! | Word glow | opacity `0.48`, min duration `510ms`, decay `0.8×` word | [`GLOW_OPACITY`] |
//! | Pulse | attack `180ms`, hold `140ms`, settle `680ms`, `+12.5%` width, `+400` weight | constants below |
//! | Long note swell | `+11%` scale when the note lasts more than `1500ms` | [`LONG_NOTE_MS`] |
//! | Scroll | active `980ms`, above `1050ms`, below `1020ms + 55ms/line` | [`scroll_duration_ms`] |

/// Easing curves available to the animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Easing {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Standard material-ish overshoot curve used for line arrival. It
    /// approximates the `linear(...)` samples of the Material Pulse scroll
    /// animation (peak around 1.05, settles at 1).
    pub const SCROLL_ACTIVE: Easing = Easing::CubicBezier(0.22, 1.42, 0.36, 1.0);
    pub const SCROLL_ABOVE: Easing = Easing::CubicBezier(0.22, 1.30, 0.34, 1.0);
    pub const SCROLL_BELOW: Easing = Easing::CubicBezier(0.22, 1.0, 0.36, 1.0);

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

/// Evaluate a CSS cubic-bezier curve at progress `t` in `[0, 1]`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let bez = |a: f32, b: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut s = t;
    for _ in 0..24 {
        let x = bez(x1, x2, s);
        if (x - t).abs() < 1e-5 {
            break;
        }
        if x < t {
            lo = s;
        } else {
            hi = s;
        }
        s = 0.5 * (lo + hi);
    }
    bez(y1, y2, s)
}

/// Piecewise linear list interpolation as used by Better Lyrics `focus {}`.
/// The first value is the focused state, each next value one step farther.
/// The last value holds for all greater distances.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusValues {
    pub values: Vec<f32>,
}

impl FocusValues {
    pub fn new(values: impl Into<Vec<f32>>) -> Self {
        Self {
            values: values.into(),
        }
    }

    pub fn at(&self, distance: f32) -> f32 {
        if self.values.is_empty() {
            return 1.0;
        }
        let d = distance.abs().max(0.0);
        let idx = d.floor() as usize;
        if idx + 1 >= self.values.len() {
            return *self.values.last().unwrap_or(&1.0);
        }
        let frac = d - idx as f32;
        let a = self.values[idx];
        let b = self.values[idx + 1];
        a + (b - a) * frac
    }
}

/// Visual state of a line at a given distance from the active line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusLook {
    pub opacity: f32,
    pub blur_px: f32,
    pub scale: f32,
}

/// Focus configuration for the scrolling styles.
#[derive(Debug, Clone)]
pub struct FocusConfig {
    pub opacity: FocusValues,
    pub blur: FocusValues,
    pub scale: FocusValues,
    pub easing: Easing,
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            // Material Pulse: opacity 1 0.9 0.73 0.48 0.25
            opacity: FocusValues::new(vec![1.0, 0.9, 0.73, 0.48, 0.25]),
            // Blur 0 0 0 0.4px 1px, scaled by font size at render time.
            blur: FocusValues::new(vec![0.0, 0.0, 0.0, 0.4, 1.0]),
            scale: FocusValues::new(vec![1.0, 1.0, 0.97, 0.94, 0.92]),
            easing: Easing::EaseInOut,
        }
    }
}

impl FocusConfig {
    /// Look of a line `distance` lines away from the active one. `distance`
    /// can be fractional, so lines fade progressively while the focus moves.
    pub fn look(&self, distance: f32, base_font_px: f32) -> FocusLook {
        // Ease each unit interval of the distance, as the theme guide
        // describes ("easing softens the beginning and end of each interval").
        let sign = if distance < 0.0 { -1.0 } else { 1.0 };
        let d = distance.abs();
        let whole = d.floor();
        let frac = self.easing.eval(d - whole);
        let eased = sign * (whole + frac);
        let opacity = self.opacity.at(eased).clamp(0.0, 1.0);
        let blur_units = self.blur.at(eased).max(0.0);
        // 1 unit of blur = 1px at a 40px font, scaled proportionally.
        let blur_px = blur_units * (base_font_px / 40.0).max(0.5);
        let scale = self.scale.at(eased).clamp(0.5, 1.2);
        FocusLook {
            opacity,
            blur_px,
            scale,
        }
    }
}

pub const LINE_REST_SCALE: f32 = 0.94;
pub const LINE_ACTIVE_SCALE: f32 = 1.0;
pub const LINE_SCALE_MS: f32 = 360.0;
pub const LINE_FADE_OUT_MS: f32 = 450.0;
/// Fade-in/out time of the active line colour.
pub const LINE_FADE_IN_MS: f32 = 180.0;

pub const SWEEP_START: f32 = -0.08;
pub const SWEEP_FEATHER: f32 = 0.08;
pub const GLOW_OPACITY: f32 = 0.48;
pub const GLOW_MIN_MS: f32 = 510.0;
pub const GLOW_DURATION_RATIO: f32 = 0.8;
pub const GLOW_RADIUS_EM: f32 = 0.65;

pub const PULSE_ATTACK_MS: f32 = 180.0;
pub const PULSE_HOLD_MS: f32 = 140.0;
pub const PULSE_SETTLE_MS: f32 = 680.0;
pub const PULSE_SCALE: f32 = 0.06;
pub const LONG_NOTE_MS: f32 = 1500.0;
pub const LONG_NOTE_SWELL: f32 = 1.11;
/// Minimum rise time of the letter wave (ms).
pub const LETTER_RISE_MIN_MS: f32 = 360.0;

pub const SCROLL_ACTIVE_MS: f32 = 980.0;
pub const SCROLL_ABOVE_MS: f32 = 1050.0;
pub const SCROLL_BELOW_MS: f32 = 1020.0;
pub const SCROLL_BELOW_PER_LINE_MS: f32 = 55.0;
pub const SCROLL_TARGET: f32 = 0.42;
pub const SCROLL_OFFSET_MS: f32 = 550.0;

/// Scroll duration for a line according to its position relative to the lead
/// line: `active` (the lead), `above` (ahead in the direction of travel) or
/// `below` (trailing, with +55ms per line).
pub fn scroll_duration_ms(role: ScrollRole, distance: f32) -> f32 {
    match role {
        ScrollRole::Active => SCROLL_ACTIVE_MS,
        ScrollRole::Above => SCROLL_ABOVE_MS,
        ScrollRole::Below => SCROLL_BELOW_MS + distance.abs().min(4.0) * SCROLL_BELOW_PER_LINE_MS,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollRole {
    Active,
    Above,
    Below,
}

/// Sweep position of a word/syllable at `t_ms`: the two edges of the soft
/// highlight boundary as fractions of the word width (0 = start, 1 = end).
/// `start-from: -0.08` and `feather: 0.08` reproduce the Better Lyrics sweep:
/// at progress 0 the highlight is completely before the word, at progress 1
/// completely after it.
pub fn sweep_edges(t_ms: f32, start_ms: f32, end_ms: f32) -> (f32, f32) {
    let progress = if end_ms <= start_ms {
        if t_ms >= start_ms {
            1.0
        } else {
            0.0
        }
    } else {
        ((t_ms - start_ms) / (end_ms - start_ms)).clamp(0.0, 1.0)
    };
    let start_to = 1.0;
    let start = SWEEP_START + progress * (start_to - SWEEP_START);
    (start, start + SWEEP_FEATHER)
}

/// Highlight progress of a timed part: `0` before, `1` inside, `2` after (not
/// clamped) so callers can distinguish upcoming, active and past parts.
pub fn part_state(t_ms: u64, start_ms: u64, end_ms: u64) -> PartState {
    if t_ms < start_ms {
        PartState::Upcoming
    } else if t_ms >= end_ms {
        PartState::Past
    } else {
        PartState::Active
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartState {
    Upcoming,
    Active,
    Past,
}

/// Pulse intensity in `[0, 1]` for a word sung at `t_ms` starting at
/// `start_ms` for `duration_ms`: attack 180 ms, hold 140 ms, settle 680 ms.
/// A long note keeps a gentle swell for its whole duration.
pub fn pulse_intensity(t_ms: f32, start_ms: f32, duration_ms: f32) -> f32 {
    let elapsed = t_ms - start_ms;
    if elapsed < 0.0 {
        return 0.0;
    }
    if duration_ms >= LONG_NOTE_MS {
        // Long note: rise with the highlight, then slow breathing swell.
        let rise = (elapsed / LETTER_RISE_MIN_MS).clamp(0.0, 1.0);
        let rise = Easing::EaseInOut.eval(rise);
        let sustain = 0.85 + 0.15 * (elapsed / 520.0 * std::f32::consts::TAU).sin();
        return rise * sustain;
    }
    let attack_end = PULSE_ATTACK_MS;
    let hold_end = attack_end + PULSE_HOLD_MS;
    let settle_end = hold_end + PULSE_SETTLE_MS;
    if elapsed < attack_end {
        Easing::EaseInOut.eval(elapsed / attack_end)
    } else if elapsed < hold_end {
        1.0
    } else if elapsed < settle_end {
        1.0 - Easing::EaseInOut.eval((elapsed - hold_end) / PULSE_SETTLE_MS)
    } else {
        0.0
    }
}

/// Extra scale of the active word: a resting bump while the word is being
/// sung plus the pulse. Long notes get the larger `+11%` swell.
pub fn active_word_scale(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    let duration = (end_ms - start_ms).max(1.0);
    let pulse = pulse_intensity(t_ms, start_ms, duration);
    let base = if duration >= LONG_NOTE_MS {
        LONG_NOTE_SWELL - 1.0
    } else {
        PULSE_SCALE
    };
    let active: f32 = if t_ms >= start_ms && t_ms < end_ms {
        1.0
    } else {
        0.0
    };
    1.0 + base * active.max(pulse)
        + if duration < LONG_NOTE_MS {
            PULSE_SCALE * 0.35 * pulse
        } else {
            0.0
        }
}

/// Glow opacity of a word at `t_ms`: starts at 0.48 when the word starts and
/// decays with an ease-out curve over max(510 ms, 0.8 × word duration).
pub fn glow_opacity(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    let elapsed = t_ms - start_ms;
    if elapsed < 0.0 {
        return 0.0;
    }
    let duration = (end_ms - start_ms).max(0.0);
    let glow_duration = (duration * GLOW_DURATION_RATIO).max(GLOW_MIN_MS);
    if elapsed >= glow_duration {
        return 0.0;
    }
    GLOW_OPACITY * (1.0 - Easing::EaseOut.eval(elapsed / glow_duration))
}

/// Line-level scale while entering or leaving the active state (`0.94 -> 1`
/// in 360 ms).
pub fn line_scale(active_amount: f32) -> f32 {
    let t = Easing::EaseOut.eval(active_amount.clamp(0.0, 1.0));
    LINE_REST_SCALE + (LINE_ACTIVE_SCALE - LINE_REST_SCALE) * t
}

/// Position of three animated dots for instrumental passages.
/// Returns `(phase, scale)` for dot `index` in `0..3`.
pub fn instrumental_dot(t_ms: f32, index: usize) -> (f32, f32) {
    let period = 1100.0f32;
    let phase = (t_ms / period) * std::f32::consts::TAU - index as f32 * 0.55;
    let wave = 0.5 + 0.5 * phase.sin();
    let scale = 0.72 + 0.38 * wave * wave;
    (phase.rem_euclid(std::f32::consts::TAU), scale)
}

/// Opacity of a scrolling line from its focus distance, used by the rendering
/// code. `before` (already sung) lines are slightly dimmer in Material Pulse.
pub fn focus_side_adjust(before: bool, distance: f32, opacity: f32) -> f32 {
    if !before || distance >= 2.5 {
        return opacity;
    }
    // Material Pulse: before { opacity: 1 0.78 0.45 0.21 }
    let vals = FocusValues::new(vec![1.0, 0.78, 0.45, 0.21]);
    opacity * vals.at(distance)
}

/// UI colour mixing helper (straight alpha).
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_endpoints_and_monotonicity() {
        for easing in [
            Easing::Linear,
            Easing::Ease,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::EaseInOut,
            Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
        ] {
            assert!((easing.eval(0.0)).abs() < 1e-4);
            assert!((easing.eval(1.0) - 1.0).abs() < 1e-3);
            let mut prev = 0.0;
            for i in 0..=50 {
                let v = easing.eval(i as f32 / 50.0);
                assert!(v + 1e-3 >= prev, "easing must not go backwards");
                prev = v;
            }
        }
    }

    #[test]
    fn scroll_curve_overshoots_before_settling() {
        let peak = (0..=100)
            .map(|i| Easing::SCROLL_ACTIVE.eval(i as f32 / 100.0))
            .fold(0.0f32, f32::max);
        assert!(peak > 1.02 && peak < 1.10, "peak was {peak}");
        assert!((Easing::SCROLL_ACTIVE.eval(1.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn focus_values_interpolate_and_hold_last() {
        let cfg = FocusConfig::default();
        let l0 = cfg.look(0.0, 40.0);
        assert!((l0.opacity - 1.0).abs() < 1e-4);
        assert_eq!(l0.blur_px, 0.0);
        let l4 = cfg.look(4.0, 40.0);
        assert!((l4.opacity - 0.25).abs() < 1e-3);
        let l9 = cfg.look(9.0, 40.0);
        assert!((l9.opacity - 0.25).abs() < 1e-3);
        let l2 = cfg.look(2.0, 40.0);
        assert!((l2.opacity - 0.73).abs() < 1e-2);
        // Blur is expressed in pixels for a 40px font.
        let l4_blur = cfg.look(4.0, 40.0);
        assert!((l4_blur.blur_px - 1.0).abs() < 0.05);
        // Monotonic fade with distance.
        let mut prev = 2.0;
        for i in 0..=8 {
            let o = cfg.look(i as f32 * 0.5, 40.0).opacity;
            assert!(o <= prev + 1e-4);
            prev = o;
        }
    }

    #[test]
    fn sweep_edges_cover_word() {
        let (a, b) = sweep_edges(0.0, 1000.0, 2000.0);
        assert!((a - SWEEP_START).abs() < 1e-4);
        assert!((b - 0.0).abs() < 1e-4);
        let (a, b) = sweep_edges(1500.0, 1000.0, 2000.0);
        assert!((a - 0.46).abs() < 1e-4, "a={a}");
        assert!((b - 0.54).abs() < 1e-4, "b={b}");
        let (a, b) = sweep_edges(2500.0, 1000.0, 2000.0);
        assert!((a - 1.0).abs() < 1e-4);
        assert!((b - 1.08).abs() < 1e-4);
        // Zero-length word: binary state.
        assert_eq!(sweep_edges(999.0, 1000.0, 1000.0).1, 0.0);
        assert_eq!(sweep_edges(1000.0, 1000.0, 1000.0).1, 1.08);
    }

    #[test]
    fn pulse_attack_hold_settle() {
        // 0 at start, full at end of attack, held, decayed at the end.
        assert!((pulse_intensity(1000.0, 1000.0, 800.0)).abs() < 1e-4);
        assert!((pulse_intensity(1180.0, 1000.0, 800.0) - 1.0).abs() < 1e-2);
        assert!((pulse_intensity(1300.0, 1000.0, 800.0) - 1.0).abs() < 1e-4);
        let mid_settle = pulse_intensity(1320.0 + 340.0, 1000.0, 800.0);
        assert!(mid_settle > 0.2 && mid_settle < 0.8);
        assert!(pulse_intensity(2100.0, 1000.0, 800.0).abs() < 1e-4);
    }

    #[test]
    fn long_notes_swell_more() {
        let start = 1000.0;
        let end = 4000.0;
        let scale = active_word_scale(2500.0, start, end);
        assert!(scale > 1.05, "scale={scale}");
        assert!(scale <= LONG_NOTE_SWELL + 1e-3);
        let short_scale = active_word_scale(1150.0, 1000.0, 1400.0);
        assert!(
            short_scale > 1.02 && short_scale < 1.1,
            "short={short_scale}"
        );
        // Resting word has no bump.
        assert!((active_word_scale(500.0, 1000.0, 1400.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn glow_decays() {
        assert!((glow_opacity(1000.0, 1000.0, 1500.0) - GLOW_OPACITY).abs() < 1e-4);
        assert!(glow_opacity(1400.0, 1000.0, 1500.0) < GLOW_OPACITY);
        // Short word still glows for at least the minimum duration.
        assert!(glow_opacity(1000.0 + GLOW_MIN_MS - 1.0, 1000.0, 1100.0) > 0.0);
        assert_eq!(
            glow_opacity(1000.0 + GLOW_MIN_MS + 1.0, 1000.0, 1100.0),
            0.0
        );
        assert_eq!(glow_opacity(900.0, 1000.0, 1500.0), 0.0);
    }

    #[test]
    fn line_scale_transitions() {
        assert!((line_scale(0.0) - LINE_REST_SCALE).abs() < 1e-4);
        assert!((line_scale(1.0) - 1.0).abs() < 1e-4);
        assert!(line_scale(0.5) > LINE_REST_SCALE && line_scale(0.5) < 1.0);
    }

    #[test]
    fn scroll_durations_match_reference() {
        assert_eq!(scroll_duration_ms(ScrollRole::Active, 0.0), 980.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Above, 1.0), 1050.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Below, 0.0), 1020.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Below, 1.0), 1075.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Below, 4.0), 1240.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Below, 9.0), 1240.0);
    }

    #[test]
    fn instrumental_dots_move() {
        let (_, s0) = instrumental_dot(0.0, 0);
        let shift_ms = 0.55 / std::f32::consts::TAU * 1100.0;
        let (_, s1) = instrumental_dot(shift_ms, 1);
        assert!(
            (s0 - s1).abs() < 0.01,
            "dots are phase shifted copies: {s0} vs {s1}"
        );
        let (_, hi) = instrumental_dot(1100.0 / 4.0, 0);
        assert!(hi > 0.95, "dot peaks");
    }
}
