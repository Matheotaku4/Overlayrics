//! Focus look of the lines around the active one: opacity, blur and scale
//! from the Better Lyrics focus lists.

use super::constants::*;
use super::Easing;

/// A piecewise-linear list of focus values, interpolated by whole-line index.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusValues {
    values: Vec<f32>,
}

impl FocusValues {
    pub fn new(values: impl Into<Vec<f32>>) -> Self {
        let values = values.into();
        assert!(!values.is_empty(), "focus list must not be empty");
        Self { values }
    }

    /// Value at a signed fractional distance. Beyond the list, the last value
    /// is held.
    pub fn at(&self, distance: f32) -> f32 {
        let last = self.values.len() - 1;
        if distance <= 0.0 {
            return self.values[0];
        }
        let whole = distance.floor() as usize;
        if whole >= last {
            return *self.values.last().unwrap_or(&0.0);
        }
        let frac = distance - whole as f32;
        self.values[whole] + (self.values[whole + 1] - self.values[whole]) * frac
    }

    /// Raw values of the list.
    pub fn values(&self) -> &[f32] {
        &self.values
    }
}

/// Look of a line: what the renderer applies to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusLook {
    pub opacity: f32,
    pub blur_px: f32,
    pub scale: f32,
}

/// Focus configuration. Better Lyrics ships opacity/focus lists and a resting
/// line scale of `0.95`.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusConfig {
    pub opacity: FocusValues,
    pub blur: FocusValues,
    pub scale: FocusValues,
    pub before_opacity: Option<FocusValues>,
    pub easing: Easing,
}

impl FocusConfig {
    /// Better Lyrics DOM focus: opacity `1 0.9 0.73 0.48 0.25`, blur
    /// `0 0 0 0.4px 1px`, resting scale `0.95`, active scale `1.0`, and
    /// opacity `1 0.78 0.45 0.21` on the already-sung side.
    pub fn better_lyrics() -> Self {
        Self {
            opacity: FocusValues::new(FOCUS_OPACITY.to_vec()),
            blur: FocusValues::new(FOCUS_BLUR.to_vec()),
            scale: FocusValues::new(vec![
                BL_ACTIVE_SCALE,
                BL_REST_SCALE,
                BL_REST_SCALE,
                BL_REST_SCALE,
                BL_REST_SCALE,
            ]),
            before_opacity: Some(FocusValues::new(FOCUS_OPACITY_BEFORE.to_vec())),
            easing: FOCUS_EASING.easing(),
        }
    }

    /// Look of a line `distance` lines away from the active one. `distance`
    /// can be fractional, so lines fade progressively while the focus moves.
    /// The scale is the discrete target of the focus change (`1.0` on the
    /// active line, `0.95` elsewhere); the renderer eases towards it with the
    /// 166 ms line transition.
    pub fn look(&self, distance: f32, base_font_px: f32) -> FocusLook {
        let d = distance.abs();
        let whole = d.floor();
        let frac = self.easing.eval(d - whole);
        let eased = whole + frac;
        let opacity_list = if distance < 0.0 {
            self.before_opacity.as_ref().unwrap_or(&self.opacity)
        } else {
            &self.opacity
        };
        let opacity = opacity_list.at(eased).clamp(0.0, 1.0);
        let blur_units = self.blur.at(eased).max(0.0);
        // Blur levels are pixels at the 40 px reference font, scaled with the
        // actual font size and capped at 6.25 px.
        let blur_px =
            (blur_units * (base_font_px / FOCUS_BLUR_REF_FONT_PX).max(0.5)).min(FOCUS_BLUR_MAX_PX);
        let scale = self
            .scale
            .at(if d < 1e-6 { 0.0 } else { 1.0 })
            .clamp(0.5, 1.2);
        FocusLook {
            opacity,
            blur_px,
            scale,
        }
    }
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self::better_lyrics()
    }
}

/// Opacity of a line on the already-sung side (`before` list of the focus
/// program), blended into `opacity` by fraction `amount` (`0..1`).
pub fn focus_side_adjust(before: bool, distance: f32, opacity: f32) -> f32 {
    if !before {
        return opacity;
    }
    let list = FOCUS_OPACITY_BEFORE;
    let d = distance.abs();
    let whole = d.floor() as usize;
    let last = list.len() - 1;
    if whole >= last {
        return opacity.min(list[last]);
    }
    let frac = d - whole as f32;
    let side = list[whole] + (list[whole + 1] - list[whole]) * frac;
    opacity.min(side)
}

