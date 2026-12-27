//! Animation math for the lyrics overlay: the Better Lyrics default theme.
//!
//! Better Lyrics values come from the 3.2 theme guide (`STYLING.md`, the
//! `Default` RICS theme) and from the Braccato Rust engine
//! (`packages/core-rs/src/theme.rs` + `scroll.rs`):
//!
//! | Effect | Source value | Use here |
//! |---|---|---|
//! | Line focus opacity | `1 0.9 0.73 0.48 0.25` | [`FocusConfig::better_lyrics`] |
//! | Line focus blur | `0 0 0 0.4px 1px` | [`FocusConfig::better_lyrics`] |
//! | Line resting scale | `0.95`, active `1.0`, transition `166ms ease` | [`BL_REST_SCALE`], [`BL_ACTIVE_SCALE`] |
//! | Line-synced words | one word every `50ms`, highlight fade-in `330ms ease` | [`LINE_SYNCED_WORD_DELAY_MS`], [`HIGHLIGHT_FADE_IN_MS`] |
//! | Highlight fade-out | `500ms ease` when a line stops being active | [`HIGHLIGHT_FADE_OUT_MS`] |
//! | Word sweep | lead `0.1` × duration, sweep `1.6` × duration, edge `-0.2 -> 1.4`, feather `0.1` | [`SWIPE_LEAD_RATIO`], [`SWIPE_DURATION_RATIO`] |
//! | Word glow | opacity `0.5`, duration `max(1200ms, 1.2 × word)`, `ease`, radius `0.8rem` | [`GLOW_OPACITY`], [`GLOW_MIN_MS`] |
//! | Word wobble | `1s`, peak `+0.05em / scaleX(1.025)` at `12.5%`, rest at `75%` | [`WOBBLE_MS`] |
//! | Letter wave | `900ms`, `-0.05em` at `40%`, settles at `-0.02em`; long notes `+11%` | [`LETTER_WAVE_MS`], [`LONG_NOTE_SWELL`] |
//! | Scroll | active `825ms`, above `750ms + 20ms/line`, below `750ms + ln(d+2)×80ms + (d+1)×20ms`, `cubic-bezier(0.86, 0, 0.2, 1)` | [`scroll_duration_ms`] |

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
    /// Better Lyrics default scroll curve (`--blyrics-lyric-scroll-timing-function`).
    pub const SCROLL_EASE: Easing = Easing::CubicBezier(0.86, 0.0, 0.2, 1.0);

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

/// Piecewise linear list interpolation for the focus tables. The first value
/// is the focused state, each next value one step farther; the last value
/// holds for all greater distances.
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

impl FocusConfig {
    /// Better Lyrics focus: opacity `1 0.9 0.73 0.48 0.25`, blur
    /// `0 0 0 0.4px 1px`, resting scale `0.95` and active scale `1.0`.
    pub fn better_lyrics() -> Self {
        Self {
            opacity: FocusValues::new(vec![1.0, 0.9, 0.73, 0.48, 0.25]),
            blur: FocusValues::new(vec![0.0, 0.0, 0.0, 0.4, 1.0]),
            scale: FocusValues::new(vec![
                1.0,
                BL_REST_SCALE,
                BL_REST_SCALE,
                BL_REST_SCALE,
                BL_REST_SCALE,
            ]),
            easing: Easing::EaseInOut,
        }
    }
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self::better_lyrics()
    }
}

impl FocusConfig {
    /// Look of a line `distance` lines away from the active one. `distance`
    /// can be fractional, so lines fade progressively while the focus moves.
    pub fn look(&self, distance: f32, base_font_px: f32) -> FocusLook {
        let sign = if distance < 0.0 { -1.0 } else { 1.0 };
        let d = distance.abs();
        let whole = d.floor();
        let frac = self.easing.eval(d - whole);
        let eased = sign * (whole + frac);
        let opacity = self.opacity.at(eased).clamp(0.0, 1.0);
        let blur_units = self.blur.at(eased).max(0.0);
        // Blur levels are pixels at the 40 px reference font, scaled with the
        // actual font size and capped at 6.25 px.
        let blur_px = (blur_units * (base_font_px / 40.0).max(0.5)).min(6.25);
        let scale = self.scale.at(eased).clamp(0.5, 1.2);
        FocusLook {
            opacity,
            blur_px,
            scale,
        }
    }
}

