//! Word and letter effects of the Better Lyrics DOM engine: sweep, glow,
//! wobble, letter wave and highlight fades.

use super::constants::*;
use super::Easing;

/// State of a timed part relative to the current time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartState {
    Upcoming,
    Active,
    Past,
}

/// Highlight state of a timed part.
pub fn part_state(t_ms: u64, start_ms: u64, end_ms: u64) -> PartState {
    if t_ms < start_ms {
        PartState::Upcoming
    } else if t_ms >= end_ms {
        PartState::Past
    } else {
        PartState::Active
    }
}

/// Linear progress `0..1` of a word sweep.
///
/// The sweep starts `SWIPE_LEAD_RATIO` of the duration early and lasts
/// `SWIPE_DURATION_RATIO` times the duration. A zero-duration word snaps to
/// the end at its start time (Web Animations fill semantics).
pub fn sweep_progress(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    let duration = (end_ms - start_ms).max(0.0);
    if duration <= 0.0 {
        return if t_ms >= start_ms { 1.0 } else { 0.0 };
    }
    let swipe = duration * SWIPE_DURATION_RATIO;
    ((t_ms - start_ms + duration * SWIPE_LEAD_RATIO) / swipe).clamp(0.0, 1.0)
}

/// The two edges of the soft sweep boundary at `t_ms`, in word widths.
///
/// `start` is where the lit side ends (everything left of it is lit), `end`
/// is where the unlit side starts. Both move linearly from
/// `(-0.2, -0.1)` to `(1.4, 1.5)`, so the soft edge is always `0.1` wide.
pub fn sweep_edges(t_ms: f32, start_ms: f32, end_ms: f32) -> (f32, f32) {
    let p = sweep_progress(t_ms, start_ms, end_ms);
    let e0 = SWIPE_START_FROM + (SWIPE_START_TO - SWIPE_START_FROM) * p;
    let e1 = SWIPE_END_FROM + (SWIPE_END_TO - SWIPE_END_FROM) * p;
    (e0, e1)
}

/// Lit amount `0..1` of a fragment at `x` (word widths, `0` = word start,
/// `1` = word end) for sweep edges `(e0, e1)`.
///
/// This is the exact CSS mask of the DOM engine: a linear gradient from
/// opaque at `e0` to transparent at `e1` over a `0.1` word-width feather.
/// RTL text mirrors `x` (`x = 1 - x`).
pub fn sweep_lit(x: f32, e0: f32, e1: f32) -> f32 {
    if e1 <= e0 {
        return if x <= e0 { 1.0 } else { 0.0 };
    }
    (1.0 - (x - e0) / (e1 - e0)).clamp(0.0, 1.0)
}

/// Same mask in a wrapped-word cell. `(start, width)` is the cell span in
/// word widths. Returns the cell-local edges `(e0, e1)` for [`sweep_lit`]
/// with `x` in cell widths. Mirrors `planCellSweep` in `sweepPlans.ts`: the
/// cell is fully lit once the sweep start stop passes `SWEEP_REST` (1.5) cell
/// widths, leaving room for the glow halo.
pub fn cell_sweep_edges(
    e0: f32,
    e1: f32,
    span_start: f32,
    span_width: f32,
    rtl: bool,
) -> (f32, f32) {
    if span_width <= 0.0 {
        return (e0, e1);
    }
    // Soft edge width in the cell's own widths (`cellFade`).
    let fade = (e1 - e0).max(0.0) / span_width;
    // `planCellSweep`: the start stop runs from (startFrom - span.start) /
    // span.width to (startTo - span.start) / span.width and is clamped to
    // [-fade, SWEEP_REST] in the cell's widths.
    let start = ((e0 - span_start) / span_width).clamp(-fade, SWEEP_REST);
    let end = (start + fade).clamp(-fade, SWEEP_REST);
    if rtl {
        // Mirrored cell: the lit side comes from the right.
        (1.0 - end, 1.0 - start)
    } else {
        (start, end)
    }
}

