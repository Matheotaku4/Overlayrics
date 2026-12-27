//! Smooth playback clock used to drive the lyric animations.
//!
//! Bluetooth players (AVRCP) and some MPRIS players report a coarse or stale
//! position. The clock keeps its own monotonic time and uses every reported
//! position as an anchor:
//! - small errors are absorbed with an exponential ramp, so the display never
//!   jumps and time never goes backwards;
//! - large errors (seek, skip, replay) trigger an immediate resync;
//! - pause freezes the clock, resume restarts it from the frozen position.

/// Difference above which a reported position is treated as a seek/skip and
/// applied immediately instead of being smoothed.
pub const JUMP_THRESHOLD_MS: f64 = 1200.0;
/// Time constant of the smooth correction, in milliseconds.
pub const CORRECTION_TAU_MS: f64 = 1600.0;
/// Errors smaller than this are ignored (reported position jitter).
pub const DEADBAND_MS: f64 = 20.0;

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
    /// Number of smooth corrections applied so far (diagnostics/tests).
    correction_count: u64,
    jump_count: u64,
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
            correction_count: 0,
            jump_count: 0,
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

    /// Raw internal position at `now_ns` (without offsets).
    pub fn raw_ms_at(&self, now_ns: u64) -> f64 {
        let elapsed = now_ns.saturating_sub(self.anchor_ns) as f64 / 1_000_000.0;
        let mut pos = if self.playing {
            self.base_ms + elapsed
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
            return;
        }
        let internal = self.raw_ms_at(now_ns);
        let error = reported - internal;
        if error.abs() > JUMP_THRESHOLD_MS {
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
}
