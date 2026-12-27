//! Cover art palette extraction and contrast-safe palette derivation.

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::color::{ensure_contrast, hue_distance, Rgba};
use crate::config::{ColorMode, ColorsConfig};

/// Complete set of colours used by the overlay renderer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    /// Sung words, active line tint, glow and dots.
    pub accent: Rgba,
    /// Background vocal colour.
    pub backing: Rgba,
    /// Background of the overlay panel.
    pub background: Rgba,
    /// Main text colour for the active line.
    pub sung: Rgba,
    /// Unsung words on the active line and inactive lines base.
    pub unsung: Rgba,
    /// Secondary accent for the side panel details.
    pub secondary: Rgba,
}

impl Default for Palette {
    fn default() -> Self {
        Self::dark()
    }
}

impl Palette {
    pub fn dark() -> Self {
        let background = Rgba::from_hex("#0b0b10").unwrap_or(Rgba::BLACK);
        let accent = Rgba::from_hex("#ffb4a8").unwrap_or(Rgba::WHITE);
        let secondary = Rgba::from_hex("#e8c27a").unwrap_or(Rgba::WHITE);
        Self::derive(accent, secondary, background)
    }

    /// Build a coherent palette from an accent, a secondary colour and the
    /// background. Text colours always reach readable contrast ratios on dark
    /// as well as on light backgrounds.
    pub fn derive(accent: Rgba, secondary: Rgba, background: Rgba) -> Self {
        let bg = Rgba::opaque(background.r, background.g, background.b);
        let light_bg = bg.luminance() > 0.42;
        let accent = ensure_contrast(accent, bg, 4.5);
        let secondary = ensure_contrast(secondary, bg, 4.5);
        let base_text = if light_bg {
            Rgba::from_oklab([0.18, accent.to_oklab()[1] * 0.3, accent.to_oklab()[2]])
        } else {
            Rgba::opaque(250, 246, 250)
        };
        let sung = ensure_contrast(base_text, bg, 7.0);
        let unsung = ensure_contrast(Rgba::mix(sung, accent, 0.22), bg, 4.5);
        let backing = ensure_contrast(Rgba::mix(secondary, sung, 0.15), bg, 4.5);
        Self {
            accent,
            secondary,
            background: bg,
            sung,
            unsung,
            backing,
        }
    }

    /// Palette for user-chosen colours. The colours are used as given.
    pub fn from_config(colors: &ColorsConfig) -> Self {
        let accent = Rgba::from_hex(&colors.accent).unwrap_or(Rgba::from_hex("#ffb4a8").unwrap());
        let sung = Rgba::from_hex(&colors.sung).unwrap_or(Rgba::WHITE);
        let unsung = Rgba::from_hex(&colors.unsung).unwrap_or(Rgba::WHITE);
        let background = Rgba::from_hex(&colors.background).unwrap_or(Rgba::BLACK);
        let backing = Rgba::from_hex(&colors.backing).unwrap_or(accent);
        Self {
            accent,
            secondary: backing,
            background,
            sung,
            unsung,
            backing,
        }
    }

    /// Resolve the active palette from the config, the cover-derived palette
    /// and the custom fallback.
    pub fn resolve(colors: &ColorsConfig, cover: Option<&Palette>) -> Self {
        match colors.mode {
            ColorMode::Custom => Self::from_config(colors),
            ColorMode::Auto => match cover {
                Some(p) => {
                    // Keep the user's background if they changed it from the default.
                    let custom_bg = Rgba::from_hex(&colors.background).unwrap_or(p.background);
                    Self::derive(p.accent, p.secondary, custom_bg)
                }
                None => {
                    let d = ColorsConfig::default();
                    let a = Rgba::from_hex(&colors.accent)
                        .unwrap_or(Rgba::from_hex(&d.accent).unwrap());
                    let s = Rgba::from_hex(&colors.backing)
                        .unwrap_or(Rgba::from_hex(&d.backing).unwrap());
                    let bg = Rgba::from_hex(&colors.background)
                        .unwrap_or(Rgba::from_hex(&d.background).unwrap());
                    Self::derive(a, s, bg)
                }
            },
        }
    }

    /// Extract a palette from cover art. `background` is the configured
    /// overlay background (dark by default); text contrast is guaranteed
    /// against it.
    pub fn from_cover(img: &RgbaImage, background: Rgba) -> Self {
        let (accent, secondary) = extract_colors(img);
        Self::derive(accent, secondary, background)
    }
}

