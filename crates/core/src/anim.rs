//! Animation math for the lyrics overlay, Apple Music style.
//!
//! Apple publishes the *behaviour* of its lyrics view (word-by-word timing in
//! TTML, an enlarged and highlighted current line, dimmer upcoming lines,
//! automatic scrolling, album-art background) but not its motion constants.
//! The values below therefore come from the most detailed public recreation
//! of that animation, AMLL (`applemusic-like-lyrics`, packages/core):
//!
//! | Effect | Source value | Use here |
//! |---|---|---|
//! | Unsung part of the active line | mask alpha `0.4`, sung `1.0` | [`APPLE_ACTIVE_UNSUNG_ALPHA`] |
//! | Word sweep | soft gradient feather `0.5` × line height (Apple Music iPad), linear over the word | [`APPLE_WORD_FEATHER_EM`], [`apple_sweep_progress`], [`apple_sweep_bounds`] |
//! | Normal word float | `translateY(-0.05em)`, `ease-out`, duration `max(1000ms, word)` | [`apple_word_float`] |
//! | Held word emphasis | word ≥ `1000ms` and 2..=7 letters (any length in CJK); per-letter stagger `du / 2.5 / n`, scale `1 + 0.1 × amount × pulse`, rise `0.025 × amount`, push `0.03 × amount`, glow `blur` with radius `min(0.3, 0.3 × blur)em`, last word ×1.6 / ×1.5 / ×1.2 | [`apple_should_emphasize`], [`apple_emphasis_params`], [`apple_emphasis_char`] |
//! | Line focus | inactive scale `0.97`, blur levels `1..5px` capped at 5, active line 100 %; opacity/filter transition `0.4s` | [`FocusConfig::default`], [`APPLE_FOCUS_TRANSITION_MS`] |
//! | Line exit | highlight cross-fade `0.3–0.45s` | [`APPLE_LINE_EXIT_MS`] |
//! | Scroll | spring mass `0.9`: normal stiffness `170..220` with damping `2.2 × sqrt(k)` (interval `100..800ms`), interlude `90/15`, end `140/22`, alignment `0.35`; seeks snap directly | [`apple_scroll_spring`], [`spring_step`], [`APPLE_SCROLL_TARGET`] |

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

/// Blur level cap, in pixels at the 40 px reference font (AMLL clamps the
/// CSS blur to 5 px).
pub const APPLE_BLUR_MAX_PX: f32 = 5.0;

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            // Active line 100 %, then progressively dimmer lines around it.
            opacity: FocusValues::new(vec![1.0, 0.60, 0.42, 0.30, 0.20, 0.14]),
            // AMLL blur level = 1 + distance, capped at 5 px.
            blur: FocusValues::new(vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
            // Non-active lines sit at 97 % scale; the active line springs to 100 %.
            scale: FocusValues::new(vec![1.0, 0.97, 0.97, 0.97, 0.97, 0.97]),
            easing: Easing::EaseInOut,
        }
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
        // actual font size and capped like AMLL's 5 px clamp.
        let blur_px = (blur_units * (base_font_px / 40.0).max(0.5)).min(APPLE_BLUR_MAX_PX * 1.25);
        let scale = self.scale.at(eased).clamp(0.5, 1.2);
        FocusLook {
            opacity,
            blur_px,
            scale,
        }
    }
}

// ---------------------------------------------------------------------------
// Apple Music word animation
// ---------------------------------------------------------------------------

/// Soft gradient feather of the word sweep, in em of the lyric font. AMLL's
/// default (`wordFadeWidth = 0.5`) matches Apple Music on iPad; 1.0 matches
/// the Android look.
pub const APPLE_WORD_FEATHER_EM: f32 = 0.5;
/// Alpha of the not-yet-sung part of the active line (AMLL mask dark stop).
pub const APPLE_ACTIVE_UNSUNG_ALPHA: f32 = 0.40;
/// Cross-fade of the highlight when a line stops being active.
pub const APPLE_LINE_EXIT_MS: f32 = 400.0;
/// Duration of the focus transition (opacity, blur, scale) when the active
/// line changes (AMLL `transition: opacity .4s, filter .4s`).
pub const APPLE_FOCUS_TRANSITION_MS: f32 = 400.0;
/// Subtle white bloom around already-sung glyphs of the active line.
pub const APPLE_BASE_GLOW_ALPHA: f32 = 0.22;
/// Gaussian sigma of that bloom, in em of the lyric font.
pub const APPLE_BLOOM_SIGMA_EM: f32 = 0.10;

