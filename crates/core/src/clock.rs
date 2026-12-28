//! Smooth playback clock used to drive the lyric animations.
//!
//! Bluetooth players (AVRCP) and some MPRIS players report a coarse or stale
//! position. The clock keeps its own monotonic time and uses every reported
//! position as an anchor:
//! - the display is extrapolated at the playback rate reported by the player
//!   (MPRIS `Rate`), so fast or slow playback stays in sync between two polls;
//! - small errors are absorbed with an exponential ramp, so the display never
//!   jumps and time never goes backwards;
//! - large errors (seek, skip, replay) trigger an immediate resync;
//! - a position equal to the previous report while playing is stale (frozen
//!   position, or players that always report 0): it is ignored and the clock
//!   keeps extrapolating until a new position arrives;
//! - pause freezes the clock, resume restarts it from the frozen position.

/// Difference above which a reported position is treated as a seek/skip and
/// applied immediately instead of being smoothed.
pub const JUMP_THRESHOLD_MS: f64 = 1200.0;
/// Time constant of the smooth correction, in milliseconds.
pub const CORRECTION_TAU_MS: f64 = 1600.0;
/// Errors smaller than this are ignored (reported position jitter).
pub const DEADBAND_MS: f64 = 20.0;
/// Minimum delay between two identical reports before the second one is
/// considered frozen (ms). Polling happens every 600 ms.
pub const FROZEN_MIN_ELAPSED_MS: u64 = 300;
/// Accepted playback rate bounds (MPRIS `Rate`).
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 4.0;

/// Monotonic clock in nanoseconds. Injectable for tests.
pub trait TimeSource {
    fn now_ns(&self) -> u64;
}

/// Real monotonic clock (CLOCK_MONOTONIC).
#[derive(Debug, Clone, Copy, Default)]
pub struct Monotonic;