/// Highlight fade-in of a line-synced word: `330 ms ease`.
pub fn fade_in(t_ms: f32, start_ms: f32) -> f32 {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 {
        return 0.0;
    }
    Easing::Ease
        .eval(elapsed / HIGHLIGHT_FADE_IN_MS)
        .clamp(0.0, 1.0)
}

/// Remaining highlight `1..0` of a highlight that stopped being active
/// `elapsed_ms` ago: `500 ms ease`, landing on 0 at the end.
pub fn fade_out(elapsed_ms: f32) -> f32 {
    if elapsed_ms <= 0.0 {
        return 1.0;
    }
    if elapsed_ms >= HIGHLIGHT_FADE_OUT_MS {
        return 0.0;
    }
    (1.0 - Easing::Ease.eval(elapsed_ms / HIGHLIGHT_FADE_OUT_MS)).clamp(0.0, 1.0)
}

/// Duration of a word's glow: `max(1.2 s, 1.2 × word duration)`.
pub fn glow_duration_ms(start_ms: f32, end_ms: f32) -> f32 {
    let duration = (end_ms - start_ms).max(0.0);
    (duration * GLOW_DURATION_RATIO).max(GLOW_MIN_MS)
}

/// Glow radius in em of the font at `t_ms`: falls from `0.8rem` (`0.8/3 em`)
/// to `0` with `ease` over [`glow_duration_ms`]. Before the word starts the
/// radius is the initial one; after the glow duration it is zero.
pub fn glow_radius_em(t_ms: f32, start_ms: f32, end_ms: f32) -> f32 {
    let duration = glow_duration_ms(start_ms, end_ms);
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 {
        return GLOW_RADIUS_FROM_EM;
    }
    if elapsed >= duration {
        return GLOW_RADIUS_TO_EM;
    }
    let k = Easing::Ease.eval(elapsed / duration);
    GLOW_RADIUS_FROM_EM + (GLOW_RADIUS_TO_EM - GLOW_RADIUS_FROM_EM) * k
}

/// Glow radius in physical pixels for a font of `font_px` pixels.
pub fn glow_radius_px(t_ms: f32, start_ms: f32, end_ms: f32, font_px: f32) -> f32 {
    glow_radius_em(t_ms, start_ms, end_ms) * font_px
}

/// Word wobble at `t_ms` for a word whose highlight started at `start_ms`:
/// returns `(translate_x_em, scale_x)`.
///
/// Keyframes (Web Animations, timing easing `ease`, duration `1 s`):
/// `0: scaleX(1)` · `0.125: translateX(0.05em) scaleX(1.025)` (segment easing
/// `ease-in-out`) · `0.75: translateX(0) scaleX(1)` · `1: scaleX(1)`.
/// The offset of each keyframe is compared against the eased overall
/// progress, exactly as Blink does.
pub fn wobble(t_ms: f32, start_ms: f32) -> (f32, f32) {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 || elapsed >= WOBBLE_MS {
        return (0.0, 1.0);
    }
    let p = WOBBLE_EASING.easing().eval(elapsed / WOBBLE_MS);
    if p < WOBBLE_PEAK_OFFSET {
        let k = p / WOBBLE_PEAK_OFFSET;
        (WOBBLE_TRANSLATE_EM * k, 1.0 + (WOBBLE_SCALE_X - 1.0) * k)
    } else if p < WOBBLE_SETTLE_OFFSET {
        let k = WOBBLE_PEAK_EASING
            .easing()
            .eval((p - WOBBLE_PEAK_OFFSET) / (WOBBLE_SETTLE_OFFSET - WOBBLE_PEAK_OFFSET));
        let inv = 1.0 - k;
        (
            WOBBLE_TRANSLATE_EM * inv,
            1.0 + (WOBBLE_SCALE_X - 1.0) * inv,
        )
    } else {
        // Last segment: settle -> scaleX(1); the end value is the identity.
        (0.0, 1.0)
    }
}

/// Timing of one letter's wave: delay from the word start and duration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LetterWaveTiming {
    pub delay_ms: f32,
    pub duration_ms: f32,
}