/// Upward float of a normal word, in em.
pub const APPLE_WORD_LIFT_EM: f32 = 0.05;
/// Minimum float duration of a word, in milliseconds.
pub const APPLE_WORD_FLOAT_MIN_MS: f32 = 1000.0;

/// Linear sweep progress of a timed unit: `0` before its start, `1` at its
/// end. Zero-length units switch on at their start time.
pub fn apple_sweep_progress(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    if end_ms <= start_ms {
        return if t_ms >= start_ms { 1.0 } else { 0.0 };
    }
    ((t_ms - start_ms) / (end_ms - start_ms)).clamp(0.0, 1.0)
}

/// Screen-space edges `[b0, b1]` of the feathered sweep front for a unit
/// spanning `x0..x1` pixels. The front travels from just before `x0` to just
/// after `x1`, so at progress `0` nothing is lit and at `1` all is lit.
pub fn apple_sweep_bounds(x0: f32, x1: f32, feather_px: f32, progress: f32) -> (f32, f32) {
    let feather = feather_px.max(1.0);
    let width = (x1 - x0).max(1.0);
    let front = x0 - feather * 0.5 + progress.clamp(0.0, 1.0) * (width + feather);
    (front - feather * 0.5, front + feather * 0.5)
}

/// Upward lift (em) of a normal word as it is sung: `0 -> 0.05em` over
/// `max(1000ms, word duration)` with `ease-out`, then held raised.
pub fn apple_word_float(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 {
        return 0.0;
    }
    let dur = (end_ms - start_ms).max(APPLE_WORD_FLOAT_MIN_MS);
    APPLE_WORD_LIFT_EM * Easing::EaseOut.eval(elapsed / dur)
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{1100}'..='\u{11ff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{ac00}'..='\u{d7af}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2a6df}'
    )
}

/// True when the text contains CJK ideographs, kana or Hangul.
pub fn is_cjk(text: &str) -> bool {
    text.chars().any(is_cjk_char)
}

/// Rough syllable weight of a word, used to spread line-synced lyrics over
/// the line duration: one per CJK character, one per Latin vowel group
/// (fallback: one per three letters).
pub fn syllable_weight(word: &str) -> f32 {
    let mut weight = 0.0f32;
    let mut letters = 0usize;
    let mut in_vowel = false;
    for ch in word.chars() {
        if is_cjk_char(ch) {
            weight += 1.0;
            in_vowel = false;
            continue;
        }
        if !ch.is_alphabetic() {
            in_vowel = false;
            continue;
        }
        letters += 1;
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let is_vowel = matches!(
            lower,
            'a' | 'e'
                | 'i'
                | 'o'
                | 'u'
                | 'y'
                | 'à'
                | 'â'
                | 'ä'
                | 'é'
                | 'è'
                | 'ê'
                | 'ë'
                | 'î'
                | 'ï'
                | 'ô'
                | 'ö'
                | 'ù'
                | 'û'
                | 'ü'
                | 'ÿ'
                | 'œ'
                | 'æ'
        );
        if is_vowel {
            if !in_vowel {
                weight += 1.0;
            }
            in_vowel = true;
        } else {
            in_vowel = false;
        }
    }
    if weight <= 0.0 {
        weight = (letters as f32 / 3.0).max(1.0);
    }
    weight
}

