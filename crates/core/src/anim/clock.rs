//! Playback clock supervision, ported from the Better Lyrics DOM engine
//! (`engine/clock.ts`, `engine/tick.ts`).
//!
//! The clock tracks the last reported media time and play state, detects
//! seeks, freezes on pause, compensates the age of a player snapshot, and can
//! smooth a lagging media clock by slewing the playback rate instead of
//! jumping backwards.

/// Sentinel for "no player snapshot yet" (`NO_PLAYER_SNAPSHOT`).
pub const NO_PLAYER_SNAPSHOT: i64 = -1;
/// A read off by more than this (60 ms) is treated as a seek, not drift.
pub const CLOCK_RESYNC_THRESHOLD_MS: f32 = 60.0;
/// Slew rate of the smooth backward correction (`CLOCK_SLEW_PER_S`).
const CLOCK_SLEW_PER_S: f32 = 0.1;
/// A time difference above 0.5 s is a jump (`TIME_JUMP_THRESHOLD_S`).
pub const TIME_JUMP_THRESHOLD_S: f32 = 0.5;

/// Smoothed playback time (`smoothedPlaybackTime`).
///
/// A read that leads (`error >= 0`) or differs by 60 ms or more is trusted as
/// is. A small backward lag is resisted: the predicted time continues at
/// `playback_rate` and only absorbs a fraction
/// `min(1, elapsed × 0.1)` of the error per read. Returns `raw_time_s` on the
/// first read.
pub fn smoothed_playback_time(
    previous_time_s: f32,
    previous_at_ms: f32,
    raw_time_s: f32,
    now_ms: f32,
    playback_rate: f32,
) -> f32 {
    if previous_at_ms == NO_PLAYER_SNAPSHOT as f32 {
        return raw_time_s;
    }
    let elapsed_s = (now_ms - previous_at_ms).max(0.0) / 1000.0;
    let predicted = previous_time_s + elapsed_s * playback_rate;
    let error_s = raw_time_s - predicted;
    if error_s >= 0.0 || error_s.abs() >= CLOCK_RESYNC_THRESHOLD_MS / 1000.0 {
        return raw_time_s;
    }
    predicted + error_s * (elapsed_s * CLOCK_SLEW_PER_S).min(1.0)
}

/// Result of one clock tick (`Playhead` from `clock.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Playhead {
    /// Time of the current tick, in seconds.
    pub time_s: f32,
    pub is_playing: bool,
    /// True when the reported time jumped by more than 0.5 s.
    pub jumped: bool,
    /// True when a directly-read media clock moved backwards while playing.
    pub media_clock_ran_backwards: bool,
    /// True when the time changed while paused (user seek in a paused player).
    pub seeked_while_paused: bool,
}