/// Plans the per-letter wave of a word (`planLetterWave` in `letterPlans.ts`).
///
/// With the linear swipe ramp, each letter's window is the time during which
/// the sweep crosses it: the letter starts lighting when the sweep's end stop
/// reaches its left edge and finishes when the start stop reaches its right
/// edge. A letter gets at least the rise time (`40%` of the wave) to float;
/// slow sweeps stretch the wave, fast ones keep the nominal `0.9 s`.
/// Without a usable swipe window, letters spread evenly over the word.
pub fn plan_letter_wave(
    letter_count: usize,
    word_duration_ms: f32,
    swipe_duration_ms: f32,
    swipe_lead_ms: f32,
    float_duration_ms: f32,
) -> Vec<LetterWaveTiming> {
    if letter_count == 0 {
        return Vec::new();
    }
    let valid = swipe_duration_ms > 0.0
        && SWIPE_START_TO > SWIPE_START_FROM
        && SWIPE_END_TO > SWIPE_END_FROM
        && float_duration_ms > 0.0;
    if !valid {
        return (0..letter_count)
            .map(|i| LetterWaveTiming {
                delay_ms: (word_duration_ms.max(0.0) * i as f32) / letter_count as f32,
                duration_ms: float_duration_ms,
            })
            .collect();
    }
    let time_when_end_reaches =
        |v: f32| swipe_duration_ms * (v - SWIPE_END_FROM) / (SWIPE_END_TO - SWIPE_END_FROM);
    let time_when_start_reaches =
        |v: f32| swipe_duration_ms * (v - SWIPE_START_FROM) / (SWIPE_START_TO - SWIPE_START_FROM);
    let rise_ms = float_duration_ms * LETTER_WAVE_CREST_OFFSET;
    let mut out = Vec::with_capacity(letter_count);
    let n = letter_count as f32;
    for i in 0..letter_count {
        let begin = time_when_end_reaches(i as f32 / n).clamp(0.0, swipe_duration_ms);
        let finish = time_when_start_reaches((i as f32 + 1.0) / n).clamp(0.0, swipe_duration_ms);
        let window_duration = (finish - begin).max(1.0);
        let touched = begin - swipe_lead_ms;
        let lighting = window_duration;
        if lighting > rise_ms {
            out.push(LetterWaveTiming {
                delay_ms: touched,
                duration_ms: lighting / LETTER_WAVE_CREST_OFFSET,
            });
        } else {
            out.push(LetterWaveTiming {
                delay_ms: touched + lighting - rise_ms,
                duration_ms: float_duration_ms,
            });
        }
    }
    out
}

/// Start and duration of the letter wave of one letter of a timed part.
///
/// `line_synced` words (and zero-duration parts) rise together for the
/// nominal wave duration from the word start.
pub fn letter_wave_timing(
    part_start_ms: f32,
    part_duration_ms: f32,
    letter_index: usize,
    letter_count: usize,
    line_synced: bool,
) -> (f32, f32) {
    if line_synced || part_duration_ms <= 0.0 || letter_count == 0 {
        return (part_start_ms, LETTER_WAVE_DURATION_MS);
    }
    let swipe_duration = part_duration_ms * SWIPE_DURATION_RATIO;
    let swipe_lead = part_duration_ms * SWIPE_LEAD_RATIO;
    let waves = plan_letter_wave(
        letter_count,
        part_duration_ms,
        swipe_duration,
        swipe_lead,
        LETTER_WAVE_DURATION_MS,
    );
    let wave = waves
        .get(letter_index.min(letter_count.saturating_sub(1)))
        .copied()
        .unwrap_or(LetterWaveTiming {
            delay_ms: 0.0,
            duration_ms: LETTER_WAVE_DURATION_MS,
        });
    (part_start_ms + wave.delay_ms, wave.duration_ms)
}