/// Word windows `(start_ms, end_ms)` for a line-synced lyric: the line
/// interval is split by syllable weight, so each word sweeps like a timed
/// word. When the line duration is unknown, a nominal 320 ms per word is used.
pub fn apple_line_word_windows(
    weights: &[f32],
    line_start_ms: f32,
    line_end_ms: f32,
) -> Vec<(f32, f32)> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let clean: Vec<f32> = weights.iter().map(|w| w.max(0.1)).collect();
    let total: f32 = clean.iter().sum();
    let mut dur = line_end_ms - line_start_ms;
    if !dur.is_finite() || dur <= 0.0 {
        dur = n as f32 * 320.0;
    }
    let mut out = Vec::with_capacity(n);
    let mut acc = 0.0f32;
    for w in clean {
        let start = line_start_ms + dur * acc / total;
        acc += w;
        let end = line_start_ms + dur * acc / total;
        out.push((start, end));
    }
    out
}

// ---------------------------------------------------------------------------
// Apple Music held-word emphasis
// ---------------------------------------------------------------------------

/// A word is emphasized when it lasts at least this long.
pub const APPLE_EMPHASIS_MIN_MS: f32 = 1000.0;
/// Non-CJK emphasized words must have at most this many characters.
pub const APPLE_EMPHASIS_MAX_CHARS: usize = 7;

/// Clamped emphasis parameters (peak scale multiplier, glow, duration).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppleEmphasis {
    pub duration_ms: f32,
    pub amount: f32,
    pub blur: f32,
}

/// State of one letter during a held word: scale, push to the side, extra
/// lift, glow strength and radius, and the slow float lift (all in em).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppleChar {
    pub scale: f32,
    pub dx_em: f32,
    pub lift_em: f32,
    pub float_em: f32,
    pub glow_alpha: f32,
    pub glow_radius_em: f32,
}

/// AMLL `shouldEmphasize`: duration ≥ 1 s, and for non-CJK words `2..=7`
/// characters.
pub fn apple_should_emphasize(text: &str, duration_ms: f32) -> bool {
    if duration_ms < APPLE_EMPHASIS_MIN_MS {
        return false;
    }
    if is_cjk(text) {
        return true;
    }
    let n = text.trim().chars().count();
    n > 1 && n <= APPLE_EMPHASIS_MAX_CHARS
}

/// AMLL `calculateEmphasizeParams`.
pub fn apple_emphasis_params(duration_ms: f32, is_last_word: bool) -> AppleEmphasis {
    let mut du = duration_ms.max(APPLE_EMPHASIS_MIN_MS);
    let mut amount = du / 2000.0;
    amount = if amount > 1.0 {
        amount.sqrt()
    } else {
        amount * amount * amount
    };
    amount *= 0.6;
    let mut blur = du / 3000.0;
    blur = if blur > 1.0 {
        blur.sqrt()
    } else {
        blur * blur * blur
    };
    blur *= 0.5;
    // The last word of the line gets a stronger performance.
    if is_last_word {
        amount *= 1.6;
        blur *= 1.5;
        du *= 1.2;
    }
    AppleEmphasis {
        duration_ms: du,
        amount: amount.min(1.2),
        blur: blur.min(0.8),
    }
}

/// Emphasis parameters for a word, or `None` when it does not qualify.
pub fn apple_emphasis_for(
    text: &str,
    start_ms: f32,
    end_ms: f32,
    is_last_word: bool,
) -> Option<AppleEmphasis> {
    let dur = (end_ms - start_ms).max(0.0);
    if apple_should_emphasize(text, dur) {
        Some(apple_emphasis_params(dur, is_last_word))
    } else {
        None
    }
}

/// AMLL emphasis pulse: rises with `bezier(0.2, 0.4, 0.58, 1)` over the
/// first half, falls with `1 - bezier(0.3, 0, 0.58, 1)` over the second.
pub fn apple_emphasis_easing(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        Easing::CubicBezier(0.2, 0.4, 0.58, 1.0).eval(x / 0.5)
    } else {
        1.0 - Easing::CubicBezier(0.3, 0.0, 0.58, 1.0).eval((x - 0.5) / 0.5)
    }
}