impl TimeSource for Monotonic {
    fn now_ns(&self) -> u64 {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid, properly aligned timespec.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        if rc != 0 || ts.tv_sec < 0 {
            return 0;
        }
        (ts.tv_sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(ts.tv_nsec as u64)
    }
}

#[derive(Debug, Clone)]
pub struct SyncClock {
    /// Position (ms) at `anchor_ns`, excluding the pending correction ramp.
    base_ms: f64,
    anchor_ns: u64,
    playing: bool,
    /// Total correction (ms) of the current ramp. The ramp applies
    /// `ramp_ms * (1 - exp(-dt / tau))` on top of the linear movement.
    ramp_ms: f64,
    ramp_ns: u64,
    duration_ms: Option<u64>,
    /// Playback rate (1.0 = normal speed).
    rate: f64,
    /// Last position reported by the player, used to detect frozen reports.
    last_reported_ms: Option<u64>,
    last_report_ns: u64,
    /// Number of smooth corrections applied so far (diagnostics/tests).
    correction_count: u64,
    jump_count: u64,
    /// Frozen (identical, stale) reports ignored while playing.
    stale_reports: u64,
}

impl Default for SyncClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncClock {
    pub fn new() -> Self {
        Self {
            base_ms: 0.0,
            anchor_ns: 0,
            playing: false,
            ramp_ms: 0.0,
            ramp_ns: 0,
            duration_ms: None,
            rate: 1.0,
            last_reported_ms: None,
            last_report_ns: 0,
            correction_count: 0,
            jump_count: 0,
            stale_reports: 0,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }

    pub fn set_duration(&mut self, duration_ms: Option<u64>) {
        self.duration_ms = duration_ms.filter(|d| *d > 0);
    }

    pub fn correction_count(&self) -> u64 {
        self.correction_count
    }

    pub fn jump_count(&self) -> u64 {
        self.jump_count
    }

    /// Playback rate currently used for extrapolation.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Number of frozen reports ignored while playing.
    pub fn stale_reports(&self) -> u64 {
        self.stale_reports
    }

    /// Raw internal position at `now_ns` (without offsets).
    pub fn raw_ms_at(&self, now_ns: u64) -> f64 {
        let elapsed = now_ns.saturating_sub(self.anchor_ns) as f64 / 1_000_000.0;
        let mut pos = if self.playing {
            self.base_ms + elapsed * self.rate
        } else {
            self.base_ms
        };
        if self.playing && self.ramp_ms != 0.0 {
            let dt = now_ns.saturating_sub(self.ramp_ns) as f64 / 1_000_000.0;
            pos += self.ramp_ms * (1.0 - (-dt / CORRECTION_TAU_MS).exp());
        }
        pos.max(0.0)
    }

    /// Raw position in ms, rounded and clamped to the track duration.
    pub fn raw_ms(&self, now_ns: u64) -> u64 {
        let pos = self.raw_ms_at(now_ns);
        let pos = match self.duration_ms {
            Some(d) => pos.min(d as f64),
            None => pos,
        };
        pos.round().max(0.0) as u64
    }

    /// Position used to display lyrics: internal position plus the global and
    /// per-track offsets. A positive offset adds to the lyric time, which
    /// compensates a positive audio latency (Bluetooth).
    pub fn lyric_time_ms(&self, now_ns: u64, global_offset_ms: i32, track_offset_ms: i32) -> u64 {
        let raw = self.raw_ms(now_ns) as i64;
        let t = raw + global_offset_ms as i64 + track_offset_ms as i64;
        t.max(0) as u64
    }

    /// Reset for a new track. `start_ms` is the known position (0 when unknown).
    pub fn reset_track(
        &mut self,
        now_ns: u64,
        start_ms: u64,
        duration_ms: Option<u64>,
        playing: bool,
    ) {
        self.base_ms = start_ms as f64;
        self.anchor_ns = now_ns;
        self.ramp_ms = 0.0;
        self.ramp_ns = now_ns;
        self.playing = playing;
        self.duration_ms = duration_ms.filter(|d| *d > 0);
        self.rate = 1.0;
        self.last_reported_ms = Some(start_ms);
        self.last_report_ns = now_ns;
    }

    /// Freeze or resume the clock.
    pub fn set_playing(&mut self, now_ns: u64, playing: bool) {
        if playing == self.playing {
            return;
        }
        let current = self.raw_ms_at(now_ns);
        self.base_ms = current;
        self.anchor_ns = now_ns;
        self.ramp_ms = 0.0;
        self.ramp_ns = now_ns;
        self.playing = playing;
    }

    /// Set the playback rate reported by the player (MPRIS `Rate`). Values
    /// that are zero, negative or not finite fall back to 1.0. Changing the
    /// rate re-anchors the clock at its current position, so the display never
    /// jumps and a pending smooth correction keeps running.
    pub fn set_rate(&mut self, now_ns: u64, rate: f64) {
        let rate = if rate.is_finite() && rate > 0.0 {
            rate.clamp(MIN_RATE, MAX_RATE)
        } else {
            1.0
        };
        if (rate - self.rate).abs() < 0.0005 {
            return;
        }
        self.reanchor(now_ns);
        self.rate = rate;
    }

    /// Re-anchor at the current position, keeping the remaining correction so
    /// `raw_ms_at` stays continuous.
    fn reanchor(&mut self, now_ns: u64) {
        let current = self.raw_ms_at(now_ns);
        let remaining = self.pending_correction_ms(now_ns);
        self.base_ms = current;
        self.anchor_ns = now_ns;
        self.ramp_ms = remaining;
        self.ramp_ns = now_ns;
    }

    /// Feed a position reported by the player.
    pub fn report_position(&mut self, now_ns: u64, position_ms: u64) {
        let reported = position_ms as f64;
        if !self.playing {
            // While paused the reported position is authoritative, except bogus
            // 0 reports (several players report 0 while paused): keep the frozen
            // position instead of jumping back to the start of the track.
            if reported == 0.0 && self.base_ms > 0.0 {
                return;
            }
            self.base_ms = reported;
            self.anchor_ns = now_ns;
            self.ramp_ms = 0.0;
            self.ramp_ns = now_ns;
            self.last_reported_ms = Some(position_ms);
            self.last_report_ns = now_ns;
            return;
        }
        // Frozen position: the player returned exactly the same position as
        // its previous report even though time has passed. This happens with
        // Bluetooth players and players that never refresh Position (some
        // always report 0). Ignore it and keep extrapolating at the rate.
        if self.last_reported_ms == Some(position_ms)
            && now_ns.saturating_sub(self.last_report_ns) >= FROZEN_MIN_ELAPSED_MS * 1_000_000
        {
            self.stale_reports += 1;
            return;
        }
        self.last_reported_ms = Some(position_ms);
        self.last_report_ns = now_ns;
        let internal = self.raw_ms_at(now_ns);
        let error = reported - internal;
        // A smooth correction behind the report slows the clock; keep its
        // initial slope positive (rate - |ramp| / tau) so time never goes
        // backwards, even at slow playback rates.
        let max_smooth_behind = 0.9 * CORRECTION_TAU_MS * self.rate;
        if error.abs() > JUMP_THRESHOLD_MS || error < -max_smooth_behind {
            // Seek, skip or a very late first report: jump once.
            self.base_ms = reported;
            self.anchor_ns = now_ns;
            self.ramp_ms = 0.0;
            self.ramp_ns = now_ns;
            self.jump_count += 1;
            return;
        }
        if error.abs() < DEADBAND_MS {
            return;
        }
        // Re-anchor at the current position (continuity) and add an
        // exponential ramp that brings the clock to `reported` without ever
        // moving it backwards or forwards abruptly.
        self.base_ms = internal;
        self.anchor_ns = now_ns;
        self.ramp_ms = error;
        self.ramp_ns = now_ns;
        self.correction_count += 1;
    }

    /// Remaining correction at `now_ns` (positive = the clock is still behind
    /// the reported position and will speed up slightly).
    pub fn pending_correction_ms(&self, now_ns: u64) -> f64 {
        if !self.playing || self.ramp_ms == 0.0 {
            return 0.0;
        }
        let dt = now_ns.saturating_sub(self.ramp_ns) as f64 / 1_000_000.0;
        self.ramp_ms * (-dt / CORRECTION_TAU_MS).exp()
    }

    /// True while playback or a smooth correction needs periodic redraws.
    pub fn is_settling(&self, now_ns: u64) -> bool {
        self.playing || self.pending_correction_ms(now_ns).abs() > 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn interpolates_between_anchors() {
        let mut c = SyncClock::new();
        c.reset_track(0, 1000, Some(200_000), true);
        assert_eq!(c.raw_ms(0), 1000);
        assert_eq!(c.raw_ms(500 * MS), 1500);
        assert_eq!(c.raw_ms(10_000 * MS), 11_000);
    }

    #[test]
    fn pauses_and_resumes_without_jump() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.set_playing(2000 * MS, false);
        assert_eq!(c.raw_ms(2000 * MS), 2000);
        assert_eq!(c.raw_ms(9000 * MS), 2000);
        c.set_playing(9000 * MS, true);
        assert_eq!(c.raw_ms(10_000 * MS), 3000);
    }

    #[test]
    fn paused_reported_position_is_authoritative() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.set_playing(1000 * MS, false);
        c.report_position(2000 * MS, 5000);
        assert_eq!(c.raw_ms(2000 * MS), 5000);
        assert_eq!(c.raw_ms(5000 * MS), 5000);
    }