/// State of the playback clock (`playbackClock` in `clock.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackClock {
    last_time_s: f32,
    last_play_state: bool,
    last_event_creation_time_ms: i64,
    smoothed_time_s: f32,
    smoothed_at_ms: f32,
    /// Enables the backward-lag smoothing (the DOM engine only does it on
    /// Gecko, where media reads can step by up to 40 ms).
    pub smooth: bool,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackClock {
    pub fn new() -> Self {
        Self {
            last_time_s: 0.0,
            last_play_state: false,
            last_event_creation_time_ms: NO_PLAYER_SNAPSHOT,
            smoothed_time_s: 0.0,
            smoothed_at_ms: NO_PLAYER_SNAPSHOT as f32,
            smooth: false,
        }
    }

    /// Clears the playback history, e.g. when switching songs
    /// (`resetPlaybackClock`).
    pub fn reset(&mut self) {
        self.last_time_s = 0.0;
        self.last_play_state = false;
        self.last_event_creation_time_ms = NO_PLAYER_SNAPSHOT;
        self.smoothed_at_ms = NO_PLAYER_SNAPSHOT as f32;
    }

    /// Advances the clock with one player reading.
    ///
    /// * `reported_time_s`: media time reported by the player.
    /// * `is_playing`: play state.
    /// * `event_creation_time_ms`: optional `Some(ms)` timestamp of a player
    ///   snapshot; `None` means the media clock was read directly.
    /// * `follow_paused_seeks`: whether a time change while paused moves the
    ///   lyrics.
    /// * `playback_rate`: playback speed for snapshot age and smoothing.
    /// * `now_ms`: local monotonic time of the read.
    pub fn advance(
        &mut self,
        reported_time_s: f32,
        is_playing: bool,
        event_creation_time_ms: Option<i64>,
        follow_paused_seeks: bool,
        playback_rate: f32,
        now_ms: f32,
    ) -> Playhead {
        let event_creation_time = event_creation_time_ms.unwrap_or(NO_PLAYER_SNAPSHOT);
        let snapshot_gap_s = if self.last_event_creation_time_ms == NO_PLAYER_SNAPSHOT
            || event_creation_time == NO_PLAYER_SNAPSHOT
        {
            0.0
        } else {
            (event_creation_time - self.last_event_creation_time_ms) as f32 / 1000.0
        };
        let jumped =
            (reported_time_s - self.last_time_s - snapshot_gap_s).abs() > TIME_JUMP_THRESHOLD_S;
        let reads_media_clock_directly = event_creation_time == NO_PLAYER_SNAPSHOT;
        let media_clock_ran_backwards = reads_media_clock_directly
            && is_playing
            && reported_time_s < self.last_time_s - CLOCK_RESYNC_THRESHOLD_MS / 1000.0;
        let seeked_while_paused = follow_paused_seeks
            && !is_playing
            && !self.last_play_state
            && (reported_time_s - self.last_time_s).abs() > 1e-6;

        self.last_time_s = reported_time_s;
        self.last_play_state = is_playing;
        self.last_event_creation_time_ms = event_creation_time;

        let snapshot_age_s = if is_playing && !reads_media_clock_directly {
            ((now_ms - event_creation_time as f32) / 1000.0).max(0.0)
        } else {
            0.0
        };
        let mut time_s = reported_time_s + snapshot_age_s * playback_rate;
        if self.smooth {
            if is_playing && !jumped {
                time_s = smoothed_playback_time(
                    self.smoothed_time_s,
                    self.smoothed_at_ms,
                    time_s,
                    now_ms,
                    playback_rate,
                );
            }
            self.smoothed_time_s = time_s;
            self.smoothed_at_ms = if is_playing {
                now_ms
            } else {
                NO_PLAYER_SNAPSHOT as f32
            };
        }
        Playhead {
            time_s,
            is_playing,
            jumped,
            media_clock_ran_backwards,
            seeked_while_paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_read_snaps_and_forward_errors_snap() {
        // No snapshot yet: raw time is returned.
        assert_eq!(smoothed_playback_time(5.0, -1.0, 7.5, 0.0, 1.0), 7.5);
        // A leading read (topic clock ahead of prediction) is trusted.
        let got = smoothed_playback_time(10.0, 1000.0, 10.12, 1100.0, 1.0);
        assert_eq!(got, 10.12);
        // A large backward error (>= 60ms) is a seek: snap to raw.
        let got = smoothed_playback_time(10.0, 1000.0, 9.0, 1100.0, 1.0);
        assert_eq!(got, 9.0);
    }

    #[test]
    fn small_backward_lag_is_slewed() {
        // Previous at 10.0s at t=1000ms; 100ms later the raw clock only
        // reports 10.07s (predicted 10.10, error -30ms, inside 60ms).
        let got = smoothed_playback_time(10.0, 1000.0, 10.07, 1100.0, 1.0);
        let predicted = 10.1;
        let want = predicted - 0.03 * (0.1 * CLOCK_SLEW_PER_S);
        assert!((got - want).abs() < 1e-5, "got={got}, want={want}");
        // It stays ahead of the raw clock, never jumping backwards from the
        // prediction.
        assert!(got > 10.07);
        // Over a long gap the slew factor caps at 1 and equals raw time.
        let got = smoothed_playback_time(10.0, 1000.0, 19.99, 11000.0, 1.0);
        assert!((got - 19.99).abs() < 1e-4);
    }

    #[test]
    fn clock_freezes_on_pause_and_detects_jumps() {
        let mut clock = PlaybackClock::new();
        // Playing from 0 to 1s in 100ms steps: no jump.
        let mut last = 0.0;
        for step in 0..=10 {
            let t = step as f32 * 0.1;
            let p = clock.advance(t, true, None, false, 1.0, step as f32 * 100.0);
            assert!(!p.jumped, "step {step}");
            assert!(!p.media_clock_ran_backwards);
            assert!((p.time_s - t).abs() < 1e-5);
            last = t;
        }
        assert_eq!(last, 1.0);
        // Pause: time stays where the player paused.
        let p = clock.advance(1.0, false, None, false, 1.0, 1100.0);
        assert!(!p.jumped);
        assert!(!p.is_playing);
        assert_eq!(p.time_s, 1.0);
        // Seek forward while playing: 5s jump flagged, time follows.
        let p = clock.advance(6.0, true, None, false, 1.0, 1200.0);
        assert!(p.jumped);
        assert!((p.time_s - 6.0).abs() < 1e-5);
        // Small backward read while playing: flagged as a backwards media
        // clock, inside the jump threshold.
        let p = clock.advance(5.9, true, None, false, 1.0, 1300.0);
        assert!(!p.jumped);
        assert!(p.media_clock_ran_backwards);
        // A paused seek is ignored unless followPausedSeeks is set.
        let p = clock.advance(5.9, false, None, false, 1.0, 1400.0);
        assert!(!p.seeked_while_paused);
        let p = clock.advance(8.0, false, None, true, 1.0, 1500.0);
        assert!(p.seeked_while_paused);
        assert_eq!(p.time_s, 8.0);
    }

    #[test]
    fn snapshot_age_and_reset() {
        let mut clock = PlaybackClock::new();
        // Player snapshot created 200ms before the read, at 2.0s.
        let now = 1000.0;
        let p = clock.advance(2.0, true, Some((now - 200.0) as i64), false, 1.0, now);
        assert!((p.time_s - 2.2).abs() < 1e-4, "time={}", p.time_s);
        // A snapshot taken at now+100 with the expected time (2.2s) is not a
        // jump; its 100ms age brings the time to 2.3s.
        let p = clock.advance(2.2, true, Some(now as i64), false, 1.0, now + 100.0);
        assert!(!p.jumped);
        assert!((p.time_s - 2.3).abs() < 1e-4, "time={}", p.time_s);
        // Playback rate 2x doubles the snapshot age.
        let mut fast = PlaybackClock::new();
        let p = fast.advance(2.0, true, Some((now - 200.0) as i64), false, 2.0, now);
        assert!((p.time_s - 2.4).abs() < 1e-4);
        // Reset clears the history.
        clock.reset();
        let p = clock.advance(0.0, false, None, false, 1.0, 2000.0);
        assert!(!p.jumped);
        assert_eq!(p.time_s, 0.0);
    }

    #[test]
    fn smoothing_can_be_enabled() {
        let mut clock = PlaybackClock::new();
        clock.smooth = true;
        clock.advance(10.0, true, None, false, 1.0, 1000.0);
        // 100ms later, raw read 40ms behind prediction: smoothed value stays
        // near the prediction and does not step back to the raw read.
        let p = clock.advance(10.06, true, None, false, 1.0, 1100.0);
        assert!(p.time_s > 10.06, "time={}", p.time_s);
        assert!(p.time_s <= 10.1 + 1e-4, "time={}", p.time_s);
        // A jump disables smoothing for that tick.
        let p = clock.advance(20.0, true, None, false, 1.0, 1200.0);
        assert!(p.jumped);
        assert!((p.time_s - 20.0).abs() < 1e-4);
    }
}
