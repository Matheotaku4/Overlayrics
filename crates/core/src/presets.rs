//! Named appearance presets: the default Better Lyrics look (white lyrics),
//! text size presets, opacity presets and the Minimal gaming preset.
//!
//! A preset is an action: it writes a coherent set of values into the
//! configuration. Nothing else is stored, so the settings window, the CLI and
//! the config file always agree.

use crate::config::{Config, OverlayConfig};

/// Grouping used by the settings window and by `overlayrics preset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresetGroup {
    Default,
    Size,
    Opacity,
    Gaming,
}

impl PresetGroup {
    pub const ALL: [PresetGroup; 4] = [
        PresetGroup::Default,
        PresetGroup::Size,
        PresetGroup::Opacity,
        PresetGroup::Gaming,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PresetGroup::Default => "Par défaut",
            PresetGroup::Size => "Taille",
            PresetGroup::Opacity => "Opacité",
            PresetGroup::Gaming => "Jeu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    /// Default preset: Better Lyrics white look.
    BetterLyrics,
    SizeSmall,
    SizeNormal,
    SizeLarge,
    OpacityNormal,
    OpacityLight,
    OpacityNone,
    /// Small lyrics, no background, strong outline: unobtrusive while gaming.
    Minimal,
}

impl Preset {
    pub const ALL: [Preset; 8] = [
        Preset::BetterLyrics,
        Preset::SizeSmall,
        Preset::SizeNormal,
        Preset::SizeLarge,
        Preset::OpacityNormal,
        Preset::OpacityLight,
        Preset::OpacityNone,
        Preset::Minimal,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Preset::BetterLyrics => "better_lyrics",
            Preset::SizeSmall => "size_small",
            Preset::SizeNormal => "size_normal",
            Preset::SizeLarge => "size_large",
            Preset::OpacityNormal => "opacity_normal",
            Preset::OpacityLight => "opacity_light",
            Preset::OpacityNone => "opacity_none",
            Preset::Minimal => "minimal",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Preset::BetterLyrics => "Better Lyrics (par défaut)",
            Preset::SizeSmall => "Petit (30 px)",
            Preset::SizeNormal => "Normal (44 px)",
            Preset::SizeLarge => "Grand (60 px)",
            Preset::OpacityNormal => "Normale (fond 42 %)",
            Preset::OpacityLight => "Légère (fond 22 %)",
            Preset::OpacityNone => "Sans fond (0 %)",
            Preset::Minimal => "Minimal (jeu)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::BetterLyrics => {
                "Look Better Lyrics : texte blanc, taille 44 px, fond translucide à 42 % — le préréglage par défaut"
            }
            Preset::SizeSmall => "Texte de 30 px, interligne 1,20",
            Preset::SizeNormal => "Texte de 44 px, interligne 1,25 (valeur par défaut)",
            Preset::SizeLarge => "Texte de 60 px, interligne 1,25",
            Preset::OpacityNormal => "Overlay à 97 %, fond affiché à 42 %",
            Preset::OpacityLight => "Overlay à 90 %, fond affiché à 22 %",
            Preset::OpacityNone => "Overlay opaque à 100 %, aucun fond",
            Preset::Minimal => {
                "Petites paroles de 26 px, sans fond, contour renforcé, sans titre ni pochette : discret en jeu"
            }
        }
    }

    pub fn group(self) -> PresetGroup {
        match self {
            Preset::BetterLyrics => PresetGroup::Default,
            Preset::SizeSmall | Preset::SizeNormal | Preset::SizeLarge => PresetGroup::Size,
            Preset::OpacityNormal | Preset::OpacityLight | Preset::OpacityNone => {
                PresetGroup::Opacity
            }
            Preset::Minimal => PresetGroup::Gaming,
        }
    }

    pub fn group_presets(group: PresetGroup) -> Vec<Preset> {
        Preset::ALL
            .into_iter()
            .filter(|p| p.group() == group)
            .collect()
    }

    /// Apply the preset to a configuration. Fields outside the preset's scope
    /// (position, font family, style, timing offset…) are kept.
    pub fn apply(self, cfg: &mut Config) {
        let o = &mut cfg.overlay;
        match self {
            Preset::BetterLyrics => default_look(o),
            Preset::SizeSmall => {
                o.font_size = 30.0;
                o.line_height = 1.2;
            }
            Preset::SizeNormal => {
                o.font_size = 44.0;
                o.line_height = 1.25;
            }
            Preset::SizeLarge => {
                o.font_size = 60.0;
                o.line_height = 1.25;
            }
            Preset::OpacityNormal => {
                o.opacity = 0.97;
                o.background = true;
                o.background_opacity = 0.42;
            }
            Preset::OpacityLight => {
                o.opacity = 0.9;
                o.background = true;
                o.background_opacity = 0.22;
            }
            Preset::OpacityNone => {
                o.opacity = 1.0;
                o.background = false;
                o.background_opacity = 0.0;
            }
            Preset::Minimal => {
                // Small lyrics, no background at all and a stronger outline so
                // the text stays readable over a game without hiding it.
                o.font_size = 26.0;
                o.line_height = 1.15;
                o.opacity = 1.0;
                o.background = false;
                o.background_opacity = 0.0;
                o.radius = 0.0;
                o.outline = true;
                o.outline_width = 2.5;
                o.show_cover = false;
                o.show_track_info = false;
                o.show_instrumental = true;
                // Source credits (Unison, lrc.red) must stay visible.
                o.show_credit = true;
            }
        }
    }
}

