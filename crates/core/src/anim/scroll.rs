//! Line scroll model of the Better Lyrics DOM engine: lookahead focus,
//! grouped target, side-dependent durations with stagger and additive motion
//! curves.
//!
//! The port follows `autoScroll.ts`, `lineScroll.ts`, `scrollViewport.ts`,
//! `motionCurves.ts` and `lineScrollStyle.ts` from `@braccato/core` 1.22.0.

use super::constants::*;
use super::Easing;

/// A line (or gap row) as seen by the scroll model. Positions are layout
/// coordinates relative to the top of the lyrics container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineTiming {
    pub start_ms: f32,
    pub duration_ms: f32,
    pub top: f32,
    pub height: f32,
}

impl LineTiming {
    pub fn end_ms(&self) -> f32 {
        self.start_ms + self.duration_ms
    }

    pub fn centre(&self) -> f32 {
        self.top + self.height * 0.5
    }
}

/// Side of a scrolling line relative to the active one (`scrollSide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollRole {
    Active,
    Above,
    Below,
}

impl ScrollRole {
    pub fn as_str(self) -> &'static str {
        match self {
            ScrollRole::Active => "active",
            ScrollRole::Above => "above",
            ScrollRole::Below => "below",
        }
    }
}

/// Side of `line_index` relative to `active_index` for a scroll of `delta_px`
/// (positive = the content moves up, i.e. the scroller advances downwards).
pub fn scroll_side(relative_index: isize, delta_px: f32) -> ScrollRole {
    let scrolls_up = delta_px < 0.0;
    if relative_index < 0 {
        if scrolls_up {
            ScrollRole::Below
        } else {
            ScrollRole::Above
        }
    } else if relative_index > 0 {
        if scrolls_up {
            ScrollRole::Above
        } else {
            ScrollRole::Below
        }
    } else {
        ScrollRole::Active
    }
}

/// Duration of a line's scroll, in ms.
///
/// With differential effects (the default) every side uses its own formula:
/// active = shared trailing duration for relative index 0
/// (`750 + ln(2)·80 + 20 ≈ 825.45 ms`), above = `750 + min(i, 6)·20`, below =
/// `750 + ln(i + 2)·80 + (i + 1)·20`. Without differential effects (reduced
/// motion) every line uses the shared trailing duration.
pub fn scroll_duration_ms(
    role: ScrollRole,
    abs_relative_index: usize,
    differential_effects: bool,
) -> f32 {
    let trailing = |i: usize| {
        SCROLL_BASE_MS
            + ((i as f32) + 2.0).ln() * SCROLL_BELOW_LOG_MS
            + ((i as f32) + 1.0) * SCROLL_BELOW_PER_LINE_MS
    };
    if !differential_effects {
        return trailing(abs_relative_index);
    }
    match role {
        ScrollRole::Active => trailing(0),
        ScrollRole::Above => {
            SCROLL_BASE_MS
                + (abs_relative_index as f32).min(SCROLL_ABOVE_MAX_LINES) * SCROLL_ABOVE_PER_LINE_MS
        }
        ScrollRole::Below => trailing(abs_relative_index),
    }
}

/// Scale applied to the difference between a line's duration and the active
/// line's duration so lines do not overlap (`staggerScaleKeepingLinesApart`).
/// Continuing scrolls, or jumps, use the full differential timing (`1.0`).
pub fn stagger_scale(step_px: f32, delta_px: f32, continues_engine_scroll: bool) -> f32 {
    if continues_engine_scroll {
        return 1.0;
    }
    let distance = delta_px.abs();
    if distance <= 1e-4 {
        return 1.0;
    }
    (step_px / distance).clamp(0.0, 1.0)
}

/// A line to move during a scroll, with its resolved duration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedLineScroll {
    pub line_index: usize,
    pub relative_index: isize,
    pub role: ScrollRole,
    pub duration_ms: f32,
}

/// Lines touched by a scroll from `from_top` to `to_top`: every line visible
/// at some point during the scroll (`isLineVisibleDuringScroll`).
pub fn is_line_visible_during_scroll(
    line: &LineTiming,
    from_top: f32,
    to_top: f32,
    viewport_h: f32,
) -> bool {
    let visible_top = from_top.min(to_top);
    let visible_bottom = from_top.max(to_top) + viewport_h;
    line.top + line.height >= visible_top && line.top <= visible_bottom
}

