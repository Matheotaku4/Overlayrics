//! Better Lyrics animation constants.
//!
//! Source: Better Lyrics `v3.2.0.3` (tag `v3.2.0.3-canary`, commit
//! `76e6475addd763ec7834ba63b13d483b908a0705`) and the Braccato DOM / Web
//! Animations engine, package `packages/core` `1.22.0` (commit
//! `b5b9571e7d8a8d72f705a38e18c285175c30b3ed`). Every value below is copied
//! from that engine; see `docs/ANIMATION_REFERENCE.md` for the file and line of
//! each one.

// -- Line focus and scale (`engine/animationConfig.ts`, `engine/lineAnimations.ts`)
/// Duration of the active-line scale transition (`--blyrics-scale-transition-duration`).
pub const LINE_SCALE_MS: f32 = 166.0;
/// Resting scale of a non-active line (`--blyrics-scale`).
pub const BL_REST_SCALE: f32 = 0.95;
/// Active line scale (`--blyrics-active-scale`).
pub const BL_ACTIVE_SCALE: f32 = 1.0;
/// Easing of the line entrance and exit scale transitions.
pub const LINE_EASING: EasingKind = EasingKind::Ease;

// -- Highlight fade (`engine/animationConfig.ts`)
/// Fade-in of a line-synced word highlight (`0.33s`).
pub const HIGHLIGHT_FADE_IN_MS: f32 = 330.0;
/// Fade-out of a highlight when its word or line stops being active (`0.5s`).
pub const HIGHLIGHT_FADE_OUT_MS: f32 = 500.0;
/// Easing of both highlight fades.
pub const HIGHLIGHT_FADE_EASING: EasingKind = EasingKind::Ease;
/// Delay between two consecutive line-synced word highlights.
pub const LINE_SYNCED_WORD_DELAY_MS: f32 = 50.0;

// -- Sweep (`engine/animationConfig.ts`, `engine/wordAnimations.ts`, `engine/sweepPlans.ts`)
/// The sweep starts `10%` of the word duration before the word starts (`blyrics-swipe-lead-ratio`).
pub const SWIPE_LEAD_RATIO: f32 = 0.1;
/// The sweep lasts `1.6×` the word duration (`blyrics-swipe-duration-ratio`).
pub const SWIPE_DURATION_RATIO: f32 = 1.6;
/// Start stop of the sweep at progress 0, in word widths (`--blyrics-highlight-swipe-start-from`).
pub const SWIPE_START_FROM: f32 = -0.2;
/// End stop of the sweep at progress 0 (`--blyrics-highlight-swipe-end-from`).
pub const SWIPE_END_FROM: f32 = -0.1;
/// Start stop of the sweep at progress 1 (`--blyrics-highlight-swipe-start-to`).
pub const SWIPE_START_TO: f32 = 1.4;
/// End stop of the sweep at progress 1 (`--blyrics-highlight-swipe-end-to`).
pub const SWIPE_END_TO: f32 = 1.5;
/// Soft edge width in word widths: `endTo - startTo = 0.1`.
pub const SWIPE_FEATHER: f32 = SWIPE_END_TO - SWIPE_START_TO;
/// Resting place of a cell's mask edge, in cell widths (`SWEEP_REST`, `engine/sweepPlans.ts`).
pub const SWEEP_REST: f32 = 1.5;

// -- Glow (`engine/animationConfig.ts`, `styles/variables.css`, `engine/glow.ts`)
/// Glow colour: white at alpha `0.5` (`--blyrics-glow-color`).
pub const GLOW_COLOR_ALPHA: f32 = 0.5;
/// Initial glow radius `0.8rem` on the `3rem` lyric font, in em of the font.
pub const GLOW_RADIUS_FROM_EM: f32 = 0.8 / 3.0;
/// Final glow radius, in em.
pub const GLOW_RADIUS_TO_EM: f32 = 0.0;
/// Glow duration is `max(1.2 s, 1.2 × word duration)`.
pub const GLOW_MIN_MS: f32 = 1200.0;
pub const GLOW_DURATION_RATIO: f32 = 1.2;
/// Easing of the glow radius.
pub const GLOW_EASING: EasingKind = EasingKind::Ease;

// -- Word wobble (`engine/animationConfig.ts`, `engine/wordAnimations.ts`)
pub const WOBBLE_MS: f32 = 1000.0;
/// Word wobble timing easing (`--blyrics-word-wobble-easing: ease`).
pub const WOBBLE_EASING: EasingKind = EasingKind::Ease;
/// Easing of the peak-to-settle segment (`--blyrics-word-wobble-peak-easing`).
pub const WOBBLE_PEAK_EASING: EasingKind = EasingKind::EaseInOut;
/// Offset of the peak keyframe (`--blyrics-word-wobble-peak-offset`).
pub const WOBBLE_PEAK_OFFSET: f32 = 0.125;
/// Offset of the settle keyframe (`--blyrics-word-wobble-settle-offset`).
pub const WOBBLE_SETTLE_OFFSET: f32 = 0.75;
/// Peak translation, in em (`translateX(0.05em)`).
pub const WOBBLE_TRANSLATE_EM: f32 = 0.05;
/// Peak horizontal scale (`scaleX(1.025)`).
pub const WOBBLE_SCALE_X: f32 = 1.025;