    #[test]
    fn paused_zero_report_keeps_frozen_position() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.set_playing(30_000 * MS, false);
        assert_eq!(c.raw_ms(30_000 * MS), 30_000);
        // Several players report Position = 0 while paused: ignore it.
        c.report_position(31_000 * MS, 0);
        assert_eq!(c.raw_ms(31_000 * MS), 30_000);
        // A real seek while paused is still honored.
        c.report_position(32_000 * MS, 12_000);
        assert_eq!(c.raw_ms(32_000 * MS), 12_000);
        // Paused at the very beginning, 0 is the real position.
        let mut d = SyncClock::new();
        d.reset_track(0, 0, None, false);
        d.report_position(1000 * MS, 0);
        assert_eq!(d.raw_ms(1000 * MS), 0);
    }

    #[test]
    fn small_drift_is_corrected_smoothly() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        // At t=10s the player reports 9.7s (300 ms behind: Bluetooth lag).
        let before = c.raw_ms_at(10_000 * MS);
        c.report_position(10_000 * MS, 9700);
        let after = c.raw_ms_at(10_000 * MS);
        assert!(
            (before - after).abs() < 0.001,
            "position must be continuous at correction ({before} vs {after})"
        );
        assert_eq!(c.correction_count(), 1);
        assert_eq!(c.jump_count(), 0);
        // Never goes backwards: the correction slows the clock instead.
        let mut prev = after;
        for step in 1..=200u64 {
            let p = c.raw_ms_at(10_000 * MS + step * 50 * MS);
            assert!(p >= prev, "clock went backwards at step {step}");
            prev = p;
        }
        // After several time constants the clock has converged to the report.
        let later = c.raw_ms_at(10_000 * MS + 8_000 * MS);
        let expected = 9700.0 + 8000.0;
        assert!(
            (later - expected).abs() < 5.0,
            "got {later}, expected {expected}"
        );
        assert!(c.pending_correction_ms(10_000 * MS + 8_000 * MS).abs() < 5.0);
    }

    #[test]
    fn large_error_jumps_immediately() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.report_position(10_000 * MS, 60_000);
        assert_eq!(c.raw_ms(10_000 * MS), 60_000);
        assert_eq!(c.jump_count(), 1);
        assert_eq!(c.correction_count(), 0);
    }

    #[test]
    fn repeated_small_reports_converge_without_jitter() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        // Player reports a noisy position every 500 ms, always 100 ms behind.
        let mut last = 0u64;
        for i in 1..=40u64 {
            let now = i * 500 * MS;
            let real = i as f64 * 500.0 - 100.0;
            c.report_position(now, real.max(0.0) as u64);
            let pos = c.raw_ms(now);
            assert!(pos + 1 >= last, "no backwards jump: {pos} after {last}");
            last = pos;
        }
        let now = 20_000 * MS;
        let expected = 20_000.0 - 100.0;
        let got = c.raw_ms_at(now);
        assert!(
            (got - expected).abs() < 15.0,
            "got {got} expected {expected}"
        );
        assert_eq!(c.jump_count(), 0);
    }

    #[test]
    fn offsets_apply_to_lyric_time_only() {
        let mut c = SyncClock::new();
        c.reset_track(0, 10_000, None, true);
        assert_eq!(c.lyric_time_ms(0, 50, 0), 10_050);
        assert_eq!(c.lyric_time_ms(0, -50, 25), 9_975);
        assert_eq!(c.raw_ms(0), 10_000);
        assert_eq!(c.lyric_time_ms(0, -20_000, 0), 0);
    }

    #[test]
    fn clamps_to_duration() {
        let mut c = SyncClock::new();
        c.reset_track(0, 99_000, Some(100_000), true);
        assert_eq!(c.raw_ms(5000 * MS), 100_000);
    }

    #[test]
    fn settling_flag() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, false);
        assert!(!c.is_settling(0));
        c.set_playing(0, true);
        assert!(c.is_settling(0));
    }

    #[test]
    fn extrapolates_at_playback_rate() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.set_rate(0, 1.5);
        assert_eq!(c.rate(), 1.5);
        assert_eq!(c.raw_ms(2000 * MS), 3000);
        // A matching report produces no correction.
        c.report_position(4000 * MS, 6000);
        assert_eq!(c.correction_count(), 0);
        assert_eq!(c.jump_count(), 0);
        // Changing the rate re-anchors without a jump.
        let before = c.raw_ms_at(4000 * MS);
        c.set_rate(4000 * MS, 0.5);
        assert!((c.raw_ms_at(4000 * MS) - before).abs() < 0.001);
        assert_eq!(c.raw_ms_at(6000 * MS), 7000.0);
        // Invalid rates fall back to normal speed.
        c.set_rate(6000 * MS, 0.0);
        assert_eq!(c.rate(), 1.0);
        assert_eq!(c.raw_ms_at(7000 * MS), 8000.0);
        c.set_rate(7000 * MS, f64::NAN);
        assert_eq!(c.rate(), 1.0);
        // Extreme rates are clamped.
        c.set_rate(7000 * MS, 100.0);
        assert_eq!(c.rate(), MAX_RATE);
        c.set_rate(7000 * MS, 0.001);
        assert_eq!(c.rate(), MIN_RATE);
    }

    #[test]
    fn rate_change_keeps_pending_correction_continuous() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        // At 10 s the player reports 300 ms behind: smooth correction starts.
        c.report_position(10_000 * MS, 9700);
        let at_change = c.raw_ms_at(10_500 * MS);
        c.set_rate(10_500 * MS, 2.0);
        assert!(
            (c.raw_ms_at(10_500 * MS) - at_change).abs() < 0.001,
            "rate change must not move the clock"
        );
        // The pending correction is kept (negative: the clock is still ahead
        // of the report and has to slow down relative to the new rate).
        assert!(c.pending_correction_ms(10_500 * MS) < -100.0);
        let mut prev = at_change;
        for step in 1..=400u64 {
            let p = c.raw_ms_at(10_500 * MS + step * 25 * MS);
            assert!(p > prev, "clock went backwards at step {step}");
            prev = p;
        }
        // After converging, the clock moves at the new rate.
        let start = c.raw_ms_at(10_500 * MS + 8_000 * MS);
        let later = c.raw_ms_at(10_500 * MS + 9_000 * MS);
        assert!((later - start - 2000.0).abs() < 1.0, "{start} -> {later}");
    }

    #[test]
    fn frozen_positions_are_ignored_while_playing() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, Some(300_000), true);
        c.report_position(600 * MS, 600);
        assert_eq!(c.stale_reports(), 0);
        // Position does not move while the player still says "playing".
        c.report_position(1200 * MS, 600);
        c.report_position(1800 * MS, 600);
        assert_eq!(c.stale_reports(), 2);
        assert_eq!(c.raw_ms(1200 * MS), 1200);
        assert_eq!(c.raw_ms(1800 * MS), 1800);
        assert_eq!(c.jump_count(), 0);
        assert_eq!(c.correction_count(), 0);
        // A real update is accepted and still aligned with the extrapolation.
        c.report_position(2400 * MS, 2400);
        assert_eq!(c.raw_ms(2400 * MS), 2400);
        assert_eq!(c.jump_count(), 0);
        assert_eq!(c.correction_count(), 0);
    }

    #[test]
    fn always_zero_position_does_not_reset_clock() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        let mut prev = 0;
        for i in 1..=100u64 {
            let now = i * 600 * MS;
            c.report_position(now, 0);
            let pos = c.raw_ms(now);
            assert_eq!(
                pos,
                i * 600,
                "a player that always reports 0 must not hold back time"
            );
            assert!(pos >= prev);
            prev = pos;
        }
        assert_eq!(c.jump_count(), 0);
        assert_eq!(c.correction_count(), 0);
        assert_eq!(c.stale_reports(), 100);
    }

    #[test]
    fn frozen_position_then_real_update_resyncs() {
        let mut c = SyncClock::new();
        c.reset_track(0, 10_000, Some(300_000), true);
        // Position frozen at 10 s for 4.8 s while the clock keeps going.
        for i in 1..=8u64 {
            c.report_position(i * 600 * MS, 10_000);
        }
        assert_eq!(c.stale_reports(), 8);
        assert_eq!(c.raw_ms(4800 * MS), 14_800);
        // The next real position is far ahead (seek): immediate resync.
        c.report_position(5400 * MS, 20_000);
        assert_eq!(c.raw_ms(5400 * MS), 20_000);
        assert_eq!(c.jump_count(), 1);
        assert_eq!(c.correction_count(), 0);
    }

    #[test]
    fn slow_rate_never_runs_backwards_after_late_report() {
        let mut c = SyncClock::new();
        c.reset_track(0, 0, None, true);
        c.set_rate(0, MIN_RATE);
        // At 0.25x, a 400 ms lag cannot be absorbed by slowing down without
        // stopping the clock: it resyncs immediately instead.
        assert_eq!(c.raw_ms_at(10_000 * MS), 2500.0);
        c.report_position(10_000 * MS, 2100);
        assert_eq!(c.jump_count(), 1);
        assert_eq!(c.correction_count(), 0);
        assert_eq!(c.raw_ms_at(10_000 * MS), 2100.0);
        // A smaller lag is smoothed and the clock keeps moving forward.
        assert_eq!(c.raw_ms_at(20_000 * MS), 4600.0);
        c.report_position(20_000 * MS, 4450);
        assert_eq!(c.jump_count(), 1);
        assert_eq!(c.correction_count(), 1);
        let mut prev = c.raw_ms_at(20_000 * MS);
        for step in 1..=625u64 {
            let p = c.raw_ms_at(20_000 * MS + step * 16 * MS);
            assert!(p >= prev, "clock went backwards at step {step}");
            prev = p;
        }
        let end = c.raw_ms_at(30_000 * MS);
        assert!((end - 6950.0).abs() < 5.0, "got {end}");
    }

    #[test]
    fn smooth_playback_with_rate_jitter_and_stale_positions() {
        let mut c = SyncClock::new();
        let rate = 1.25;
        c.reset_track(0, 0, Some(600_000), true);
        c.set_rate(0, rate);
        // The player polls every 600 ms and reports a position 220 ms behind
        // the media clock, with ±10 ms jitter; every third report is frozen.
        let true_at = |t_ms: u64| t_ms as f64 * rate;
        let mut last_reported = 0u64;
        let mut next_poll = 600u64;
        let mut last_pos = c.raw_ms_at(0);
        let mut max_step = 0.0f64;
        let end_ms = 60_000u64;
        let mut frame = 0u64;
        while frame * 1000 / 60 <= end_ms {
            let t_ms = frame * 1000 / 60;
            if t_ms >= next_poll {
                let poll = next_poll;
                next_poll += 600;
                let is_frozen = (poll / 600) % 3 == 0;
                if !is_frozen {
                    let jitter = ((poll / 600) % 5) as f64 * 5.0 - 10.0;
                    last_reported = (true_at(poll) - 220.0 + jitter).max(0.0) as u64;
                }
                c.report_position(poll * MS, last_reported);
            }
            let pos = c.raw_ms_at(t_ms * MS);
            if frame > 0 {
                assert!(
                    pos + 1e-6 >= last_pos,
                    "clock went backwards at {t_ms} ms: {pos} < {last_pos}"
                );
                max_step = max_step.max(pos - last_pos);
            }
            last_pos = pos;
            frame += 1;
        }
        // At 60 fps and 1.25x the clock advances about 20.8 ms per frame; a
        // smooth correction never makes it jump.
        assert!(
            max_step < 35.0,
            "display jumped by {max_step} ms in one frame"
        );
        let final_pos = c.raw_ms_at(end_ms * MS);
        let expected = true_at(end_ms) - 220.0;
        assert!(
            (final_pos - expected).abs() < 40.0,
            "final position {final_pos}, expected about {expected}"
        );
        assert_eq!(c.jump_count(), 0);
        assert!(c.stale_reports() >= 20);
    }
}