// ---------------------------------------------------------------------------
// Better Lyrics animation
// ---------------------------------------------------------------------------

/// Better Lyrics resting line scale (`--blyrics-scale`, Braccato 3.2 default).
pub const BL_REST_SCALE: f32 = 0.95;
/// Active line scale (`--blyrics-active-scale`).
pub const BL_ACTIVE_SCALE: f32 = 1.0;
/// Active scale transition (`--blyrics-scale-transition-duration`).
pub const BL_SCALE_TRANSITION_MS: f32 = 166.0;

/// Line-synced lyrics: delay between the highlights of two consecutive words.
pub const LINE_SYNCED_WORD_DELAY_MS: f32 = 50.0;
/// Fade-in of a line-synced word's highlight (`0.33s ease`).
pub const HIGHLIGHT_FADE_IN_MS: f32 = 330.0;
/// Fade-out of the whole line's highlight when it stops being active (`0.5s ease`).
pub const HIGHLIGHT_FADE_OUT_MS: f32 = 500.0;

/// Word-level sweep: starts `10%` of the word duration early and lasts `1.6×`.
pub const SWIPE_LEAD_RATIO: f32 = 0.1;
pub const SWIPE_DURATION_RATIO: f32 = 1.6;
/// Sweep edge travel in word widths (start stop), with a `0.1` wide feather.
pub const SWIPE_START_FROM: f32 = -0.2;
pub const SWIPE_START_TO: f32 = 1.4;
pub const SWIPE_FEATHER: f32 = 0.1;

pub const GLOW_OPACITY: f32 = 0.5;
pub const GLOW_MIN_MS: f32 = 1200.0;
pub const GLOW_DURATION_RATIO: f32 = 1.2;
/// Halo radius in em: `0.8rem` on the `3rem` lyric font.
pub const GLOW_RADIUS_EM: f32 = 0.8 / 3.0;

pub const WOBBLE_MS: f32 = 1000.0;
pub const WOBBLE_PEAK_OFFSET: f32 = 0.125;
pub const WOBBLE_SETTLE_OFFSET: f32 = 0.75;
pub const WOBBLE_TRANSLATE_EM: f32 = 0.05;
pub const WOBBLE_SCALE_X: f32 = 1.025;

pub const LETTER_WAVE_MS: f32 = 900.0;
pub const LETTER_WAVE_PEAK_OFFSET: f32 = 0.4;
pub const LETTER_LIFT_EM: f32 = 0.05;
pub const LETTER_LIFT_SETTLE_EM: f32 = 0.02;

/// A timed part longer than this gets the `+11%` swell on its letters.
pub const LONG_NOTE_MS: f32 = 1500.0;
pub const LONG_NOTE_SWELL: f32 = 1.11;

pub const SCROLL_ACTIVE_MS: f32 = 825.0;
pub const SCROLL_ABOVE_BASE_MS: f32 = 750.0;
pub const SCROLL_ABOVE_PER_LINE_MS: f32 = 20.0;
pub const SCROLL_BELOW_BASE_MS: f32 = 750.0;
pub const SCROLL_BELOW_LOG_MS: f32 = 80.0;
pub const SCROLL_BELOW_PER_LINE_MS: f32 = 20.0;
/// Fraction of the view where the lead line is aligned (`target-scroll-pos-ratio`).
pub const SCROLL_TARGET: f32 = 0.37;

