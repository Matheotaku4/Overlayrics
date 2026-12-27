//! Animation math for the lyrics overlay: the Better Lyrics default theme
//! (default preset) and the Apple Music style (optional preset).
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
//!
//! Apple Music values come from AMLL, the most detailed public recreation of
//! that animation:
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

use crate::config::AnimationStyle;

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

/// Blur level cap, in pixels at the 40 px reference font (AMLL clamps the
/// CSS blur to 5 px).
pub const APPLE_BLUR_MAX_PX: f32 = 5.0;

impl FocusConfig {
    /// Apple Music focus (AMLL/Apple preview): dimmer and blurrier lines
    /// around the active one, all at 97 % scale.
    pub fn apple_music() -> Self {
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

    /// Better Lyrics focus: opacity `1 0.9 0.73 0.48 0.25`, blur
    /// `0 0 0 0.4px 1px`, resting scale `0.95` (current engine default) and
    /// active scale `1.0`.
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

    /// Focus table for the selected animation engine.
    pub fn for_animation(style: AnimationStyle) -> Self {
        match style {
            AnimationStyle::BetterLyrics => Self::better_lyrics(),
            AnimationStyle::AppleMusic => Self::apple_music(),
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

/// Fraction of the view height where the active line is aligned for the
/// selected animation engine (Apple Music 0.35, Better Lyrics 0.37).
pub fn scroll_target(style: AnimationStyle) -> f32 {
    match style {
        AnimationStyle::BetterLyrics => SCROLL_TARGET,
        AnimationStyle::AppleMusic => APPLE_SCROLL_TARGET,
    }
}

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
// Better Lyrics animation (default preset)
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
    fn focus_values_follow_apple_music() {
        let cfg = FocusConfig::apple_music();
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
    fn focus_config_follows_animation_style() {
        let bl = FocusConfig::for_animation(AnimationStyle::BetterLyrics);
        let apple = FocusConfig::for_animation(AnimationStyle::AppleMusic);
        assert!((bl.look(1.0, 40.0).opacity - 0.9).abs() < 1e-3);
        assert!((apple.look(1.0, 40.0).opacity - 0.6).abs() < 1e-2);
        assert_ne!(bl.scale, apple.scale);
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
        // Better Lyrics fades out over 500ms, longer than Apple Music's 400ms.
        assert!(fade_out(450.0) > 0.0);
        assert_eq!(exit_fade(450.0), 0.0);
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