/// Configuration-free extraction of (accent, secondary) from an image.
pub fn extract_colors(img: &RgbaImage) -> (Rgba, Rgba) {
    const K: usize = 6;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return (
            Rgba::from_hex("#ffb4a8").unwrap(),
            Rgba::from_hex("#e8c27a").unwrap(),
        );
    }
    // Deterministic sampling on a grid of at most 64x64 pixels.
    let step_x = (w / 64).max(1);
    let step_y = (h / 64).max(1);
    let mut samples: Vec<[f32; 3]> = Vec::new();
    let mut weights: Vec<f32> = Vec::new();
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = img.get_pixel(x, y);
            let [r, g, b, a] = p.0;
            if a >= 128 {
                let col = Rgba::opaque(r, g, b);
                let lum = col.luminance();
                // Near-black and near-white pixels carry little hue information.
                if lum > 0.01 && lum < 0.97 {
                    samples.push(col.to_oklab());
                    weights.push(1.0);
                }
            }
            x += step_x;
        }
        y += step_y;
    }
    if samples.len() < K {
        let fallback = Rgba::from_hex("#ffb4a8").unwrap();
        let secondary = Rgba::from_hex("#e8c27a").unwrap();
        return (fallback, secondary);
    }

    // Farthest-point initialization, deterministic.
    let chroma = |lab: [f32; 3]| (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    let first = samples
        .iter()
        .enumerate()
        .max_by(|(i, a), (j, b)| {
            chroma(**a)
                .partial_cmp(&chroma(**b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(i.cmp(j))
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut centers: Vec<[f32; 3]> = vec![samples[first]];
    while centers.len() < K {
        let mut best_idx = 0;
        let mut best_dist = -1.0f32;
        for (i, s) in samples.iter().enumerate() {
            let d = centers
                .iter()
                .map(|c| {
                    let dl = s[0] - c[0];
                    let da = s[1] - c[1];
                    let db = s[2] - c[2];
                    dl * dl + da * da + db * db
                })
                .fold(f32::MAX, f32::min);
            if d > best_dist {
                best_dist = d;
                best_idx = i;
            }
        }
        centers.push(samples[best_idx]);
    }

    let mut assign: Vec<usize> = vec![0; samples.len()];
    for _ in 0..12 {
        let mut changed = false;
        for (i, s) in samples.iter().enumerate() {
            let mut best = 0;
            let mut best_d = f32::MAX;
            for (c, center) in centers.iter().enumerate() {
                let dl = s[0] - center[0];
                let da = s[1] - center[1];
                let db = s[2] - center[2];
                let d = dl * dl + da * da + db * db;
                if d < best_d {
                    best_d = d;
                    best = c;
                }
            }
            if assign[i] != best {
                assign[i] = best;
                changed = true;
            }
        }
        let mut sums = [[0.0f32; 3]; K];
        let mut counts = [0.0f32; K];
        for (i, s) in samples.iter().enumerate() {
            let c = assign[i];
            sums[c][0] += s[0];
            sums[c][1] += s[1];
            sums[c][2] += s[2];
            counts[c] += weights[i];
        }
        for c in 0..K {
            if counts[c] > 0.0 {
                centers[c] = [
                    sums[c][0] / counts[c],
                    sums[c][1] / counts[c],
                    sums[c][2] / counts[c],
                ];
            }
        }
        if !changed {
            break;
        }
    }

    struct Cluster {
        color: Rgba,
        weight: f32,
        chroma: f32,
        hue: f32,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    let total: f32 = weights.iter().sum::<f32>().max(1.0);
    for (c, center) in centers.iter().enumerate() {
        let weight: f32 = samples
            .iter()
            .enumerate()
            .filter(|(i, _)| assign[*i] == c)
            .map(|(i, _)| weights[i])
            .sum();
        if weight <= 0.0 {
            continue;
        }
        let lch = Rgba::from_oklab(*center).to_oklch();
        let color = Rgba::from_oklab(*center);
        clusters.push(Cluster {
            color,
            weight: weight / total,
            chroma: lch[1],
            hue: lch[2],
        });
    }
    if clusters.is_empty() {
        return (
            Rgba::from_hex("#ffb4a8").unwrap(),
            Rgba::from_hex("#e8c27a").unwrap(),
        );
    }

    // Accent: most chromatic cluster with a meaningful weight.
    let score = |c: &Cluster| c.chroma * (0.35 + c.weight.sqrt());
    let accent_cluster = clusters
        .iter()
        .filter(|c| c.weight >= 0.02 && c.chroma >= 0.03)
        .max_by(|a, b| {
            score(a)
                .partial_cmp(&score(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(&clusters[0]);
    let accent = accent_cluster.color;

    // Secondary: different hue if possible, otherwise a lighter variant.
    let secondary = clusters
        .iter()
        .filter(|c| {
            c.weight >= 0.04 && c.chroma >= 0.03 && hue_distance(c.hue, accent_cluster.hue) >= 0.5
        })
        .max_by(|a, b| {
            score(a)
                .partial_cmp(&score(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.color)
        .unwrap_or_else(|| {
            let lch = accent.to_oklch();
            Rgba::from_oklch([
                (lch[0] + 0.12).min(0.92),
                (lch[1] * 0.8).max(0.05),
                lch[2] + 0.9,
            ])
        });

    (accent, secondary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba as Px;

    fn solid(w: u32, h: u32, rgb: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Px(rgb))
    }

    fn two_tone() -> RgbaImage {
        let mut img = RgbaImage::new(80, 80);
        for (x, _y, p) in img.enumerate_pixels_mut() {
            *p = if x < 60 {
                Px([200, 40, 40, 255])
            } else {
                Px([40, 80, 200, 255])
            };
        }
        img
    }

    #[test]
    fn palette_text_is_readable_on_dark_background() {
        let img = two_tone();
        let bg = Rgba::from_hex("#0b0b10").unwrap();
        let p = Palette::from_cover(&img, bg);
        assert!(
            Rgba::contrast(p.accent, p.background) >= 4.5 - 0.01,
            "accent ratio {}",
            Rgba::contrast(p.accent, p.background)
        );
        assert!(Rgba::contrast(p.sung, p.background) >= 4.5);
        assert!(Rgba::contrast(p.unsung, p.background) >= 4.5);
        assert!(Rgba::contrast(p.backing, p.background) >= 4.5);
        // Accent derived from the dominant saturated tone (red), not blue-grey noise.
        let lch = p.accent.to_oklch();
        assert!(lch[1] > 0.05, "accent should stay saturated: {lch:?}");
    }

    #[test]
    fn palette_text_is_readable_on_light_background() {
        let img = two_tone();
        let bg = Rgba::from_hex("#f4f0e8").unwrap();
        let p = Palette::from_cover(&img, bg);
        assert!(Rgba::contrast(p.accent, p.background) >= 4.5 - 0.01);
        assert!(Rgba::contrast(p.sung, p.background) >= 4.5);
        assert!(Rgba::contrast(p.unsung, p.background) >= 4.5);
        assert!(p.sung.luminance() < 0.3, "light background needs dark text");
    }

    #[test]
    fn default_palette_is_complete_and_readable() {
        let p = Palette::dark();
        assert!(Rgba::contrast(p.accent, p.background) >= 4.5 - 0.01);
        assert!(Rgba::contrast(p.sung, p.background) >= 7.0 - 0.01);
        assert!(Rgba::contrast(p.unsung, p.background) >= 4.5 - 0.01);
    }

    #[test]
    fn custom_colors_are_used_as_is() {
        let colors = ColorsConfig {
            mode: ColorMode::Custom,
            accent: "#123456".into(),
            sung: "#abcdef".into(),
            unsung: "#101010".into(),
            background: "#fafafa".into(),
            backing: "#ff00ff".into(),
        };
        let p = Palette::resolve(&colors, None);
        assert_eq!(p.accent, Rgba::from_hex("#123456").unwrap());
        assert_eq!(p.sung, Rgba::from_hex("#abcdef").unwrap());
        assert_eq!(p.unsung, Rgba::from_hex("#101010").unwrap());
        assert_eq!(p.background, Rgba::from_hex("#fafafa").unwrap());
        assert_eq!(p.backing, Rgba::from_hex("#ff00ff").unwrap());
    }

    #[test]
    fn auto_mode_uses_cover_palette_when_available() {
        let colors = ColorsConfig::default();
        let cover = Palette::derive(
            Rgba::from_hex("#30d0a0").unwrap(),
            Rgba::from_hex("#f0a030").unwrap(),
            Rgba::from_hex("#0b0b10").unwrap(),
        );
        let p = Palette::resolve(&colors, Some(&cover));
        assert_eq!(p.accent.to_hex(), cover.accent.to_hex());
        let fallback = Palette::resolve(&colors, None);
        assert_eq!(fallback.accent.to_hex(), colors.accent);
    }

    #[test]
    fn grey_or_tiny_images_do_not_panic() {
        let grey = solid(10, 10, [128, 128, 128, 255]);
        let (a, _b) = extract_colors(&grey);
        assert!(a.a == 255);
        let tiny = solid(1, 1, [10, 20, 30, 255]);
        let _ = extract_colors(&tiny);
        let empty = RgbaImage::new(0, 0);
        let _ = extract_colors(&empty);
    }

    #[test]
    fn extraction_is_deterministic() {
        let img = two_tone();
        let a = extract_colors(&img);
        let b = extract_colors(&img);
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, b.1);
    }
}