/// Scroll duration for a line according to its position relative to the lead
/// line: `active` (the lead), `above` (ahead in the direction of travel) or
/// `below` (trailing, with a logarithmic stagger per line).
pub fn scroll_duration_ms(role: ScrollRole, distance: f32) -> f32 {
    let d = distance.abs();
    match role {
        ScrollRole::Active => SCROLL_ACTIVE_MS,
        ScrollRole::Above => SCROLL_ABOVE_BASE_MS + d.min(6.0) * SCROLL_ABOVE_PER_LINE_MS,
        ScrollRole::Below => {
            SCROLL_BELOW_BASE_MS
                + (d + 2.0).ln() * SCROLL_BELOW_LOG_MS
                + (d + 1.0) * SCROLL_BELOW_PER_LINE_MS
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollRole {
    Active,
    Above,
    Below,
}

/// Sweep position of a timed part at `t_ms`: the two edges of the soft
/// highlight boundary as fractions of the part width (0 = start, 1 = end).
/// Better Lyrics starts the sweep `10%` of the part duration early, stretches
/// it over `1.6×` the duration, and moves the edge from `-0.2` to `1.4` with a
/// `0.1` feather, so the highlight is complete by the time the part ends.
pub fn sweep_edges(t_ms: f32, start_ms: f32, end_ms: f32) -> (f32, f32) {
    let duration = (end_ms - start_ms).max(0.0);
    let progress = if duration <= 0.0 {
        if t_ms >= start_ms {
            1.0
        } else {
            0.0
        }
    } else {
        let swipe = duration * SWIPE_DURATION_RATIO;
        ((t_ms - start_ms + duration * SWIPE_LEAD_RATIO) / swipe).clamp(0.0, 1.0)
    };
    let start = SWIPE_START_FROM + progress * (SWIPE_START_TO - SWIPE_START_FROM);
    (start, start + SWIPE_FEATHER)
}

/// Highlight amount `0..1` of a line-synced word starting at `start_ms`:
/// a `330ms ease` fade-in.
pub fn fade_in(t_ms: f32, start_ms: f32) -> f32 {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 {
        return 0.0;
    }
    Easing::Ease.eval(elapsed / HIGHLIGHT_FADE_IN_MS)
}

/// Remaining highlight `1..0` of a line that stopped being active
/// `elapsed_ms` ago: a `500ms ease` fade-out.
pub fn fade_out(elapsed_ms: f32) -> f32 {
    if elapsed_ms <= 0.0 {
        return 1.0;
    }
    if elapsed_ms >= HIGHLIGHT_FADE_OUT_MS {
        return 0.0;
    }
    (1.0 - Easing::Ease.eval(elapsed_ms / HIGHLIGHT_FADE_OUT_MS)).clamp(0.0, 1.0)
}

/// Highlight progress of a timed part: before, inside or after its window.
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

/// Glow opacity of a part at `t_ms`: starts at [`GLOW_OPACITY`] when the part
/// starts and decays with an ease curve over `max(1200 ms, 1.2 × duration)`.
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
    GLOW_OPACITY * (1.0 - Easing::Ease.eval(elapsed / glow_duration))
}

/// Word wobble: returns the horizontal offset in `em` and the horizontal
/// scale at `t_ms` for a word whose highlight started at `start_ms`.
/// Peaks at `+0.05em / scaleX(1.025)` after `12.5%` of a second, returns to
/// rest by `75%`, then stays still.
pub fn wobble(t_ms: f32, start_ms: f32) -> (f32, f32) {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 || elapsed >= WOBBLE_MS {
        return (0.0, 1.0);
    }
    let p = elapsed / WOBBLE_MS;
    if p < WOBBLE_PEAK_OFFSET {
        let k = Easing::EaseInOut.eval(p / WOBBLE_PEAK_OFFSET);
        (WOBBLE_TRANSLATE_EM * k, 1.0 + (WOBBLE_SCALE_X - 1.0) * k)
    } else if p < WOBBLE_SETTLE_OFFSET {
        let k = Easing::Ease
            .eval((p - WOBBLE_PEAK_OFFSET) / (WOBBLE_SETTLE_OFFSET - WOBBLE_PEAK_OFFSET));
        let inv = 1.0 - k;
        (
            WOBBLE_TRANSLATE_EM * inv,
            1.0 + (WOBBLE_SCALE_X - 1.0) * inv,
        )
    } else {
        (0.0, 1.0)
    }
}

/// Start (ms, may be before `part_start`) and duration of the letter wave of
/// letter `letter_index` among `letter_count` in a timed part.
///
/// Word-level parts: each letter starts when the sweep reaches it, and its
/// rise lasts `40%` of the wave. Line-synced words: every letter rises
/// together for `900ms` from the word start.
pub fn letter_wave_timing(
    part_start_ms: f32,
    part_duration_ms: f32,
    letter_index: usize,
    letter_count: usize,
    line_synced: bool,
) -> (f32, f32) {
    if line_synced || part_duration_ms <= 0.0 || letter_count == 0 {
        return (part_start_ms, LETTER_WAVE_MS);
    }
    let d = part_duration_ms;
    let n = letter_count as f32;
    let idx = letter_index.min(letter_count - 1) as f32;
    let swipe_duration = d * SWIPE_DURATION_RATIO;
    let lead = d * SWIPE_LEAD_RATIO;
    let begin = (d * (idx / n + 0.1)).clamp(0.0, swipe_duration);
    let finish = (d * ((idx + 1.0) / n + 0.2)).clamp(0.0, swipe_duration);
    let touched = begin - lead;
    let lighting = finish - begin;
    let rise = LETTER_WAVE_MS * LETTER_WAVE_PEAK_OFFSET;
    if lighting > rise {
        (part_start_ms + touched, lighting / LETTER_WAVE_PEAK_OFFSET)
    } else {
        (part_start_ms + touched + lighting - rise, LETTER_WAVE_MS)
    }
}

/// Letter wave at `t_ms` for a wave starting at `start_ms` and lasting
/// `duration_ms`: returns the lift in `em` (positive = up) and the swell scale.
/// The letter rises to `-0.05em` at `40%` of the wave, settles to `-0.02em`
/// and stays raised while the line is active. Long notes (more than
/// [`LONG_NOTE_MS`]) also swell to `+11%` at the peak.
pub fn letter_wave(t_ms: f32, start_ms: f32, duration_ms: f32, long_note: bool) -> (f32, f32) {
    let elapsed = t_ms - start_ms;
    if elapsed < 0.0 {
        return (0.0, 1.0);
    }
    let p = (elapsed / duration_ms.max(1.0)).clamp(0.0, 1.0);
    let (lift, swell) = if p < LETTER_WAVE_PEAK_OFFSET {
        let k = Easing::EaseInOut.eval(p / LETTER_WAVE_PEAK_OFFSET);
        (LETTER_LIFT_EM * k, k)
    } else {
        let k =
            Easing::EaseOut.eval((p - LETTER_WAVE_PEAK_OFFSET) / (1.0 - LETTER_WAVE_PEAK_OFFSET));
        (
            LETTER_LIFT_EM + (LETTER_LIFT_SETTLE_EM - LETTER_LIFT_EM) * k,
            1.0 - k,
        )
    };
    let scale = if long_note {
        1.0 + (LONG_NOTE_SWELL - 1.0) * swell
    } else {
        1.0
    };
    (lift, scale)
}

/// Scale of a Better Lyrics line during the 166 ms scale transition: the
/// newly active line grows from 0.95 to 1.0, the line that stops being
/// active shrinks from 1.0 to 0.95. `progress` is clamped to 0..1.
pub fn bl_line_scale(newly_active: bool, progress: f32) -> f32 {
    let eased = Easing::Ease.eval(progress.clamp(0.0, 1.0));
    if newly_active {
        BL_REST_SCALE + (BL_ACTIVE_SCALE - BL_REST_SCALE) * eased
    } else {
        BL_ACTIVE_SCALE + (BL_REST_SCALE - BL_ACTIVE_SCALE) * eased
    }
}

/// Opacity of an already-sung line on the `before` side. Better Lyrics'
/// `before { opacity: 1 0.78 0.45 0.21 }` replaces the shared list on that
/// side (Braccato 3.2 `EffectList` semantics).
pub fn focus_side_adjust(before: bool, distance: f32, opacity: f32) -> f32 {
    if !before {
        return opacity;
    }
    FocusValues::new(vec![1.0, 0.78, 0.45, 0.21]).at(distance)
}

// ---------------------------------------------------------------------------
// Instrumental dots
// ---------------------------------------------------------------------------

/// Position of three animated dots for instrumental passages.
/// Returns `(phase, scale)` for dot `index` in `0..3`.
pub fn instrumental_dot(t_ms: f32, index: usize) -> (f32, f32) {
    let period = 1100.0f32;
    let phase = (t_ms / period) * std::f32::consts::TAU - index as f32 * 0.55;
    let wave = 0.5 + 0.5 * phase.sin();
    let scale = 0.72 + 0.38 * wave * wave;
    (phase.rem_euclid(std::f32::consts::TAU), scale)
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
            Easing::SCROLL_EASE,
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
    fn better_lyrics_focus_is_the_default() {
        let cfg = FocusConfig::default();
        let reference = FocusConfig::better_lyrics();
        assert_eq!(cfg.opacity, reference.opacity);
        assert_eq!(cfg.blur, reference.blur);
        assert_eq!(cfg.scale, reference.scale);
        let l0 = cfg.look(0.0, 40.0);
        assert!((l0.opacity - 1.0).abs() < 1e-4);
        assert!((l0.scale - 1.0).abs() < 1e-4);
        // Opacity list 1 0.9 0.73 0.48 0.25, blur 0 0 0 0.4px 1px.
        let l1 = cfg.look(1.0, 40.0);
        assert!((l1.opacity - 0.9).abs() < 1e-3, "op1={}", l1.opacity);
        assert_eq!(l1.blur_px, 0.0);
        assert!((l1.scale - BL_REST_SCALE).abs() < 1e-4);
        let l2 = cfg.look(2.0, 40.0);
        assert!((l2.opacity - 0.73).abs() < 1e-2);
        let l4 = cfg.look(4.0, 40.0);
        assert!((l4.opacity - 0.25).abs() < 1e-3);
        assert!((l4.blur_px - 1.0).abs() < 0.05);
        let l9 = cfg.look(9.0, 40.0);
        assert!((l9.opacity - 0.25).abs() < 1e-3);
        assert!((l9.blur_px - 1.0).abs() < 0.05);
        // Already-sung lines use the before list 1 0.78 0.45 0.21.
        assert!((focus_side_adjust(true, 1.0, 0.9) - 0.78).abs() < 1e-3);
        assert!((focus_side_adjust(true, 2.0, 0.73) - 0.45).abs() < 1e-2);
        assert!((focus_side_adjust(true, 5.0, 0.25) - 0.21).abs() < 1e-3);
        assert!((focus_side_adjust(false, 1.0, 0.9) - 0.9).abs() < 1e-4);
    }

    #[test]
    fn scroll_curve_is_monotonic_and_reaches_one() {
        let mut prev = 0.0;
        for i in 0..=100 {
            let v = Easing::SCROLL_EASE.eval(i as f32 / 100.0);
            assert!(v + 1e-4 >= prev);
            prev = v;
        }
        assert!((Easing::SCROLL_EASE.eval(1.0) - 1.0).abs() < 1e-3);
        assert!(Easing::SCROLL_EASE.eval(0.25) < 0.25);
        assert!(Easing::SCROLL_EASE.eval(0.5).abs() < 0.55);
    }

    #[test]
    fn sweep_edges_follow_better_lyrics_defaults() {
        let (a, b) = sweep_edges(1000.0, 1000.0, 2000.0);
        assert!((a + 0.1).abs() < 1e-4, "a={a}");
        assert!((b - 0.0).abs() < 1e-4, "b={b}");
        let (a, b) = sweep_edges(1500.0, 1000.0, 2000.0);
        assert!((a - 0.4).abs() < 1e-4, "a={a}");
        assert!((b - 0.5).abs() < 1e-4, "b={b}");
        let (a, b) = sweep_edges(2600.0, 1000.0, 2000.0);
        assert!((a - 1.4).abs() < 1e-4, "a={a}");
        assert!((b - 1.5).abs() < 1e-4, "b={b}");
        let (_, b) = sweep_edges(2000.0, 1000.0, 2000.0);
        assert!(b >= 1.0 - 1e-4, "complete at part end: {b}");
        let (a, _) = sweep_edges(0.0, 1000.0, 2000.0);
        assert!(a + SWIPE_FEATHER <= 0.0);
        assert_eq!(sweep_edges(999.0, 1000.0, 1000.0).1, -0.1);
        assert_eq!(sweep_edges(1000.0, 1000.0, 1000.0).1, 1.5);
    }

    #[test]
    fn line_synced_fade_in_and_fade_out() {
        assert_eq!(fade_in(999.0, 1000.0), 0.0);
        assert!(fade_in(1000.0, 1000.0) < 0.01);
        assert!((fade_in(1165.0, 1000.0) - 0.8).abs() < 0.1);
        assert!(fade_in(1330.0, 1000.0) > 0.99);
        assert_eq!(fade_in(5000.0, 1000.0), 1.0);
        let word_start = 1000.0 + 3.0 * LINE_SYNCED_WORD_DELAY_MS;
        assert_eq!(word_start, 1150.0);
        assert_eq!(fade_out(0.0), 1.0);
        assert!(fade_out(100.0) > 0.5);
        assert!(fade_out(250.0) > 0.1 && fade_out(250.0) < 0.5);
        assert_eq!(fade_out(HIGHLIGHT_FADE_OUT_MS), 0.0);
        assert_eq!(fade_out(2000.0), 0.0);
        // The 500 ms fade is still running at 450 ms.
        assert!(fade_out(450.0) > 0.0);
    }

    #[test]
    fn glow_decays_with_default_duration() {
        assert!((glow_opacity(1000.0, 1000.0, 1200.0) - GLOW_OPACITY).abs() < 1e-4);
        assert!(glow_opacity(1400.0, 1000.0, 1200.0) < GLOW_OPACITY);
        assert!(glow_opacity(1000.0 + GLOW_MIN_MS - 1.0, 1000.0, 1100.0) > 0.0);
        assert_eq!(
            glow_opacity(1000.0 + GLOW_MIN_MS + 1.0, 1000.0, 1100.0),
            0.0
        );
        assert_eq!(glow_opacity(900.0, 1000.0, 1500.0), 0.0);
        let end = 1000.0 + 2000.0 * 1.2 - 1.0;
        assert!(glow_opacity(end, 1000.0, 3000.0) > 0.0);
        assert_eq!(glow_opacity(end + 2.0, 1000.0, 3000.0), 0.0);
    }

    #[test]
    fn wobble_peaks_early_and_settles() {
        assert_eq!(wobble(900.0, 1000.0), (0.0, 1.0));
        let (dx, sx) = wobble(1000.0 + 125.0, 1000.0);
        assert!((dx - WOBBLE_TRANSLATE_EM).abs() < 1e-3, "dx={dx}");
        assert!((sx - WOBBLE_SCALE_X).abs() < 1e-3, "sx={sx}");
        let (dx, sx) = wobble(1000.0 + 750.0, 1000.0);
        assert!(dx.abs() < 1e-3 && (sx - 1.0).abs() < 1e-3);
        assert_eq!(wobble(2000.0, 1000.0), (0.0, 1.0));
        let (mid, _) = wobble(1000.0 + 400.0, 1000.0);
        assert!(mid > 0.0 && mid < WOBBLE_TRANSLATE_EM);
    }

    #[test]
    fn letter_wave_lifts_and_settles() {
        let (start, dur) = letter_wave_timing(1000.0, 0.0, 2, 6, true);
        assert_eq!((start, dur), (1000.0, LETTER_WAVE_MS));
        let (start, dur) = letter_wave_timing(1000.0, 0.0, 2, 6, false);
        assert_eq!((start, dur), (1000.0, LETTER_WAVE_MS));
        let (lift, scale) =
            letter_wave(1000.0 + 0.4 * LETTER_WAVE_MS, 1000.0, LETTER_WAVE_MS, false);
        assert!((lift - LETTER_LIFT_EM).abs() < 1e-3, "lift={lift}");
        assert_eq!(scale, 1.0);
        let (lift, _) = letter_wave(1500.0, 1000.0, LETTER_WAVE_MS, false);
        assert!(
            lift > LETTER_LIFT_SETTLE_EM && lift < LETTER_LIFT_EM,
            "lift={lift}"
        );
        let (lift, _) = letter_wave(1000.0 + LETTER_WAVE_MS, 1000.0, LETTER_WAVE_MS, false);
        assert!((lift - LETTER_LIFT_SETTLE_EM).abs() < 1e-3, "lift={lift}");
        let (lift, _) = letter_wave(5000.0, 1000.0, LETTER_WAVE_MS, false);
        assert!((lift - LETTER_LIFT_SETTLE_EM).abs() < 1e-3);
        assert_eq!(
            letter_wave(900.0, 1000.0, LETTER_WAVE_MS, false),
            (0.0, 1.0)
        );
        let (_, scale) = letter_wave(1000.0 + 0.4 * LETTER_WAVE_MS, 1000.0, LETTER_WAVE_MS, true);
        assert!((scale - LONG_NOTE_SWELL).abs() < 1e-3, "scale={scale}");
        let (_, scale) = letter_wave(1000.0 + LETTER_WAVE_MS, 1000.0, LETTER_WAVE_MS, true);
        assert!((scale - 1.0).abs() < 1e-3);
        let (first, _) = letter_wave_timing(1000.0, 1000.0, 0, 4, false);
        let (last, _) = letter_wave_timing(1000.0, 1000.0, 3, 4, false);
        assert!(first <= 1000.0 + 1.0);
        assert!(last > first + 500.0, "first={first} last={last}");
    }

    #[test]
    fn scroll_durations_match_better_lyrics() {
        assert_eq!(scroll_duration_ms(ScrollRole::Active, 0.0), 825.0);
        assert!((scroll_duration_ms(ScrollRole::Above, 1.0) - 770.0).abs() < 1e-3);
        assert!((scroll_duration_ms(ScrollRole::Above, 6.0) - 870.0).abs() < 1e-3);
        assert!((scroll_duration_ms(ScrollRole::Above, 9.0) - 870.0).abs() < 1e-3);
        assert!((scroll_duration_ms(ScrollRole::Below, 0.0) - 825.45).abs() < 0.1);
        assert!((scroll_duration_ms(ScrollRole::Below, 1.0) - 877.89).abs() < 0.5);
        assert!(
            scroll_duration_ms(ScrollRole::Below, 3.0) > scroll_duration_ms(ScrollRole::Below, 1.0)
        );
        assert!((SCROLL_TARGET - 0.37).abs() < 1e-6);
    }

    #[test]
    fn line_scale_transitions_over_166_ms() {
        assert_eq!(bl_line_scale(true, 0.0), BL_REST_SCALE);
        assert_eq!(bl_line_scale(true, 1.0), BL_ACTIVE_SCALE);
        assert_eq!(bl_line_scale(false, 0.0), BL_ACTIVE_SCALE);
        assert_eq!(bl_line_scale(false, 1.0), BL_REST_SCALE);
        // Progress is clamped on both sides.
        assert_eq!(bl_line_scale(true, -2.0), BL_REST_SCALE);
        assert_eq!(bl_line_scale(false, 9.0), BL_REST_SCALE);
        // The curve is monotonic and symmetric around the two lines.
        let mut previous = BL_REST_SCALE;
        for step in 1..=10 {
            let s = bl_line_scale(true, step as f32 / 10.0);
            assert!(s >= previous);
            previous = s;
            let leaving = bl_line_scale(false, step as f32 / 10.0);
            assert!((s + leaving - (BL_REST_SCALE + BL_ACTIVE_SCALE)).abs() < 1e-4);
        }
        assert_eq!(BL_SCALE_TRANSITION_MS, 166.0);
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
