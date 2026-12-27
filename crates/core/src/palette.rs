//! Fixed white text palette of the Better Lyrics default theme.
//!
//! Overlayrics does not derive colours from the cover art: the lyrics are
//! always white, as in Better Lyrics. The panel background stays dark so the
//! white text keeps a high contrast.

use serde::{Deserialize, Serialize};

use crate::color::Rgba;

/// Complete set of colours used by the overlay renderer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    /// Sung words, glow and animated dots (white).
    pub accent: Rgba,
    /// Background vocal colour (white).
    pub backing: Rgba,
    /// Background of the overlay panel.
    pub background: Rgba,
    /// Main text colour for the active line (white).
    pub sung: Rgba,
    /// Unsung and inactive lyric text (white, dimmed by the renderer).
    pub unsung: Rgba,
    /// Secondary accent for the side panel details (white).
    pub secondary: Rgba,
}

impl Default for Palette {
    fn default() -> Self {
        Self::better_lyrics()
    }
}

impl Palette {
    /// Better Lyrics look: white lyrics on a dark translucent panel.
    pub fn better_lyrics() -> Self {
        let background = Rgba::from_hex("#0b0b10").unwrap_or(Rgba::BLACK);
        Self {
            accent: Rgba::WHITE,
            backing: Rgba::WHITE,
            background,
            sung: Rgba::WHITE,
            unsung: Rgba::WHITE,
            secondary: Rgba::WHITE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_lyrics_palette_is_white_on_dark() {
        let p = Palette::better_lyrics();
        assert_eq!(p, Palette::default());
        assert_eq!(p.sung, Rgba::WHITE);
        assert_eq!(p.unsung, Rgba::WHITE);
        assert_eq!(p.accent, Rgba::WHITE);
        assert_eq!(p.backing, Rgba::WHITE);
        assert_eq!(p.secondary, Rgba::WHITE);
        assert_eq!(p.background.to_hex(), "#0b0b10");
        assert!(p.background.luminance() < 0.05);
        assert!(p.sung.luminance() > 0.9);
    }
}