// -- Letter wave (`engine/animationConfig.ts`, `engine/letterPlans.ts`)
/// Wave duration (`--blyrics-letter-wave-duration: 0.9s`).
pub const LETTER_WAVE_DURATION_MS: f32 = 900.0;
/// The crest of the wave is reached at `40%` (`LETTER_WAVE_CREST_OFFSET`).
pub const LETTER_WAVE_CREST_OFFSET: f32 = 0.4;
/// Crest translation, in em (`translateY(-0.06em)`, engine default).
pub const LETTER_LIFT_EM: f32 = 0.06;
/// Settled translation, in em (`translateY(-0.05em)`).
pub const LETTER_LIFT_SETTLE_EM: f32 = 0.05;
/// Crest scale of a long word (`scale(1.08)`).
pub const LETTER_WAVE_EMPHASIS: f32 = 1.08;
/// Easing of the rise (`--blyrics-letter-wave-rise-easing: ease-in-out`).
pub const LETTER_WAVE_RISE_EASING: EasingKind = EasingKind::EaseInOut;
/// Easing of the fall (`--blyrics-letter-wave-fall-easing: ease-in-out`).
pub const LETTER_WAVE_FALL_EASING: EasingKind = EasingKind::EaseInOut;
/// A word held longer than `1500 ms` gets `data-long-word`
/// (`blyrics-long-word-threshold`, `inject.ts`).
pub const LONG_NOTE_MS: f32 = 1500.0;

// -- Scroll (`engine/lineScroll.ts`, `engine/lineScrollStyle.ts`, `engine/autoScroll.ts`)
/// Shared scroll curve: `cubic-bezier(0.86, 0, 0.2, 1)`.
pub const SCROLL_EASE: Easing = Easing::CubicBezier(0.86, 0.0, 0.2, 1.0);
/// Scroll durations (ms) from `engine/lineScrollStyle.ts`.
pub const SCROLL_BASE_MS: f32 = 750.0;
pub const SCROLL_ABOVE_PER_LINE_MS: f32 = 20.0;
pub const SCROLL_ABOVE_MAX_LINES: f32 = 6.0;
pub const SCROLL_BELOW_LOG_MS: f32 = 80.0;
pub const SCROLL_BELOW_PER_LINE_MS: f32 = 20.0;
/// Default lookahead (`blyrics-early-scroll-consider-s`).
pub const EARLY_SCROLL_CONSIDER_S: f32 = 0.54;
/// A line ending within this delay no longer joins the scroll group
/// (`blyrics-lyric-ending-threshold-s`).
pub const LYRIC_ENDING_THRESHOLD_S: f32 = 0.5;
/// A scroll smaller than this many pixels is ignored.
pub const SCROLL_DEADBAND_PX: f32 = 2.0;
/// A scroll is planned this long before the lead line starts.
pub const SCROLL_PREPARE_LEAD_MS: f32 = 120.0;
/// Target ratio of the lead line in the viewport (`blyrics-target-scroll-pos-ratio: 0.37`).
pub const SCROLL_TARGET_RATIO: f32 = 0.37;
/// Target ratio used by the side panel style in Overlayrics.
pub const PANEL_TARGET_RATIO: f32 = 0.40;

// -- Focus lists (`tooling/fixtures/themes/MaterialPulse.rics`, the default focus
// program; see docs/ANIMATION_REFERENCE.md)
/// Opacity of the sung line, then 1, 2, 3, 4… lines away.
pub const FOCUS_OPACITY: [f32; 5] = [1.0, 0.9, 0.73, 0.48, 0.25];
/// Blur (px at the reference font size) of the sung line, then 1, 2, 3, 4… lines away.
pub const FOCUS_BLUR: [f32; 5] = [0.0, 0.0, 0.0, 0.4, 1.0];
/// Opacity list on the already-sung side (`focus { before { opacity: … } }`).
pub const FOCUS_OPACITY_BEFORE: [f32; 4] = [1.0, 0.78, 0.45, 0.21];
/// Font size the blur list is expressed at; blur values scale with the real font size.
pub const FOCUS_BLUR_REF_FONT_PX: f32 = 40.0;
/// Blur cap used by Overlayrics for readability.
pub const FOCUS_BLUR_MAX_PX: f32 = 6.25;
/// Interpolation curve of the focus lists between whole distances (theme
/// `focus { easing: ease-in-out; }`) and of the focus transitions.
pub const FOCUS_EASING: EasingKind = EasingKind::EaseInOut;
/// Duration of the focus opacity and blur transitions when the active line
/// changes: the default theme's line `transition: 360ms`.
pub const FOCUS_TRANSITION_MS: f32 = 360.0;
/// Lookahead of the scroll focus, in milliseconds
/// (`blyrics-early-scroll-consider-s: 0.54`).
pub const EARLY_SCROLL_CONSIDER_MS: f32 = EARLY_SCROLL_CONSIDER_S * 1000.0;
/// A line ending within this delay leaves the scroll group
/// (`blyrics-lyric-ending-threshold-s: 0.5`).
pub const LYRIC_ENDING_THRESHOLD_MS: f32 = LYRIC_ENDING_THRESHOLD_S * 1000.0;
/// Scroll focus runs this far ahead of the lyric time
/// (`--blyrics-scroll-timing-offset: 0.5s`).
pub const SCROLL_TIMING_OFFSET_MS: f32 = 500.0;

// -- Focus enum used in `const` contexts (keeps the module free of const fn limits).
use super::Easing;

/// Plain easing kinds usable in constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EasingKind {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl EasingKind {
    pub const fn easing(self) -> Easing {
        match self {
            EasingKind::Linear => Easing::Linear,
            EasingKind::Ease => Easing::Ease,
            EasingKind::EaseIn => Easing::EaseIn,
            EasingKind::EaseOut => Easing::EaseOut,
            EasingKind::EaseInOut => Easing::EaseInOut,
        }
    }
}

// -- Instrumental dots (kept from the existing Overlayrics renderer).
/// Period of the three instrumental dots.
pub const INSTRUMENTAL_PERIOD_MS: f32 = 1100.0;