/// Start time of the emphasis of letter `index` among `count`: letters start
/// every `duration / 2.5 / count` ms, in a cascade from left to right.
pub fn apple_emphasis_char_start(
    word_start_ms: f32,
    duration_ms: f32,
    index: usize,
    count: usize,
) -> f32 {
    let n = count.max(1) as f32;
    word_start_ms + (duration_ms.max(APPLE_EMPHASIS_MIN_MS) / 2.5 / n) * index as f32
}

/// State of one letter of an emphasized word (`AMLL createEmphasizeAnimation`).
/// `char_start_ms` comes from [`apple_emphasis_char_start`]. Background vocals
/// double the float amplitude.
pub fn apple_emphasis_char(
    t_ms: f32,
    char_start_ms: f32,
    index: usize,
    count: usize,
    params: AppleEmphasis,
    is_bg: bool,
) -> AppleChar {
    let elapsed = t_ms - char_start_ms;
    let total = count.max(1) as f32;
    let idx = index as f32;
    // Glow / scale pulse: `fill: both`, so 0 before the start and at the end.
    let pulse = if elapsed <= 0.0 || elapsed >= params.duration_ms {
        0.0
    } else {
        apple_emphasis_easing(elapsed / params.duration_ms)
    };
    let scale = 1.0 + pulse * 0.1 * params.amount;
    let dx_em = -pulse * 0.03 * params.amount * (total / 2.0 - idx);
    let lift_em = pulse * 0.025 * params.amount;
    let glow_alpha = pulse * params.blur;
    let glow_radius_em = (params.blur * 0.3).min(0.3);
    // Float animation: 1.4 × the emphasis duration, `-(sin(x*pi)*0.05 + x*0.05)em`.
    let float_dur = params.duration_ms * 1.4;
    let fx = (elapsed / float_dur).clamp(0.0, 1.0);
    let amp = if is_bg { 2.0 } else { 1.0 };
    let float_em = amp * 0.05 * ((fx * std::f32::consts::PI).sin() + fx);
    AppleChar {
        scale,
        dx_em,
        lift_em,
        float_em,
        glow_alpha,
        glow_radius_em,
    }
}

/// Remaining highlight `1..0` of a line that stopped being active
/// `elapsed_ms` ago, over [`APPLE_LINE_EXIT_MS`].
pub fn exit_fade(elapsed_ms: f32) -> f32 {
    if elapsed_ms <= 0.0 {
        return 1.0;
    }
    if elapsed_ms >= APPLE_LINE_EXIT_MS {
        return 0.0;
    }
    (1.0 - Easing::EaseOut.eval(elapsed_ms / APPLE_LINE_EXIT_MS)).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Apple Music scrolling springs
// ---------------------------------------------------------------------------

/// Damped spring parameters (`F = -k x - c v`, mass `m`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
}

/// Mass of the vertical scroll spring (AMLL `posYSpringParams.mass`).
pub const APPLE_SCROLL_MASS: f32 = 0.9;
/// Slow spring used for seeks, interludes and the first/last line.
pub const APPLE_SCROLL_SLOW: SpringParams = SpringParams {
    mass: APPLE_SCROLL_MASS,
    stiffness: 90.0,
    damping: 15.0,
};
/// Medium spring used near the end of the song.
pub const APPLE_SCROLL_MEDIUM: SpringParams = SpringParams {
    mass: APPLE_SCROLL_MASS,
    stiffness: 140.0,
    damping: 22.0,
};
/// Fraction of the height where the active line is aligned (AMLL default).
pub const APPLE_SCROLL_TARGET: f32 = 0.35;