/// Options of [`plan_line_scroll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollPlanOptions {
    /// Keep differential timings per line (`!reduced_motion`).
    pub differential_effects: bool,
    /// Continue a scroll already in progress (full differential timing).
    pub continues_engine_scroll: bool,
    /// Skip the stagger scale and keep every line's own duration.
    pub force_full_stagger: bool,
}

/// Plans the scroll of every visible line (`planLineScroll`).
///
/// Durations follow the side of each line, then are blended towards the
/// active duration with [`stagger_scale`] so all lines stay apart. When
/// `continues_engine_scroll` is false (a jump or a fresh start), lines keep
/// their own differential timing when the jump is shorter than one line step.
pub fn plan_line_scroll(
    lines: &[LineTiming],
    active_index: usize,
    from_top: f32,
    to_top: f32,
    viewport_h: f32,
    options: ScrollPlanOptions,
) -> Vec<PlannedLineScroll> {
    if active_index >= lines.len() {
        return Vec::new();
    }
    let delta = to_top - from_top;
    let active = &lines[active_index];
    let step_px = [active_index.checked_sub(1), Some(active_index + 1)]
        .into_iter()
        .flatten()
        .filter_map(|i| lines.get(i))
        .map(|n| (active.top - n.top).abs())
        .fold(None, |acc: Option<f32>, v| {
            Some(acc.map_or(v, |a| a.min(v)))
        })
        .unwrap_or(active.height);
    let scale = if options.force_full_stagger {
        1.0
    } else {
        stagger_scale(step_px, delta, options.continues_engine_scroll)
    };
    let active_duration = scroll_duration_ms(ScrollRole::Active, 0, options.differential_effects);
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !is_line_visible_during_scroll(line, from_top, to_top, viewport_h) {
            continue;
        }
        let relative = index as isize - active_index as isize;
        let role = scroll_side(relative, delta);
        let raw = scroll_duration_ms(role, relative.unsigned_abs(), options.differential_effects);
        out.push(PlannedLineScroll {
            line_index: index,
            relative_index: relative,
            role,
            duration_ms: active_duration + (raw - active_duration) * scale,
        });
    }
    out
}

/// Lines in focus at `scroll_time_ms` (`focusLines` in `tick.ts`): each line
/// enters `early_ms` before it starts and stays focused until the next line
/// starts or until it has ended.
pub fn focused_lines(lines: &[LineTiming], scroll_time_ms: f32, early_ms: f32) -> Vec<usize> {
    let mut focused = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let next_start = lines
            .get(index + 1)
            .map(|next| next.start_ms)
            .unwrap_or(f32::INFINITY);
        let in_focus = scroll_time_ms >= line.start_ms - early_ms
            && (scroll_time_ms < next_start || scroll_time_ms < line.end_ms());
        if in_focus {
            focused.push(index);
        }
    }
    focused
}

/// Lines followed by the scroller: the focused lines, or the first line when
/// nothing is focused yet.
pub fn followed_lines(lines: &[LineTiming], focused: &[usize]) -> Vec<usize> {
    if focused.is_empty() {
        if lines.is_empty() {
            Vec::new()
        } else {
            vec![0]
        }
    } else {
        focused.to_vec()
    }
}

/// Lines that still belong to the target group: the lead line, and every
/// other followed line that does not end within the ending threshold.
pub fn sung_lines(
    lines: &[LineTiming],
    followed: &[usize],
    scroll_time_ms: f32,
    ending_threshold_ms: f32,
) -> Vec<usize> {
    let Some(&lead) = followed.last() else {
        return Vec::new();
    };
    followed
        .iter()
        .copied()
        .filter(|&index| {
            index == lead || scroll_time_ms < lines[index].end_ms() - ending_threshold_ms
        })
        .collect()
}

