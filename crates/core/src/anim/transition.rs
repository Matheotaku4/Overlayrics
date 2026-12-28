//! Interruptible transitions with CSS-transition semantics.
//!
//! A transition remembers where it started, where it goes, when it started
//! and its duration and easing. Calling [`Transition::retarget`] while it runs
//! samples the current value and starts a new transition from there, so a
//! target change mid-flight never jumps back to the beginning.

use super::Easing;

/// A single scalar animated towards a target value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    from: f32,
    to: f32,
    start_ms: f32,
    duration_ms: f32,
    easing: Easing,
}

impl Transition {
    /// A settled transition holding `value`.
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            start_ms: 0.0,
            duration_ms: 0.0,
            easing: Easing::Linear,
        }
    }

    /// Value of the transition at `t_ms`.
    pub fn value(&self, t_ms: f32) -> f32 {
        if self.duration_ms <= 0.0 {
            return self.to;
        }
        let p = (t_ms - self.start_ms) / self.duration_ms;
        if p <= 0.0 {
            return self.from;
        }
        if p >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.easing.eval(p)
    }

    /// Target value of the transition.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// True while the transition has not reached its target yet.
    pub fn is_running(&self, t_ms: f32) -> bool {
        self.duration_ms > 0.0 && t_ms < self.start_ms + self.duration_ms
    }

    /// Move towards `target` starting at `now_ms`.
    ///
    /// When the target is already the current target, nothing changes.
    /// Otherwise the transition restarts from the value sampled at `now_ms`
    /// (CSS transition behaviour, including a reversed transition in progress).
    pub fn retarget(&mut self, target: f32, now_ms: f32, duration_ms: f32, easing: Easing) {
        if (target - self.to).abs() < 1e-6 {
            return;
        }
        let current = self.value(now_ms);
        self.from = current;
        self.to = target;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms.max(0.0);
        self.easing = easing;
    }

    /// Snap to `target` with no animation (used on seeks and document changes).
    pub fn snap(&mut self, target: f32) {
        self.from = target;
        self.to = target;
        self.duration_ms = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::constants::LINE_SCALE_MS;

    #[test]
    fn retarget_samples_the_current_value() {
        let mut tr = Transition::new(0.95);
        tr.retarget(1.0, 0.0, LINE_SCALE_MS, Easing::Ease);
        // Mid-way the value is between 0.95 and 1.0.
        let mid = tr.value(83.0);
        assert!(mid > 0.95 && mid < 1.0, "mid={mid}");
        // Interrupt at 83 ms: reverse to 0.95 from the current value.
        tr.retarget(0.95, 83.0, LINE_SCALE_MS, Easing::Ease);
        // No jump at the interruption point.
        assert!((tr.value(83.0) - mid).abs() < 1e-4);
        // It moves back down from there and settles at 0.95.
        assert!(tr.value(83.0 + 60.0) < mid);
        assert!((tr.value(83.0 + LINE_SCALE_MS) - 0.95).abs() < 1e-5);
        // A second identical target is a no-op.
        let before = tr;
        tr.retarget(0.95, 300.0, LINE_SCALE_MS, Easing::Ease);
        assert_eq!(tr, before);
    }

    #[test]
    fn scale_transition_matches_chrome_waapi_samples() {
        // Chrome 159: scale(0.95) -> scale(1) over 166 ms with `ease`.
        let mut tr = Transition::new(0.95);
        tr.retarget(1.0, 0.0, LINE_SCALE_MS, Easing::Ease);
        let samples = [
            (0.0, 0.95),
            (41.5, 0.970426),
            (83.0, 0.99012),
            (124.5, 0.998023),
            (166.0, 1.0),
        ];
        for (t, want) in samples {
            let got = tr.value(t);
            assert!((got - want).abs() < 1e-4, "t={t}: got {got}, want {want}");
        }
        // After the end the transition holds the target.
        assert_eq!(tr.value(500.0), 1.0);
        assert!(!tr.is_running(200.0));
    }

    #[test]
    fn snap_and_zero_duration_are_instant() {
        let mut tr = Transition::new(0.95);
        tr.snap(1.0);
        assert_eq!(tr.value(0.0), 1.0);
        assert!(!tr.is_running(0.0));
        tr.retarget(0.95, 10.0, 0.0, Easing::Ease);
        assert_eq!(tr.value(10.0), 0.95);
        assert_eq!(tr.value(9.0), 0.95);
    }
}