/// Letter wave value at `t_ms`: returns `(lift_em, scale)` where `lift_em` is
/// positive upwards. `long_word` adds the `1.08` emphasis scale.
///
/// Keyframes (timing easing `linear`, segment easings `ease-in-out`):
/// `0: translateY(0)` · `0.4: translateY(-0.06em) [scale(1.08)]` ·
/// `1: translateY(-0.05em) [scale(1)]`, filling forwards.
pub fn letter_wave(t_ms: f32, start_ms: f32, duration_ms: f32, long_word: bool) -> (f32, f32) {
    let elapsed = t_ms - start_ms;
    if elapsed <= 0.0 {
        return (0.0, 1.0);
    }
    let dur = duration_ms.max(1.0);
    let p = (elapsed / dur).clamp(0.0, 1.0);
    let emph = LETTER_WAVE_EMPHASIS - 1.0;
    if p < LETTER_WAVE_CREST_OFFSET {
        let k = LETTER_WAVE_RISE_EASING
            .easing()
            .eval(p / LETTER_WAVE_CREST_OFFSET);
        (
            LETTER_LIFT_EM * k,
            if long_word { 1.0 + emph * k } else { 1.0 },
        )
    } else {
        let k = LETTER_WAVE_FALL_EASING
            .easing()
            .eval((p - LETTER_WAVE_CREST_OFFSET) / (1.0 - LETTER_WAVE_CREST_OFFSET));
        (
            LETTER_LIFT_EM + (LETTER_LIFT_SETTLE_EM - LETTER_LIFT_EM) * k,
            if long_word {
                1.0 + emph * (1.0 - k)
            } else {
                1.0
            },
        )
    }
}

// -- Old names kept for callers in this workspace.
pub const LETTER_WAVE_MS: f32 = LETTER_WAVE_DURATION_MS;
pub const GLOW_RADIUS_EM: f32 = GLOW_RADIUS_FROM_EM;