/// Anchor line for the target (`findScrollAnchor`): latest running line among
/// the sung lines, else the latest started one, else the first.
pub fn find_scroll_anchor(
    lines: &[LineTiming],
    sung: &[usize],
    scroll_time_ms: f32,
) -> Option<usize> {
    let latest_running = sung.iter().rev().copied().find(|&i| {
        let line = &lines[i];
        line.start_ms <= scroll_time_ms && scroll_time_ms < line.end_ms()
    });
    latest_running
        .or_else(|| {
            sung.iter()
                .rev()
                .copied()
                .find(|&i| lines[i].start_ms <= scroll_time_ms)
        })
        .or_else(|| sung.first().copied())
}

/// Target scroll position for a group of sung lines (`computeActiveLinesScrollTop`,
/// without scroll insets). Returns `(scroll_top, overflows_band)`.
pub fn compute_active_lines_scroll_top(
    lines: &[LineTiming],
    sung: &[usize],
    anchor: usize,
    viewport_h: f32,
    target_offset: f32,
) -> (f32, bool) {
    let Some(&first_idx) = sung.first() else {
        return (0.0, false);
    };
    let Some(&last_idx) = sung.last() else {
        return (0.0, false);
    };
    let first = &lines[first_idx];
    let last = &lines[last_idx];
    let anchor_line = &lines[anchor];
    let visible_bottom = viewport_h;
    let clamp_to_line_bounds = |scroll_top: f32, line: &LineTiming| {
        scroll_top
            .max(line.top + line.height - visible_bottom)
            .min(line.top)
    };
    let average_centre = sung.iter().map(|&i| lines[i].centre()).sum::<f32>() / sung.len() as f32;
    let showing_last = clamp_to_line_bounds(average_centre - target_offset, last);
    let showing_first_top = showing_last.min(first.top);
    (
        clamp_to_line_bounds(showing_first_top, anchor_line),
        last.top + last.height - first.top > visible_bottom,
    )
}

/// The full target computation of one autoscroll pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollDecision {
    /// Lead line (last focused line); the scroll is written towards it.
    pub lead: usize,
    /// Focused lines at this pass.
    pub followed: Vec<usize>,
    /// Lines kept in the target group.
    pub sung: Vec<usize>,
    /// Anchor line of the target.
    pub anchor: usize,
    /// Layout scroll position that puts the group at `target_ratio`.
    pub to_scroll_top: f32,
    /// True when the group is taller than the viewport band.
    pub overflows_band: bool,
}

/// Computes the target scroll position at `scroll_time_ms` (pure port of the
/// body of `scrollToFocusedLines`). Returns `None` when there are no lines.
pub fn compute_scroll_decision(
    lines: &[LineTiming],
    viewport_h: f32,
    target_ratio: f32,
    scroll_time_ms: f32,
    early_ms: f32,
    ending_threshold_ms: f32,
) -> Option<ScrollDecision> {
    if lines.is_empty() {
        return None;
    }
    let focused = focused_lines(lines, scroll_time_ms, early_ms);
    let followed = followed_lines(lines, &focused);
    let lead = *followed.last()?;
    let sung = sung_lines(lines, &followed, scroll_time_ms, ending_threshold_ms);
    let anchor = find_scroll_anchor(lines, &sung, scroll_time_ms).unwrap_or(lead);
    let target_offset = viewport_h * target_ratio;
    let (to_scroll_top, overflows_band) =
        compute_active_lines_scroll_top(lines, &sung, anchor, viewport_h, target_offset);
    Some(ScrollDecision {
        lead,
        followed,
        sung,
        anchor,
        to_scroll_top,
        overflows_band,
    })
}

/// One additive motion curve (`motionCurves.ts`): starts at `from_px`, moves
/// to `to_px` with the start easing, and only contributes while running.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionCurve {
    pub start_ms: f32,
    pub duration_ms: f32,
    pub from_px: f32,
    pub to_px: f32,
    pub easing: Easing,
}

impl MotionCurve {
    pub fn end_ms(&self) -> f32 {
        self.start_ms + self.duration_ms
    }

    pub fn is_running_at(&self, time_ms: f32) -> bool {
        self.start_ms <= time_ms && time_ms < self.end_ms()
    }

    pub fn offset_at(&self, time_ms: f32) -> f32 {
        let progress = if self.duration_ms > 0.0 {
            ((time_ms - self.start_ms) / self.duration_ms).min(1.0)
        } else {
            1.0
        };
        self.from_px + (self.to_px - self.from_px) * self.easing.eval(progress)
    }
}

