//! Colour type shared by the palette and the renderer.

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
        assert_eq!(Rgba::WHITE.luminance(), 1.0);
        assert_eq!(Rgba::BLACK.luminance(), 0.0);
    }
}