/// Position of three animated dots for instrumental passages.
/// Returns `(phase, scale)` for dot `index` in `0..3`.
pub fn instrumental_dot(t_ms: f32, index: usize) -> (f32, f32) {
    let period = INSTRUMENTAL_PERIOD_MS;
    let phase = (t_ms / period) * std::f32::consts::TAU - index as f32 * 0.55;
    let wave = 0.5 + 0.5 * phase.sin();
    let scale = 0.72 + 0.38 * wave * wave;
    (phase.rem_euclid(std::f32::consts::TAU), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_edges_and_mask_follow_the_reference() {
        // Before the lead window nothing is lit; at the start the edges are
        // (-0.1, 0); half way through they sit at (0.4, 0.5); they finish at
        // (1.4, 1.5).
        let (a, b) = sweep_edges(1000.0, 1000.0, 2000.0);
        assert!((a + 0.1).abs() < 1e-4, "a={a}");
        assert!((b - 0.0).abs() < 1e-4, "b={b}");
        let (a, b) = sweep_edges(1500.0, 1000.0, 2000.0);
        assert!((a - 0.4).abs() < 1e-4, "a={a}");
        assert!((b - 0.5).abs() < 1e-4, "b={b}");
        let (a, b) = sweep_edges(2600.0, 1000.0, 2000.0);
        assert!((a - 1.4).abs() < 1e-4, "a={a}");
        assert!((b - 1.5).abs() < 1e-4, "b={b}");
        assert_eq!(sweep_edges(999.0, 1000.0, 1000.0), (-0.2, -0.1));
        assert_eq!(sweep_edges(1000.0, 1000.0, 1000.0), (1.4, 1.5));
        // The soft edge is always 0.1 wide.
        for t in [900.0, 1000.0, 1300.0, 2000.0, 2590.0] {
            let (a, b) = sweep_edges(t, 1000.0, 2000.0);
            assert!((b - a - SWIPE_FEATHER).abs() < 1e-4);
        }
        // Mask is a continuous linear ramp across the feather.
        assert_eq!(sweep_lit(0.0, 0.4, 0.5), 1.0);
        assert_eq!(sweep_lit(1.0, 0.4, 0.5), 0.0);
        assert!((sweep_lit(0.45, 0.4, 0.5) - 0.5).abs() < 1e-5);
        assert!((sweep_lit(0.475, 0.4, 0.5) - 0.25).abs() < 1e-5);
        assert_eq!(sweep_lit(0.2, 1.4, 1.5), 1.0);
        assert_eq!(sweep_lit(1.0, -0.2, -0.1), 0.0);
    }

    #[test]
    fn wrapped_cell_sweep_clamps_and_mirrors_for_rtl() {
        // A second cell of a two-cell word covers word widths 0.5..1.
        let (e0, e1) = cell_sweep_edges(0.4, 0.5, 0.5, 0.5, false);
        // Global edge 0.4 sits before the cell: 0.4-0.5 = -0.1 word widths,
        // i.e. -0.2 cell widths; the cell-local edge is (-0.2, 0).
        assert!((e0 + 0.2).abs() < 1e-4, "e0={e0}");
        assert!(e1 > e0);
        // Late sweep: cell is clamped to the resting place 1.5.
        let (e0, _) = cell_sweep_edges(1.45, 1.55, 0.5, 0.5, false);
        assert!((e0 - 1.5).abs() < 1e-4, "e0={e0}");
        // RTL edges are mirrored inside the cell.
        let (ltr0, ltr1) = cell_sweep_edges(0.4, 0.5, 0.5, 0.5, false);
        let (rtl0, rtl1) = cell_sweep_edges(0.4, 0.5, 0.5, 0.5, true);
        assert!((rtl0 - (1.0 - ltr1)).abs() < 1e-4);
        assert!((rtl1 - (1.0 - ltr0)).abs() < 1e-4);
    }

    #[test]
    fn highlight_fades_match_chrome_samples() {
        assert_eq!(fade_in(999.0, 1000.0), 0.0);
        assert_eq!(fade_in(1000.0, 1000.0), 0.0);
        // 330ms ease at 50% (165ms) is ~0.8024.
        assert!((fade_in(1165.0, 1000.0) - 0.8024).abs() < 1e-3);
        assert!((fade_in(1000.0 + 330.0, 1000.0) - 1.0).abs() < 1e-5);
        assert_eq!(fade_in(5000.0, 1000.0), 1.0);
        assert_eq!(fade_out(0.0), 1.0);
        // 500ms ease at 25% (125ms) leaves 1 - ease(0.25) ≈ 0.5915, and at
        // 50% (250ms) leaves 1 - ease(0.5) ≈ 0.1976.
        assert!((fade_out(125.0) - (1.0 - 0.408511)).abs() < 1e-3);
        assert!((fade_out(250.0) - (1.0 - 0.802403)).abs() < 1e-3);
        assert_eq!(fade_out(HIGHLIGHT_FADE_OUT_MS), 0.0);
        assert_eq!(fade_out(2000.0), 0.0);
    }

    #[test]
    fn glow_radius_shrinks_over_the_reference_duration() {
        // 1.2 s minimum duration.
        assert!((glow_radius_em(1000.0, 1000.0, 1100.0) - GLOW_RADIUS_FROM_EM).abs() < 1e-5);
        assert_eq!(glow_duration_ms(1000.0, 1100.0), 1200.0);
        assert_eq!(glow_duration_ms(1000.0, 3000.0), 2400.0);
        // After `ease(0.5) = 0.8024`, the radius has 19.76% left.
        let mid = glow_radius_em(1000.0 + 600.0, 1000.0, 1100.0);
        let want = GLOW_RADIUS_FROM_EM * (1.0 - 0.8024);
        assert!((mid - want).abs() < 1e-4, "mid={mid}, want={want}");
        assert_eq!(glow_radius_em(2200.0, 1000.0, 1100.0), 0.0);
        assert_eq!(glow_radius_em(2201.0, 1000.0, 1100.0), 0.0);
        assert_eq!(glow_radius_em(900.0, 1000.0, 1100.0), GLOW_RADIUS_FROM_EM);
        // A long word lasts 1.2× its duration: 2 s word -> 2.4 s glow.
        // Halfway through the 2.4 s glow the radius is still large.
        assert!(glow_radius_em(1000.0 + 1200.0, 1000.0, 3000.0) > 0.03);
        assert_eq!(glow_radius_em(1000.0 + 2400.0, 1000.0, 3000.0), 0.0);
        // Pixel radius scales with the font size (12.8 px at 48 px).
        assert!((glow_radius_px(0.0, 0.0, 1000.0, 48.0) - 12.8).abs() < 1e-3);
        assert_eq!(GLOW_COLOR_ALPHA, 0.5);
    }

    #[test]
    fn wobble_matches_chrome_waapi_matrix_samples() {
        // Chrome 159, font-size 100px. Returned values are the 1em translate
        // in em and the scaleX from the computed matrix.
        let samples = [
            (0.0, 0.0, 1.0),
            (62.5, 0.0182301, 1.00911),
            (125.0, 0.0499655, 1.02498),
            (250.0, 0.0289767, 1.01449),
            (437.5, 0.0000741529, 1.00004),
            (562.5, 0.0, 1.0),
            (750.0, 0.0, 1.0),
            (1000.0, 0.0, 1.0),
        ];
        for (t, want_dx, want_sx) in samples {
            let (dx, sx) = wobble(t, 0.0);
            assert!(
                (dx - want_dx).abs() < 1e-4,
                "t={t}: dx={dx}, want {want_dx}"
            );
            assert!(
                (sx - want_sx).abs() < 1e-4,
                "t={t}: sx={sx}, want {want_sx}"
            );
        }
        // At the keyframe offsets the values are exact.
        assert!((wobble(125.0, 0.0).0 - WOBBLE_TRANSLATE_EM).abs() < 1e-4);
        assert!((wobble(125.0, 0.0).1 - WOBBLE_SCALE_X).abs() < 1e-4);
        assert_eq!(wobble(900.0, 1000.0), (0.0, 1.0));
        assert_eq!(wobble(2000.0, 1000.0), (0.0, 1.0));
    }

    #[test]
    fn letter_wave_matches_chrome_waapi_matrix_samples() {
        // Chrome 159, font-size 100px, 0.9s wave: lift in em (positive up)
        // and scale, sampled at 0, 180, 360, 540, 720, 900 ms.
        let short = [
            (0.0, 0.0, 1.0),
            (180.0, 0.03, 1.0),
            (360.0, 0.06, 1.0),
            (540.0, 0.0576823, 1.0),
            (720.0, 0.0523177, 1.0),
            (900.0, 0.05, 1.0),
        ];
        for (t, want_lift, want_scale) in short {
            let (lift, scale) = letter_wave(t, 0.0, LETTER_WAVE_DURATION_MS, false);
            assert!(
                (lift - want_lift).abs() < 1e-4,
                "t={t}: lift={lift}, want {want_lift}"
            );
            assert!((scale - want_scale).abs() < 1e-4);
        }
        // Long word: scale 1 -> 1.08 at the crest, back to 1 at the settle.
        let (lift, scale) = letter_wave(180.0, 0.0, LETTER_WAVE_DURATION_MS, true);
        assert!((lift - 0.03).abs() < 1e-4);
        assert!((scale - 1.04).abs() < 1e-4, "scale={scale}");
        let (_, scale) = letter_wave(360.0, 0.0, LETTER_WAVE_DURATION_MS, true);
        assert!((scale - 1.08).abs() < 1e-4);
        let (_, scale) = letter_wave(540.0, 0.0, LETTER_WAVE_DURATION_MS, true);
        assert!((scale - 1.06146).abs() < 1e-4, "scale={scale}");
        let (_, scale) = letter_wave(900.0, 0.0, LETTER_WAVE_DURATION_MS, true);
        assert!((scale - 1.0).abs() < 1e-4);
        // The settle is held after the wave, before it the letters rest.
        let (lift, _) = letter_wave(5000.0, 1000.0, LETTER_WAVE_DURATION_MS, false);
        assert!((lift - LETTER_LIFT_SETTLE_EM).abs() < 1e-5);
        assert_eq!(
            letter_wave(900.0, 1000.0, LETTER_WAVE_DURATION_MS, false),
            (0.0, 1.0)
        );
    }

    #[test]
    fn letter_wave_plan_follows_the_sweep() {
        // 4 letters, 2000ms word: swipe 3200ms with a 200ms lead. Each
        // letter's lighting window is 700ms, longer than the 360ms rise, so
        // the waves stretch to 700 / 0.4 = 1750ms.
        let waves = plan_letter_wave(4, 2000.0, 3200.0, 200.0, 900.0);
        assert_eq!(waves.len(), 4);
        let begin = 3200.0 * (0.0 - SWIPE_END_FROM) / (SWIPE_END_TO - SWIPE_END_FROM);
        let finish = 3200.0 * (0.25 - SWIPE_START_FROM) / (SWIPE_START_TO - SWIPE_START_FROM);
        let window = (finish - begin).max(1.0);
        assert!(window > 360.0);
        for (i, wave) in waves.iter().enumerate() {
            // Windows start every 500ms; delay = begin - swipe lead.
            assert!(
                (wave.delay_ms - (500.0 * i as f32 + begin - 200.0)).abs() < 1e-3,
                "{wave:?}"
            );
            assert!((wave.duration_ms - window / 0.4).abs() < 1e-3, "{wave:?}");
        }
        // Delays increase with the letter index.
        for pair in waves.windows(2) {
            assert!(pair[1].delay_ms > pair[0].delay_ms);
        }
        // A 1000ms word has 350ms lighting windows, shorter than the 360ms
        // rise: letters fall back to the nominal 900ms wave, with the delay
        // shifted so the rise ends when the letter is touched.
        let nominal = plan_letter_wave(4, 1000.0, 1600.0, 100.0, 900.0);
        for (i, wave) in nominal.iter().enumerate() {
            assert!((wave.duration_ms - 900.0).abs() < 1e-3, "{wave:?}");
            assert!(
                (wave.delay_ms - (250.0 * i as f32 - 10.0)).abs() < 1e-3,
                "{wave:?}"
            );
        }
        // Very short words also keep the nominal wave duration.
        let fast = plan_letter_wave(4, 100.0, 160.0, 10.0, 900.0);
        assert!(fast.iter().all(|w| (w.duration_ms - 900.0).abs() < 1e-3));
        // No swipe window: evenly spread.
        let even = plan_letter_wave(4, 800.0, 0.0, 0.0, 900.0);
        let delays: Vec<f32> = even.iter().map(|w| w.delay_ms).collect();
        assert_eq!(delays, vec![0.0, 200.0, 400.0, 600.0]);
        // Line-synced / zero-duration words rise together from the word start.
        assert_eq!(letter_wave_timing(1000.0, 0.0, 2, 6, true), (1000.0, 900.0));
        assert_eq!(
            letter_wave_timing(1000.0, 0.0, 2, 6, false),
            (1000.0, 900.0)
        );
        let (first_start, _) = letter_wave_timing(1000.0, 1000.0, 0, 4, false);
        let (last_start, _) = letter_wave_timing(1000.0, 1000.0, 3, 4, false);
        assert!(first_start < 1000.0);
        assert!(last_start > first_start + 300.0);
    }

    #[test]
    fn long_word_threshold_is_1500_ms() {
        assert_eq!(LONG_NOTE_MS, 1500.0);
        // The emphasis only applies to words held past the threshold; the
        // caller decides that, the wave only receives the flag.
        let (_, s) = letter_wave(360.0, 0.0, 900.0, 1600.0 > LONG_NOTE_MS);
        assert!((s - 1.08).abs() < 1e-4);
        let (_, s) = letter_wave(360.0, 0.0, 900.0, 1200.0 > LONG_NOTE_MS);
        assert_eq!(s, 1.0);
    }

    #[test]
    fn instrumental_dots_move() {
        let (_, s0) = instrumental_dot(0.0, 0);
        let shift_ms = 0.55 / std::f32::consts::TAU * INSTRUMENTAL_PERIOD_MS;
        let (_, s1) = instrumental_dot(shift_ms, 1);
        assert!((s0 - s1).abs() < 0.01);
        let (_, hi) = instrumental_dot(INSTRUMENTAL_PERIOD_MS / 4.0, 0);
        assert!(hi > 0.95);
    }
}