/// AMLL `getPosYSpringPolicy`: normal playback picks stiffness `170..220`
/// from the interval to the previous line, with damping `2.2 × sqrt(k)`;
/// interludes (and the first line) use the slow spring, the end of the song
/// the medium one. The renderer snaps directly on seeks.
pub fn apple_scroll_spring(
    interlude: bool,
    interval_ms: Option<f32>,
    is_end: bool,
) -> SpringParams {
    if interlude {
        return APPLE_SCROLL_SLOW;
    }
    if is_end {
        return APPLE_SCROLL_MEDIUM;
    }
    let Some(interval) = interval_ms else {
        return APPLE_SCROLL_SLOW;
    };
    if !interval.is_finite() {
        return APPLE_SCROLL_SLOW;
    }
    let clamped = interval.clamp(100.0, 800.0);
    let ratio = (1.0 - (clamped - 100.0) / 700.0).powf(0.2);
    let stiffness = 170.0 + ratio * 50.0;
    let damping = stiffness.sqrt() * 2.2;
    SpringParams {
        mass: APPLE_SCROLL_MASS,
        stiffness,
        damping,
    }
}

/// Advance a damped spring toward `target` by `dt_ms` (semi-implicit Euler
/// with 2 ms substeps). Snaps to rest when close enough.
pub fn spring_step(pos: &mut f32, vel: &mut f32, target: f32, p: SpringParams, dt_ms: f32) {
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return;
    }
    if (target - *pos).abs() < 0.02 && vel.abs() < 0.5 {
        *pos = target;
        *vel = 0.0;
        return;
    }
    let total = (dt_ms / 1000.0).clamp(0.0, 0.1);
    let steps = ((total / 0.002).ceil() as usize).clamp(1, 50);
    let h = total / steps as f32;
    let k = p.stiffness.max(1.0);
    let m = p.mass.max(0.05);
    let c = p.damping.max(0.0);
    for _ in 0..steps {
        let a = (-k * (*pos - target) - c * *vel) / m;
        *vel += a * h;
        *pos += *vel * h;
    }
    if (*pos - target).abs() < 0.02 && vel.abs() < 0.5 {
        *pos = target;
        *vel = 0.0;
    }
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
    fn focus_values_follow_apple_music() {
        let cfg = FocusConfig::default();
        let l0 = cfg.look(0.0, 40.0);
        assert!((l0.opacity - 1.0).abs() < 1e-4);
        assert_eq!(l0.blur_px, 0.0);
        assert!((l0.scale - 1.0).abs() < 1e-4);
        // Next line: 60 %, 1 px blur, 97 % scale.
        let l1 = cfg.look(1.0, 40.0);
        assert!((l1.opacity - 0.60).abs() < 1e-2, "op1={}", l1.opacity);
        assert!((l1.blur_px - 1.0).abs() < 0.05, "blur1={}", l1.blur_px);
        assert!((l1.scale - 0.97).abs() < 1e-4);
        // Blur grows to 5 px and holds; scale stays 97 %; opacity holds the last value.
        let l5 = cfg.look(5.0, 40.0);
        assert!((l5.blur_px - 5.0).abs() < 0.05);
        let l9 = cfg.look(9.0, 40.0);
        assert!((l9.opacity - 0.14).abs() < 1e-3);
        assert!((l9.scale - 0.97).abs() < 1e-4);
        // Monotonic fade with distance.
        let mut prev = 2.0;
        for i in 0..=10 {
            let o = cfg.look(i as f32 * 0.5, 40.0).opacity;
            assert!(o <= prev + 1e-4);
            prev = o;
        }
        // Blur scales with the font size.
        let big = cfg.look(1.0, 80.0);
        assert!((big.blur_px - 2.0).abs() < 0.05);
    }

    #[test]
    fn sweep_progress_and_feather() {
        assert_eq!(apple_sweep_progress(999.0, 1000.0, 2000.0), 0.0);
        assert_eq!(apple_sweep_progress(1000.0, 1000.0, 2000.0), 0.0);
        assert!((apple_sweep_progress(1500.0, 1000.0, 2000.0) - 0.5).abs() < 1e-4);
        assert_eq!(apple_sweep_progress(2000.0, 1000.0, 2000.0), 1.0);
        assert_eq!(apple_sweep_progress(5000.0, 1000.0, 2000.0), 1.0);
        // Zero-length unit switches on at its start.
        assert_eq!(apple_sweep_progress(999.0, 1000.0, 1000.0), 0.0);
        assert_eq!(apple_sweep_progress(1000.0, 1000.0, 1000.0), 1.0);
        // Feather travels from fully unsung to fully sung across a 100px word.
        let (_, b1) = apple_sweep_bounds(200.0, 300.0, 20.0, 0.0);
        assert!(b1 <= 200.0 + 1e-3, "nothing lit at start: b1={b1}");
        let (a, b) = apple_sweep_bounds(200.0, 300.0, 20.0, 0.5);
        assert!((b - a - 20.0).abs() < 1e-3, "feather width");
        assert!(a > 200.0 && b < 300.0);
        let (b0, _) = apple_sweep_bounds(200.0, 300.0, 20.0, 1.0);
        assert!(b0 >= 300.0 - 1e-3, "all lit at end: b0={b0}");
    }

    #[test]
    fn word_float_rises_and_stays() {
        assert_eq!(apple_word_float(900.0, 1000.0, 1400.0), 0.0);
        assert_eq!(apple_word_float(1000.0, 1000.0, 1400.0), 0.0);
        let mid = apple_word_float(1500.0, 1000.0, 1400.0);
        assert!(mid > 0.0 && mid < APPLE_WORD_LIFT_EM, "mid={mid}");
        // Short words float over at least 1 s.
        let early = apple_word_float(1500.0, 1000.0, 1200.0);
        assert!(early > 0.0 && early < APPLE_WORD_LIFT_EM);
        assert_eq!(apple_word_float(2000.0, 1000.0, 1200.0), APPLE_WORD_LIFT_EM);
        assert_eq!(apple_word_float(9000.0, 1000.0, 1200.0), APPLE_WORD_LIFT_EM);
    }

    #[test]
    fn syllable_weights_and_line_windows() {
        assert_eq!(syllable_weight("hello"), 2.0);
        assert_eq!(syllable_weight("world"), 1.0);
        assert_eq!(syllable_weight("beautiful"), 3.0);
        assert_eq!(syllable_weight("strengths"), 1.0);
        assert_eq!(syllable_weight("さくら"), 3.0);
        assert!(syllable_weight("...") >= 1.0);
        assert!(syllable_weight("") >= 1.0);
        // Equal weights spread evenly over [start, end].
        let w = apple_line_word_windows(&[1.0, 1.0, 1.0, 1.0], 1000.0, 5000.0);
        assert_eq!(w.len(), 4);
        assert!((w[0].0 - 1000.0).abs() < 1e-3);
        assert!((w[0].1 - 2000.0).abs() < 1e-3);
        assert!((w[2].0 - 3000.0).abs() < 1e-3);
        assert!((w[3].1 - 5000.0).abs() < 1e-3);
        // Longer words get a longer window.
        let w = apple_line_word_windows(&[1.0, 3.0], 0.0, 4000.0);
        assert!((w[0].1 - 1000.0).abs() < 1e-3);
        assert!((w[1].0 - 1000.0).abs() < 1e-3);
        // Unknown line duration: nominal 320 ms per word.
        let w = apple_line_word_windows(&[1.0, 1.0], 0.0, 0.0);
        assert!((w[0].1 - 320.0).abs() < 1e-3);
        assert!((w[1].1 - 640.0).abs() < 1e-3);
        assert!(apple_line_word_windows(&[], 0.0, 1000.0).is_empty());
    }

    #[test]
    fn emphasis_eligibility_follows_amll() {
        // Held word, 2 to 7 letters.
        assert!(apple_should_emphasize("hello", 1000.0));
        assert!(apple_should_emphasize("stay", 1800.0));
        // Too short, too brief, single letter, too long.
        assert!(!apple_should_emphasize("hello", 999.0));
        assert!(!apple_should_emphasize("a", 1800.0));
        assert!(!apple_should_emphasize("wonderful", 1800.0));
        // CJK words of any length qualify from 1 s.
        assert!(apple_should_emphasize("さくら", 1200.0));
        assert!(apple_should_emphasize("ありがとうございます", 1500.0));
        assert!(!apple_should_emphasize("さくら", 900.0));
        assert!(apple_emphasis_for("stay", 1000.0, 2200.0, false).is_some());
        assert!(apple_emphasis_for("stay", 1000.0, 1500.0, false).is_none());
    }

    #[test]
    fn emphasis_params_match_amll_formula() {
        // du = 1200: amount = (0.6)^3 * 0.6, blur = (0.4)^3 * 0.5.
        let p = apple_emphasis_params(1200.0, false);
        assert_eq!(p.duration_ms, 1200.0);
        assert!((p.amount - 0.1296).abs() < 1e-3, "amount={}", p.amount);
        assert!((p.blur - 0.032).abs() < 1e-3, "blur={}", p.blur);
        // Minimum duration is 1 s even for shorter inputs.
        let p = apple_emphasis_params(200.0, false);
        assert_eq!(p.duration_ms, 1000.0);
        // Last word: ×1.6 amount, ×1.5 blur, ×1.2 duration.
        let p = apple_emphasis_params(1200.0, true);
        assert!((p.duration_ms - 1440.0).abs() < 1e-3);
        assert!(
            (p.amount - 0.1296 * 1.6).abs() < 2e-3,
            "amount={}",
            p.amount
        );
        assert!((p.blur - 0.032 * 1.5).abs() < 2e-3, "blur={}", p.blur);
        // Clamps at amount 1.2 and blur 0.8.
        let p = apple_emphasis_params(6000.0, true);
        assert_eq!(p.amount, 1.2);
        assert_eq!(p.blur, 0.8);
        assert!((p.duration_ms - 7200.0).abs() < 1e-3);
    }

    #[test]
    fn emphasis_char_pulse_and_float() {
        let p = apple_emphasis_params(2000.0, false);
        // Pulse rises to 1 at half the duration: bezier(0.2,0.4,0.58,1)(1) = 1.
        assert!((apple_emphasis_easing(0.0)).abs() < 1e-4);
        assert!((apple_emphasis_easing(0.5) - 1.0).abs() < 1e-3);
        assert!(apple_emphasis_easing(1.0).abs() < 1e-3);
        assert!(apple_emphasis_easing(0.25) > 0.0 && apple_emphasis_easing(0.25) < 1.0);
        assert!(apple_emphasis_easing(0.75) > 0.0 && apple_emphasis_easing(0.75) < 1.0);
        // Before the start: at rest.
        let c = apple_emphasis_char(900.0, 1000.0, 0, 4, p, false);
        assert_eq!((c.scale, c.glow_alpha, c.float_em), (1.0, 0.0, 0.0));
        // At the pulse peak (half of du): full scale/glow/lift.
        let c = apple_emphasis_char(1000.0 + p.duration_ms * 0.5, 1000.0, 0, 4, p, false);
        assert!(
            (c.scale - (1.0 + 0.1 * p.amount)).abs() < 2e-3,
            "scale={}",
            c.scale
        );
        assert!((c.glow_alpha - p.blur).abs() < 1e-3);
        assert!((c.lift_em - 0.025 * p.amount).abs() < 1e-4);
        assert!((c.glow_radius_em - (p.blur * 0.3).min(0.3)).abs() < 1e-4);
        // Letters spread away from the centre: left ones move left, right
        // ones move right (AMLL pushes the word's characters apart).
        assert!(c.dx_em < 0.0);
        let c_last = apple_emphasis_char(1000.0 + p.duration_ms * 0.5, 1000.0, 3, 4, p, false);
        assert!(c_last.dx_em > 0.0);
        // The push decreases from left to right (AMLL formula, total/2 - index).
        let c_mid = apple_emphasis_char(1000.0 + p.duration_ms * 0.5, 1000.0, 1, 4, p, false);
        assert!(c.dx_em < c_mid.dx_em && c_mid.dx_em < c_last.dx_em);
        // After the float ends the letter stays raised by 0.05em, glow is gone.
        let far = 1000.0 + p.duration_ms * 1.4 + 500.0;
        let c = apple_emphasis_char(far, 1000.0, 0, 4, p, false);
        assert!(c.glow_alpha.abs() < 1e-4);
        assert!(c.scale - 1.0 < 1e-4);
        assert!((c.float_em - 0.05).abs() < 1e-3, "float={}", c.float_em);
        // Background vocals double the float amplitude.
        let c_bg = apple_emphasis_char(far, 1000.0, 0, 4, p, true);
        assert!((c_bg.float_em - 0.10).abs() < 1e-3);
        // Characters start in a staggered cascade: du / 2.5 / n apart.
        let s0 = apple_emphasis_char_start(1000.0, 2000.0, 0, 4);
        let s1 = apple_emphasis_char_start(1000.0, 2000.0, 1, 4);
        assert!((s0 - 1000.0).abs() < 1e-3);
        assert!((s1 - s0 - 2000.0 / 2.5 / 4.0).abs() < 1e-3);
    }

    #[test]
    fn line_exit_fade_runs_to_zero() {
        assert_eq!(exit_fade(0.0), 1.0);
        assert!(exit_fade(100.0) > 0.2 && exit_fade(100.0) < 1.0);
        assert_eq!(exit_fade(APPLE_LINE_EXIT_MS), 0.0);
        assert_eq!(exit_fade(2000.0), 0.0);
    }

    #[test]
    fn scroll_spring_policy_matches_amll() {
        // Interval 100 ms -> fastest normal spring (220), 800 ms -> 170.
        let fast = apple_scroll_spring(false, Some(100.0), false);
        assert!(
            (fast.stiffness - 220.0).abs() < 1e-2,
            "k={}",
            fast.stiffness
        );
        assert!((fast.damping - 220.0f32.sqrt() * 2.2).abs() < 1e-2);
        assert_eq!(fast.mass, 0.9);
        let slow = apple_scroll_spring(false, Some(800.0), false);
        assert!((slow.stiffness - 170.0).abs() < 1e-2);
        // Intervals outside 100..800 are clamped.
        assert_eq!(apple_scroll_spring(false, Some(20.0), false), fast);
        assert_eq!(apple_scroll_spring(false, Some(5000.0), false), slow);
        // Interlude or no interval -> slow spring; end -> medium.
        assert_eq!(
            apple_scroll_spring(true, Some(200.0), false),
            APPLE_SCROLL_SLOW
        );
        assert_eq!(apple_scroll_spring(false, None, false), APPLE_SCROLL_SLOW);
        assert_eq!(
            apple_scroll_spring(false, Some(200.0), true),
            APPLE_SCROLL_MEDIUM
        );
    }

    #[test]
    fn spring_step_converges_without_large_overshoot() {
        // Normal playback spring: 0 -> 100 px.
        let p = apple_scroll_spring(false, Some(400.0), false);
        let mut pos = 0.0f32;
        let mut vel = 0.0f32;
        let mut max_pos = 0.0f32;
        for _ in 0..200 {
            spring_step(&mut pos, &mut vel, 100.0, p, 16.0);
            max_pos = max_pos.max(pos);
        }
        assert!((pos - 100.0).abs() < 0.05, "pos={pos}");
        assert!(vel.abs() < 0.5, "vel={vel}");
        assert!(
            max_pos < 101.0,
            "normal spring barely overshoots: {max_pos}"
        );
        // Slow spring still converges after 3 s.
        let mut pos = 0.0f32;
        let mut vel = 0.0f32;
        for _ in 0..200 {
            spring_step(&mut pos, &mut vel, -40.0, APPLE_SCROLL_SLOW, 16.0);
        }
        assert!((pos + 40.0).abs() < 0.05, "pos={pos}");
        // Large frame gaps are clamped, no explosion.
        let mut pos = 0.0f32;
        let mut vel = 0.0f32;
        spring_step(&mut pos, &mut vel, 50.0, p, 10_000.0);
        assert!(pos.is_finite() && vel.is_finite());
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