/// Target line scale: active lines use `1.0`, all others `0.95`.
pub fn line_scale_target(is_active: bool) -> f32 {
    if is_active {
        BL_ACTIVE_SCALE
    } else {
        BL_REST_SCALE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_lists_match_the_reference() {
        let focus = FocusConfig::better_lyrics();
        assert_eq!(focus.opacity.values(), &[1.0, 0.9, 0.73, 0.48, 0.25]);
        assert_eq!(focus.blur.values(), &[0.0, 0.0, 0.0, 0.4, 1.0]);
        // Whole-line distances on the not-yet-sung side.
        let at = |d: f32| focus.look(d, 48.0);
        assert_eq!(at(0.0).opacity, 1.0);
        assert_eq!(at(1.0).opacity, 0.9);
        assert_eq!(at(2.0).opacity, 0.73);
        assert_eq!(at(3.0).opacity, 0.48);
        assert_eq!(at(4.0).opacity, 0.25);
        assert_eq!(at(9.0).opacity, 0.25);
        assert_eq!(at(0.0).blur_px, 0.0);
        assert_eq!(at(2.0).blur_px, 0.0);
        assert!((at(3.0).blur_px - 0.4 * 48.0 / 40.0).abs() < 1e-4);
        assert!((at(4.0).blur_px - 1.0 * 48.0 / 40.0).abs() < 1e-4);
        // Blur is capped at 6.25 px.
        assert_eq!(focus.look(4.0, 400.0).blur_px, 6.25);
        // Scale: active 1.0, other lines 0.95.
        assert_eq!(at(0.0).scale, 1.0);
        for d in [0.5f32, 1.0, 2.0, 7.0] {
            assert_eq!(at(d).scale, BL_REST_SCALE);
        }
    }

    #[test]
    fn before_side_uses_its_own_opacity_list() {
        let focus = FocusConfig::better_lyrics();
        for (d, want) in [(1.0, 0.78), (2.0, 0.45), (3.0, 0.21), (8.0, 0.21)] {
            assert!((focus.look(-d, 48.0).opacity - want).abs() < 1e-4, "d={d}");
        }
        // Blur is symmetric (same list both sides).
        assert!((focus.look(-4.0, 40.0).blur_px - 1.0).abs() < 1e-4);
        // Direct helper agrees.
        assert!((focus_side_adjust(true, 1.0, 0.9) - 0.78).abs() < 1e-5);
        assert_eq!(focus_side_adjust(false, 1.0, 0.9), 0.9);
        // At distance 2.5 the before list is between 0.45 and 0.21 (linearly
        // interpolated by the helper): 0.33, which caps opacity 0.5 at 0.33.
        assert!((focus_side_adjust(true, 2.5, 0.5) - 0.33).abs() < 1e-5);
        assert_eq!(focus_side_adjust(true, 2.5, 0.2), 0.2);
    }

    #[test]
    fn fractional_distance_eases_between_two_lines() {
        let focus = FocusConfig::better_lyrics();
        // At distance 0.5 with ease-in-out: progress ease-in-out(0.5) = 0.5,
        // so opacity is halfway between 1.0 and 0.9.
        let mid = focus.look(0.5, 40.0);
        assert!((mid.opacity - 0.95).abs() < 1e-4, "opacity={}", mid.opacity);
        // At distance 0.25: ease-in-out(0.25) = 0.129162.
        let quarter = focus.look(0.25, 40.0);
        let want = 1.0 - 0.1 * 0.129162;
        assert!(
            (quarter.opacity - want).abs() < 1e-4,
            "opacity={}",
            quarter.opacity
        );
        // Between lines 3 and 4 the blur grows from 0.4 to 1.0 px at 40 px.
        let b = focus.look(3.5, 40.0);
        assert!((b.blur_px - 0.7).abs() < 1e-4, "blur={}", b.blur_px);
        // Fractional distance keeps the non-active resting scale.
        assert_eq!(quarter.scale, BL_REST_SCALE);
    }
}