/// Appends a running curve to a line's curve list (`addElementCurve`): older
/// curves that already ended are dropped, the new curve is added alongside
/// the ones still running so their offsets add up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScrollCurves {
    curves: Vec<MotionCurve>,
}

impl ScrollCurves {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, now_ms: f32, delta_px: f32, duration_ms: f32, easing: Easing) {
        self.curves.retain(|curve| curve.end_ms() > now_ms);
        self.curves.push(MotionCurve {
            start_ms: now_ms,
            duration_ms: duration_ms.max(0.0),
            from_px: delta_px,
            to_px: 0.0,
            easing,
        });
    }

    /// Sum of the offsets of all curves running at `time_ms`.
    pub fn offset(&self, time_ms: f32) -> f32 {
        self.curves
            .iter()
            .filter(|curve| curve.is_running_at(time_ms))
            .map(|curve| curve.offset_at(time_ms))
            .sum()
    }

    /// Drops finished curves.
    pub fn prune(&mut self, now_ms: f32) {
        self.curves.retain(|curve| curve.end_ms() > now_ms);
    }

    pub fn is_running(&self, time_ms: f32) -> bool {
        self.curves.iter().any(|curve| curve.is_running_at(time_ms))
    }

    pub fn is_empty(&self) -> bool {
        self.curves.is_empty()
    }

    pub fn curves(&self) -> &[MotionCurve] {
        &self.curves
    }

    pub fn clear(&mut self) {
        self.curves.clear();
    }
}

