//! Colour utilities: hex parsing, WCAG contrast, OKLab/OKLCH conversions.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for Rgba {
    fn default() -> Self {
        Self::WHITE
    }
}

impl Rgba {
    pub const WHITE: Rgba = Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const BLACK: Rgba = Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn opaque(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Parse `#rrggbb`, `#rrggbbaa` or `#rgb`.
    pub fn from_hex(input: &str) -> Option<Self> {
        let s = input.trim().trim_start_matches('#');
        let hex = |c: u8| -> Option<u8> { (c as char).to_digit(16).map(|d| d as u8) };
        let b = s.as_bytes();
        match b.len() {
            3 => {
                let r = hex(b[0])?;
                let g = hex(b[1])?;
                let bl = hex(b[2])?;
                Some(Self::opaque(r * 17, g * 17, bl * 17))
            }
            6 => {
                let r = hex(b[0])? * 16 + hex(b[1])?;
                let g = hex(b[2])? * 16 + hex(b[3])?;
                let bl = hex(b[4])? * 16 + hex(b[5])?;
                Some(Self::opaque(r, g, bl))
            }
            8 => {
                let r = hex(b[0])? * 16 + hex(b[1])?;
                let g = hex(b[2])? * 16 + hex(b[3])?;
                let bl = hex(b[4])? * 16 + hex(b[5])?;
                let a = hex(b[6])? * 16 + hex(b[7])?;
                Some(Self::new(r, g, bl, a))
            }
            _ => None,
        }
    }

    /// `#rrggbb` (alpha kept separately with [`Rgba::with_alpha`]).
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self {
            a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    /// Straight-alpha floats in `[0, 1]`.
    pub fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    /// Premultiplied floats in `[0, 1]` for GPU blending.
    pub fn to_premultiplied(self) -> [f32; 4] {
        let [r, g, b, a] = self.to_f32();
        [r * a, g * a, b * a, a]
    }

    /// WCAG relative luminance.
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let s = c as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// WCAG contrast ratio between two opaque colours (1..21).
    pub fn contrast(a: Rgba, b: Rgba) -> f32 {
        let la = a.luminance();
        let lb = b.luminance();
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Linear-light RGB in `[0, 1]`.
    pub fn to_linear(self) -> [f32; 3] {
        let f = |c: u8| {
            let s = c as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        [f(self.r), f(self.g), f(self.b)]
    }

    pub fn from_linear(rgb: [f32; 3]) -> Self {
        let f = |c: f32| {
            let c = c.clamp(0.0, 1.0);
            let s = if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Self::opaque(f(rgb[0]), f(rgb[1]), f(rgb[2]))
    }

    /// OKLab (L, a, b), with L in `[0, 1]`.
    pub fn to_oklab(self) -> [f32; 3] {
        let [r, g, b] = self.to_linear();
        let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
        let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
        let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
        let l_ = l.cbrt();
        let m_ = m.cbrt();
        let s_ = s.cbrt();
        [
            0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
            1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
            0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
        ]
    }

    pub fn from_oklab(lab: [f32; 3]) -> Self {
        let [l, a, b] = lab;
        let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
        let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
        let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
        let l3 = l_ * l_ * l_;
        let m3 = m_ * m_ * m_;
        let s3 = s_ * s_ * s_;
        let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
        let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
        let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
        Self::from_linear([r, g, bl])
    }

    /// OKLCH (lightness, chroma, hue in radians).
    pub fn to_oklch(self) -> [f32; 3] {
        let [l, a, b] = self.to_oklab();
        let c = (a * a + b * b).sqrt();
        let h = b.atan2(a);
        [l, c, h]
    }

    pub fn from_oklch(lch: [f32; 3]) -> Self {
        let [l, c, h] = lch;
        Self::from_oklab([l, c * h.cos(), c * h.sin()])
    }

    /// Mix two colours in sRGB space.
    pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let lerp = |x: u8, y: u8| -> u8 {
            (x as f32 + (y as f32 - x as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgba::new(
            lerp(a.r, b.r),
            lerp(a.g, b.g),
            lerp(a.b, b.b),
            lerp(a.a, b.a),
        )
    }
}

/// Angle difference between two hues, in `[0, π]`.
pub fn hue_distance(h1: f32, h2: f32) -> f32 {
    let d = (h1 - h2).abs() % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        std::f32::consts::TAU - d
    } else {
        d
    }
}

/// Adjust the lightness of `fg` in OKLCH until its WCAG contrast against `bg`
/// reaches `min_ratio`. Moves toward white when `bg` is dark, toward black
/// when `bg` is light. Returns the original colour if no adjustment is needed.
pub fn ensure_contrast(fg: Rgba, bg: Rgba, min_ratio: f32) -> Rgba {
    if Rgba::contrast(fg, bg) >= min_ratio {
        return fg;
    }
    let [l, c, h] = fg.to_oklch();
    let bg_l = bg.luminance();
    let target_light = bg_l < 0.4;
    // Try increasing (dark bg) or decreasing (light bg) lightness.
    let mut best = fg;
    let mut best_ratio = Rgba::contrast(fg, bg);
    for i in 1..=40 {
        let step = i as f32 / 40.0;
        let new_l = if target_light {
            l + (1.0 - l) * step
        } else {
            l * (1.0 - step)
        };
        let candidate = Rgba::from_oklch([new_l.clamp(0.0, 1.0), c, h]);
        let ratio = Rgba::contrast(candidate, bg);
        if ratio > best_ratio {
            best_ratio = ratio;
            best = candidate;
        }
        if ratio >= min_ratio {
            return candidate;
        }
    }
    // Fall back to pure white or black, whichever contrasts more.
    let white = Rgba::contrast(Rgba::WHITE, bg);
    let black = Rgba::contrast(Rgba::BLACK, bg);
    if white >= black && white > best_ratio {
        Rgba::WHITE
    } else if black > best_ratio {
        Rgba::BLACK
    } else {
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = Rgba::from_hex("#ffb4a8").unwrap();
        assert_eq!(c, Rgba::opaque(255, 180, 168));
        assert_eq!(c.to_hex(), "#ffb4a8");
        assert_eq!(
            Rgba::from_hex("#abc").unwrap(),
            Rgba::opaque(0xaa, 0xbb, 0xcc)
        );
        assert_eq!(Rgba::from_hex("#11223380").unwrap().a, 0x80);
        assert!(Rgba::from_hex("zzz").is_none());
        assert!(Rgba::from_hex("#12345").is_none());
    }

    #[test]
    fn oklab_roundtrip_is_accurate() {
        for hex in [
            "#ffb4a8", "#0b0b10", "#ffffff", "#000000", "#3a7bd5", "#e8c27a",
        ] {
            let c = Rgba::from_hex(hex).unwrap();
            let back = Rgba::from_oklab(c.to_oklab());
            assert!((c.r as i32 - back.r as i32).abs() <= 2, "{hex} -> {back:?}");
            assert!((c.g as i32 - back.g as i32).abs() <= 2, "{hex} -> {back:?}");
            assert!((c.b as i32 - back.b as i32).abs() <= 2, "{hex} -> {back:?}");
            let back2 = Rgba::from_oklch(c.to_oklch());
            assert!((c.r as i32 - back2.r as i32).abs() <= 3);
        }
    }

    #[test]
    fn contrast_ratios_match_wcag() {
        let r = Rgba::contrast(Rgba::WHITE, Rgba::BLACK);
        assert!((r - 21.0).abs() < 0.01);
        assert!((Rgba::contrast(Rgba::WHITE, Rgba::WHITE) - 1.0).abs() < 0.01);
    }

    #[test]
    fn ensure_contrast_fixes_dark_and_light_backgrounds() {
        let bg_dark = Rgba::from_hex("#0b0b10").unwrap();
        let bg_light = Rgba::from_hex("#f5f1ea").unwrap();
        let faint = Rgba::from_hex("#3a3a5a").unwrap();
        let on_dark = ensure_contrast(faint, bg_dark, 4.5);
        assert!(
            Rgba::contrast(on_dark, bg_dark) >= 4.5 - 0.01,
            "ratio {}",
            Rgba::contrast(on_dark, bg_dark)
        );
        let bright = Rgba::from_hex("#fff0c0").unwrap();
        let on_light = ensure_contrast(bright, bg_light, 4.5);
        assert!(
            Rgba::contrast(on_light, bg_light) >= 4.5 - 0.01,
            "ratio {}",
            Rgba::contrast(on_light, bg_light)
        );
        // Already readable colours are left unchanged.
        assert_eq!(ensure_contrast(Rgba::WHITE, bg_dark, 4.5), Rgba::WHITE);
    }
}
