//! Better Lyrics animation math, ported from the Braccato DOM / Web
//! Animations engine.
//!
//! # Source choice
//!
//! The mission asks to port the DOM / Web Animations engine of Braccato, not
//! the native WebGPU renderer. `@braccato/core` `1.22.0` (commit
//! `b5b9571e7d8a8d72f705a38e18c285175c30b3ed`, published 2026-11-20) is that
//! DOM engine; the extension `v3.2.0.3` (tag `v3.2.0.3-canary`, commit
//! `76e6475addd763ec7834ba63b13d483b908a0705`) depends on it. The newer
//! `@braccato/core` `2.0.0-beta.39` is a native WebAssembly package without
//! public source and its rendering constants are deliberately NOT used here.
//! Every constant in this module comes from the DOM engine or from the
//! extension's default theme; [`docs/ANIMATION_REFERENCE.md`] lists the file,
//! line and commit of each value.
//!
//! The module is pure: no I/O, no GPU, no wall clock. Callers pass times in
//! milliseconds and receive positions in pixels, em fractions or `0..1`
//! factors.
//!
//! # Layout
//!
//! * [`constants`]: every reference value with its source.
//! * [`easing`]: exact CSS `cubic-bezier()` solver.
//! * [`transition`]: interruptible scalar transitions (CSS transition rules).
//! * [`focus`]: focus opacity/blur/scale lists of the lines around the active
//!   line.
//! * [`word`]: sweep edges and mask, glow, wobble, letter wave and highlight
//!   fades.
//! * [`scroll`]: lookahead focus, grouped scroll target, side-dependent
//!   durations, stagger scale and additive motion curves.
//! * [`clock`]: playback clock supervision (pause, seek, snapshot age,
//!   optional drift smoothing).
//!
//! [`docs/ANIMATION_REFERENCE.md`]: ../../../docs/ANIMATION_REFERENCE.md

pub mod clock;
pub mod constants;
pub mod easing;
pub mod focus;
pub mod scroll;
pub mod transition;
pub mod word;

pub use clock::*;
pub use constants::*;
pub use easing::*;
pub use focus::*;
pub use scroll::*;
pub use transition::*;
pub use word::*;

/// Glow alpha (`--blyrics-glow-color`, white at 50 %).
pub const GLOW_OPACITY: f32 = GLOW_COLOR_ALPHA;

/// Old name of the long-word emphasis scale.
pub const LONG_NOTE_SWELL: f32 = LETTER_WAVE_EMPHASIS;

/// Target scale of the active line (`1.0`).
pub fn bl_line_scale(is_active: bool) -> f32 {
    line_scale_target(is_active)
}