// -- Old names kept for the renderer and tests.
pub const SCROLL_TARGET: f32 = SCROLL_TARGET_RATIO;
pub const BL_SCALE_TRANSITION_MS: f32 = LINE_SCALE_MS;

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<LineTiming> {
        // Five 50px lines, 10px gaps (60px steps), one second each.
        (0..5)
            .map(|i| LineTiming {
                start_ms: i as f32 * 1000.0,
                duration_ms: 1000.0,
                top: i as f32 * 60.0,
                height: 50.0,
            })
            .collect()
    }

    #[test]
    fn side_mapping_follows_the_scroll_direction() {
        // Scrolling down (content moves up, delta > 0): lines above the active
        // one are above, the next lines are below.
        assert_eq!(scroll_side(0, 100.0), ScrollRole::Active);
        assert_eq!(scroll_side(-1, 100.0), ScrollRole::Above);
        assert_eq!(scroll_side(2, 100.0), ScrollRole::Below);
        // Scrolling up (delta < 0): the mapping flips.
        assert_eq!(scroll_side(-1, -100.0), ScrollRole::Below);
        assert_eq!(scroll_side(2, -100.0), ScrollRole::Above);
    }

    #[test]
    fn durations_match_the_reference_formulas() {
        let active = scroll_duration_ms(ScrollRole::Active, 0, true);
        let want_active = 750.0 + 2.0f32.ln() * 80.0 + 20.0;
        assert!((active - want_active).abs() < 1e-3, "active={active}");
        assert!((active - 825.4516).abs() < 1e-2);
        // Above: 750 + min(i, 6) * 20.
        assert_eq!(scroll_duration_ms(ScrollRole::Above, 1, true), 770.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Above, 6, true), 870.0);
        assert_eq!(scroll_duration_ms(ScrollRole::Above, 12, true), 870.0);
        // Below: 750 + ln(i + 2) * 80 + (i + 1) * 20.
        assert_eq!(scroll_duration_ms(ScrollRole::Below, 0, true), want_active);
        let one = 750.0 + 3.0f32.ln() * 80.0 + 40.0;
        assert!((scroll_duration_ms(ScrollRole::Below, 1, true) - one).abs() < 1e-3);
        let three = 750.0 + 5.0f32.ln() * 80.0 + 80.0;
        assert!((scroll_duration_ms(ScrollRole::Below, 3, true) - three).abs() < 1e-3);
        // Reduced motion: every line uses the shared trailing formula.
        assert_eq!(
            scroll_duration_ms(ScrollRole::Above, 2, false),
            scroll_duration_ms(ScrollRole::Below, 2, true)
        );
        assert_eq!(scroll_duration_ms(ScrollRole::Active, 0, false), active);
    }

    #[test]
    fn stagger_scale_keeps_lines_apart() {
        // Continuing scrolls keep the full differential timing.
        assert_eq!(stagger_scale(60.0, 400.0, true), 1.0);
        // A short jump scales the duration difference by step / delta.
        assert_eq!(stagger_scale(60.0, 120.0, false), 0.5);
        assert_eq!(stagger_scale(60.0, 400.0, false), 0.15);
        // A jump longer than nothing still caps at 1.
        assert_eq!(stagger_scale(60.0, 30.0, false), 1.0);
        assert_eq!(stagger_scale(60.0, 0.0, false), 1.0);
    }

    #[test]
    fn scroll_plan_uses_side_durations_and_stagger() {
        let lines = lines();
        // Active line 2, scroll down one step (60px) with a 300px viewport:
        // lines 1..4 are visible; line 1 is above, lines 3 and 4 are below.
        // Stagger scale = step/delta = 1 → full differential timing.
        let plan = plan_line_scroll(
            &lines,
            2,
            100.0,
            160.0,
            300.0,
            ScrollPlanOptions {
                differential_effects: true,
                continues_engine_scroll: true,
                force_full_stagger: false,
            },
        );
        let idx: Vec<usize> = plan.iter().map(|p| p.line_index).collect();
        assert_eq!(idx, vec![1, 2, 3, 4]);
        assert_eq!(plan[0].role, ScrollRole::Above);
        assert_eq!(plan[1].role, ScrollRole::Active);
        assert_eq!(plan[2].role, ScrollRole::Below);
        let active_dur = scroll_duration_ms(ScrollRole::Active, 0, true);
        for p in &plan {
            let want = match p.role {
                ScrollRole::Active => active_dur,
                ScrollRole::Above => {
                    scroll_duration_ms(ScrollRole::Above, p.relative_index.unsigned_abs(), true)
                }
                ScrollRole::Below => {
                    scroll_duration_ms(ScrollRole::Below, p.relative_index.unsigned_abs(), true)
                }
            };
            assert!((p.duration_ms - want).abs() < 1e-3, "{p:?} want {want}");
        }
        // A small jump (30px < step 60px) with no continuation: stagger = 1
        // (60/30 capped), durations stay differential.
        let plan = plan_line_scroll(
            &lines,
            1,
            60.0,
            90.0,
            200.0,
            ScrollPlanOptions {
                differential_effects: true,
                continues_engine_scroll: false,
                force_full_stagger: false,
            },
        );
        for p in &plan {
            let raw = scroll_duration_ms(p.role, p.relative_index.unsigned_abs(), true);
            assert!((p.duration_ms - raw).abs() < 1e-3);
        }
        // Larger jump (120px): stagger = 0.5; every line's difference from the
        // active duration is halved.
        let plan = plan_line_scroll(
            &lines,
            1,
            60.0,
            180.0,
            200.0,
            ScrollPlanOptions {
                differential_effects: true,
                continues_engine_scroll: false,
                force_full_stagger: false,
            },
        );
        for p in &plan {
            let raw = scroll_duration_ms(p.role, p.relative_index.unsigned_abs(), true);
            let want = active_dur + (raw - active_dur) * 0.5;
            assert!((p.duration_ms - want).abs() < 1e-3, "{p:?}");
        }
        // Reduced motion: shared durations, then stagger on a non-continuing
        // jump (same 60/120 = 0.5 scale).
        let plan = plan_line_scroll(
            &lines,
            1,
            60.0,
            180.0,
            200.0,
            ScrollPlanOptions {
                differential_effects: false,
                continues_engine_scroll: false,
                force_full_stagger: false,
            },
        );
        for p in &plan {
            let raw = scroll_duration_ms(ScrollRole::Below, p.relative_index.unsigned_abs(), false);
            let want = active_dur + (raw - active_dur) * (60.0f32 / 120.0);
            assert!((p.duration_ms - want).abs() < 1e-3, "{p:?}");
        }
    }

    #[test]
    fn focus_and_grouping_follow_tick_ts() {
        let lines = lines();
        // At t=0 the first line starts; the second line is exactly 1s away,
        // outside the 540ms lookahead, so only line 0 is focused.
        assert_eq!(focused_lines(&lines, 0.0, 540.0), vec![0]);
        // 460ms later, line 1 enters the lookahead window (1000-540=460).
        assert_eq!(focused_lines(&lines, 459.0, 540.0), vec![0]);
        assert_eq!(focused_lines(&lines, 460.0, 540.0), vec![0, 1]);
        // Line 1 started: line 0 ended at 1000ms so it is no longer focused.
        // Line 2 only enters the lookahead at 1460ms.
        assert_eq!(focused_lines(&lines, 1000.0, 540.0), vec![1]);
        assert_eq!(focused_lines(&lines, 1460.0, 540.0), vec![1, 2]);
        // Followed lines fall back to the first line before the song starts.
        assert_eq!(focused_lines(&lines, -5000.0, 540.0), Vec::<usize>::new());
        assert_eq!(followed_lines(&lines, &[]), vec![0]);
        // At t=0, the next line starts in 1s: not in the lookahead at start.
        let d = compute_scroll_decision(&lines, 400.0, 0.37, 0.0, 540.0, 500.0).unwrap();
        assert_eq!(d.lead, 0);
        assert_eq!(d.sung, vec![0]);
        assert_eq!(d.anchor, 0);
        // Line 0 at top 0, height 50, viewport 400, target offset 148:
        // scrollTop = 25 - 148 = -123, i.e. the line is placed so its centre
        // sits at 37 % of the viewport (Overlayrics has no top padding, so
        // the DOM padding corresponds to a negative scroll position).
        assert!(
            (d.to_scroll_top + 123.0).abs() < 1e-4,
            "top={}",
            d.to_scroll_top
        );

        // Now a shorter song: lines every 800ms (next line enters lookahead
        // 260ms after the current one starts) and each line lasts 300ms
        // (< ending threshold), so the current line drops out of the sung
        // group: only the lead is sung.
        let short: Vec<LineTiming> = (0..5)
            .map(|i| LineTiming {
                start_ms: i as f32 * 800.0,
                duration_ms: 300.0,
                top: i as f32 * 60.0,
                height: 50.0,
            })
            .collect();
        let d = compute_scroll_decision(&short, 400.0, 0.37, 300.0, 540.0, 500.0).unwrap();
        assert_eq!(d.lead, 1);
        assert_eq!(d.sung, vec![1]);
        // A long line keeps both lines in the group: with 1000ms lines at
        // 800ms spacing, at t=300ms the lead is line 1 and line 0 is still
        // sung because 300 < 1000 - 500.
        let long: Vec<LineTiming> = (0..5)
            .map(|i| LineTiming {
                start_ms: i as f32 * 800.0,
                duration_ms: 1000.0,
                top: i as f32 * 60.0,
                height: 50.0,
            })
            .collect();
        let d = compute_scroll_decision(&long, 400.0, 0.37, 300.0, 540.0, 500.0).unwrap();
        assert_eq!(d.lead, 1);
        assert_eq!(d.sung, vec![0, 1]);
        // Anchor is the latest running line: line 0 still runs at t=300.
        assert_eq!(d.anchor, 0);
        // Average centre = (25+85)/2 = 55, target offset 148: 55 - 148 = -93.
        // Clamp in line 1 bounds [-290, 60] keeps -93; min with first.top 0
        // keeps -93; clamp in anchor line 0 bounds [-350, 0] keeps -93. The
        // group is centred on the target ratio before line 1 starts.
        assert!(
            (d.to_scroll_top + 93.0).abs() < 1e-4,
            "top={}",
            d.to_scroll_top
        );
        assert!(!d.overflows_band);
        // At t=800 (line 1 starts): line 0 ends at 1000ms, so it drops out of
        // the sung group (800 < 1000 - 500 is false); line 2 enters the
        // lookahead only at 1600 - 540 = 1060ms.
        let d = compute_scroll_decision(&long, 400.0, 0.37, 800.0, 540.0, 500.0).unwrap();
        assert_eq!(d.lead, 1);
        assert_eq!(d.sung, vec![1]);
        assert_eq!(d.anchor, 1);
        // Line 1 centre = 85, scrollTop = 85 - 148 = -63.
        assert!(
            (d.to_scroll_top + 63.0).abs() < 1e-4,
            "top={}",
            d.to_scroll_top
        );
    }

    #[test]
    fn target_matches_scroll_viewport_clamping() {
        let lines = lines();
        // Group of line 1 (top 60, h 50) and line 2 (top 120) with viewport
        // 400 and target 148: average centre = (85 + 145) / 2 = 115;
        // 115 - 148 = -33; clamp in last (line 2) bounds [-230, 120] = -33;
        // min with first.top 60 = -33; clamp in anchor (line 1) bounds
        // [-290, 60] = -33.
        let (top, overflow) = compute_active_lines_scroll_top(&lines, &[1, 2], 1, 400.0, 148.0);
        assert!((top + 33.0).abs() < 1e-4, "top={top}");
        assert!(!overflow);
        // A tall viewport that cannot contain lines 0..4 is flagged as
        // overflowing the band.
        let (_, overflow) = compute_active_lines_scroll_top(&lines, &[0, 4], 4, 200.0, 74.0);
        assert!(overflow);
        // Anchor lookup prefers the latest running line, then the latest
        // started, then the first.
        assert_eq!(find_scroll_anchor(&lines, &[0, 1], 500.0), Some(0));
        assert_eq!(find_scroll_anchor(&lines, &[0, 1], 1500.0), Some(1));
        assert_eq!(find_scroll_anchor(&lines, &[0, 1], 2500.0), Some(1));
        assert_eq!(find_scroll_anchor(&lines, &[0, 1], 50.0), Some(0));
        assert_eq!(find_scroll_anchor(&lines, &[0, 1, 2], 500.0), Some(0));
        assert_eq!(find_scroll_anchor(&lines, &[], 500.0), None);
    }

    #[test]
    fn additive_curves_sum_and_retarget_continuously() {
        let mut curves = ScrollCurves::new();
        // First scroll: 100px over ~825ms with the scroll easing curve.
        let d0 = scroll_duration_ms(ScrollRole::Active, 0, true);
        curves.add(0.0, 100.0, d0, Easing::SCROLL_EASE);
        assert!((curves.offset(0.0) - 100.0).abs() < 1e-3);
        assert!((curves.offset(d0) - 0.0).abs() < 1e-5);
        assert!(!curves.is_running(d0));
        // Interrupt halfway with a second scroll of 80px.
        let interrupt = d0 * 0.5;
        let before = curves.offset(interrupt);
        curves.add(interrupt, 80.0, d0, Easing::SCROLL_EASE);
        assert_eq!(curves.curves().len(), 2);
        // Continuity: old curve + new curve starting at 80 sums to old + 80.
        let after = curves.offset(interrupt);
        assert!((after - (before + 80.0)).abs() < 1e-3);
        // Once the first curve ends it is dropped and the second goes on.
        let second_end = interrupt + d0;
        curves.prune(d0 + 1.0);
        assert_eq!(curves.curves().len(), 1);
        assert!(curves.offset(d0 + 1.0) > 0.0);
        curves.prune(second_end + 1.0);
        assert!(curves.is_empty());
        assert_eq!(curves.offset(second_end + 1.0), 0.0);
        // A zero-duration curve is never running and adds nothing.
        let mut zero = ScrollCurves::new();
        zero.add(10.0, 50.0, 0.0, Easing::SCROLL_EASE);
        assert!(!zero.is_running(10.0));
        assert_eq!(zero.offset(10.0), 0.0);
    }

    #[test]
    fn curve_offset_uses_the_scroll_ease() {
        // Chrome reference for cubic-bezier(0.86, 0, 0.2, 1): at 50% the
        // offset has already covered 38.1% of the distance.
        let curve = MotionCurve {
            start_ms: 0.0,
            duration_ms: 1000.0,
            from_px: 100.0,
            to_px: 0.0,
            easing: Easing::SCROLL_EASE,
        };
        assert!((curve.offset_at(500.0) - 61.8968).abs() < 0.05);
        assert!((curve.offset_at(750.0) - 4.8994).abs() < 0.05);
        assert_eq!(curve.offset_at(1000.0), 0.0);
    }
}