/// Reference Better Lyrics look: white lyrics, 44 px, translucent dark panel.
fn default_look(o: &mut OverlayConfig) {
    o.font_size = 44.0;
    o.line_height = 1.25;
    o.opacity = 0.97;
    o.background = true;
    o.background_opacity = 0.42;
    o.radius = 22.0;
    o.outline = true;
    o.outline_width = 1.5;
    o.show_cover = true;
    o.show_credit = true;
    o.show_instrumental = true;
    o.show_track_info = true;
}

impl std::str::FromStr for Preset {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let key = s.trim().to_ascii_lowercase();
        let key = key.replace(['é', 'è'], "e");
        match key.as_str() {
            "better_lyrics" | "better-lyrics" | "betterlyrics" | "better lyrics" | "default"
            | "defaut" | "par defaut" => Ok(Preset::BetterLyrics),
            "size_small" | "small" | "petit" | "petite" => Ok(Preset::SizeSmall),
            "size_normal" | "size_medium" | "medium" | "moyen" | "moyenne" => {
                Ok(Preset::SizeNormal)
            }
            "size_large" | "large" | "grand" | "grande" => Ok(Preset::SizeLarge),
            "opacity_normal" | "normal_opacity" | "normale" => Ok(Preset::OpacityNormal),
            "opacity_light" | "light" | "leger" | "legere" => Ok(Preset::OpacityLight),
            "opacity_none" | "none" | "no_background" | "sans_fond" | "sans fond" | "sans-fond"
            | "transparent" => Ok(Preset::OpacityNone),
            "minimal" | "jeu" | "gaming" | "minimal_gaming" | "minimal_jeu" => Ok(Preset::Minimal),
            other => Err(format!(
                "préréglage inconnu : {other} (essayez `overlayrics preset` pour la liste)"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_better_lyrics_preset() {
        let cfg = Config::default();
        assert_eq!(cfg.overlay.font_size, 44.0);
        assert_eq!(cfg.overlay.background_opacity, 0.42);
        assert!(cfg.overlay.background);
        assert_eq!(Preset::BetterLyrics.label(), "Better Lyrics (par défaut)");
        assert_eq!(
            Preset::BetterLyrics
                .description()
                .split('—')
                .next()
                .unwrap()
                .trim(),
            "Look Better Lyrics : texte blanc, taille 44 px, fond translucide à 42 %"
        );
    }

    #[test]
    fn preset_ids_and_aliases_parse() {
        for p in Preset::ALL {
            assert_eq!(p.id().parse::<Preset>().unwrap(), p, "id {}", p.id());
        }
        assert_eq!("défaut".parse::<Preset>().unwrap(), Preset::BetterLyrics);
        assert_eq!("petit".parse::<Preset>().unwrap(), Preset::SizeSmall);
        assert_eq!("grand".parse::<Preset>().unwrap(), Preset::SizeLarge);
        assert_eq!("sans fond".parse::<Preset>().unwrap(), Preset::OpacityNone);
        assert_eq!("jeu".parse::<Preset>().unwrap(), Preset::Minimal);
        // The Apple Music preset was removed in 0.5.0.
        assert!("apple_music".parse::<Preset>().is_err());
        assert!("apple music".parse::<Preset>().is_err());
        assert!("inconnu".parse::<Preset>().is_err());
        assert_eq!(Preset::ALL.len(), 8);
        // Every group lists its presets.
        assert_eq!(Preset::group_presets(PresetGroup::Default).len(), 1);
        assert_eq!(Preset::group_presets(PresetGroup::Size).len(), 3);
        assert_eq!(Preset::group_presets(PresetGroup::Opacity).len(), 3);
        assert_eq!(Preset::group_presets(PresetGroup::Gaming).len(), 1);
    }

    #[test]
    fn better_lyrics_preset_restores_default_look() {
        let mut cfg = Config::default();
        cfg.overlay.font_size = 30.0;
        cfg.overlay.background = false;
        cfg.overlay.background_opacity = 0.0;
        cfg.overlay.show_track_info = false;
        cfg.overlay.position = crate::config::PositionPreset::TopLeft;
        Preset::BetterLyrics.apply(&mut cfg);
        assert_eq!(cfg.overlay.font_size, 44.0);
        assert!(cfg.overlay.background);
        assert_eq!(cfg.overlay.background_opacity, 0.42);
        assert_eq!(cfg.overlay.radius, 22.0);
        assert!(cfg.overlay.show_track_info);
        // Position stays untouched.
        assert_eq!(cfg.overlay.position, crate::config::PositionPreset::TopLeft);
    }

    #[test]
    fn size_presets_change_size_and_spacing() {
        let mut cfg = Config::default();
        Preset::SizeSmall.apply(&mut cfg);
        assert_eq!(
            (cfg.overlay.font_size, cfg.overlay.line_height),
            (30.0, 1.2)
        );
        Preset::SizeLarge.apply(&mut cfg);
        assert_eq!(
            (cfg.overlay.font_size, cfg.overlay.line_height),
            (60.0, 1.25)
        );
        Preset::SizeNormal.apply(&mut cfg);
        assert_eq!(
            (cfg.overlay.font_size, cfg.overlay.line_height),
            (44.0, 1.25)
        );
        // Other settings untouched.
        assert!(cfg.overlay.background);
        assert_eq!(cfg.overlay.background_opacity, 0.42);
    }

    #[test]
    fn opacity_presets_trade_background_for_readability() {
        let mut cfg = Config::default();
        Preset::OpacityNone.apply(&mut cfg);
        assert!(!cfg.overlay.background);
        assert_eq!(cfg.overlay.background_opacity, 0.0);
        assert_eq!(cfg.overlay.opacity, 1.0);
        assert!(cfg.overlay.outline);
        Preset::OpacityLight.apply(&mut cfg);
        assert!(cfg.overlay.background);
        assert_eq!(cfg.overlay.background_opacity, 0.22);
        assert_eq!(cfg.overlay.opacity, 0.9);
        Preset::OpacityNormal.apply(&mut cfg);
        assert_eq!(cfg.overlay.background_opacity, 0.42);
        assert_eq!(cfg.overlay.opacity, 0.97);
    }

    #[test]
    fn minimal_preset_is_small_and_transparent_for_gaming() {
        let mut cfg = Config::default();
        cfg.general.style = crate::config::Style::Scroll;
        cfg.overlay.position = crate::config::PositionPreset::TopRight;
        Preset::Minimal.apply(&mut cfg);
        let o = &cfg.overlay;
        assert_eq!(o.font_size, 26.0);
        assert!(o.font_size <= 30.0);
        assert!(!o.background, "Minimal must not draw a background");
        assert_eq!(o.background_opacity, 0.0);
        assert_eq!(o.opacity, 1.0);
        assert!(o.outline);
        assert!(o.outline_width >= 2.0);
        assert!(!o.show_track_info);
        assert!(!o.show_cover);
        assert!(o.show_credit, "source credit stays visible");
        // The rest of the configuration is preserved.
        assert_eq!(cfg.general.style, crate::config::Style::Scroll);
        assert_eq!(o.position, crate::config::PositionPreset::TopRight);
        cfg.sanitize();
        assert_eq!(cfg.overlay.background_opacity, 0.0);
        assert!(!cfg.overlay.background);
    }
}
