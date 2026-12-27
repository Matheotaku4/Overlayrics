//! TOML configuration with defaults, validation and atomic saving.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The three overlay layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// 1 to 2 large lines, discreet.
    #[default]
    Karaoke,
    /// 3 to 5 lines that scroll around the active one.
    Scroll,
    /// Cover, title, artist and lyrics in a side panel.
    Panel,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Karaoke, Style::Scroll, Style::Panel];

    pub fn next(self) -> Style {
        match self {
            Style::Karaoke => Style::Scroll,
            Style::Scroll => Style::Panel,
            Style::Panel => Style::Karaoke,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Style::Karaoke => "Karaoké",
            Style::Scroll => "Défilement",
            Style::Panel => "Panneau latéral",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Style::Karaoke => "karaoke",
            Style::Scroll => "scroll",
            Style::Panel => "panel",
        }
    }

    /// Default logical size for the overlay, in pixels.
    pub fn default_size(self) -> (u32, u32) {
        match self {
            Style::Karaoke => (920, 200),
            Style::Scroll => (760, 440),
            Style::Panel => (660, 580),
        }
    }
}

impl std::str::FromStr for Style {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "karaoke" | "karaoké" => Ok(Style::Karaoke),
            "scroll" | "défilement" | "defilement" => Ok(Style::Scroll),
            "panel" | "panneau" | "side" | "panneau latéral" => Ok(Style::Panel),
            other => Err(format!("style inconnu : {other}")),
        }
    }
}

/// Lyrics animation engine used by the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnimationStyle {
    /// Better Lyrics default theme: word-by-word highlight, letter wave,
    /// wobble, halo and eased scrolling.
    #[default]
    BetterLyrics,
    /// Apple Music style: feathered sweep, word float and held-word emphasis.
    AppleMusic,
}

impl AnimationStyle {
    pub const ALL: [AnimationStyle; 2] = [AnimationStyle::BetterLyrics, AnimationStyle::AppleMusic];

    pub fn label(self) -> &'static str {
        match self {
            AnimationStyle::BetterLyrics => "Better Lyrics (par défaut)",
            AnimationStyle::AppleMusic => "Apple Music",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            AnimationStyle::BetterLyrics => "better_lyrics",
            AnimationStyle::AppleMusic => "apple_music",
        }
    }
}

impl std::str::FromStr for AnimationStyle {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "better_lyrics" | "better-lyrics" | "betterlyrics" | "better lyrics" | "default"
            | "défaut" | "defaut" | "par défaut" | "par defaut" => {
                Ok(AnimationStyle::BetterLyrics)
            }
            "apple_music" | "apple-music" | "applemusic" | "apple music" | "apple" => {
                Ok(AnimationStyle::AppleMusic)
            }
            other => Err(format!("animation inconnue : {other}")),
        }
    }
}

/// Anchor presets for the overlay on its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PositionPreset {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    #[default]
    BottomCenter,
    BottomRight,
    /// Use the explicit `x` / `y` fields (set by drag in edit mode).
    Custom,
}

impl PositionPreset {
    pub const ALL: [PositionPreset; 10] = [
        PositionPreset::TopLeft,
        PositionPreset::TopCenter,
        PositionPreset::TopRight,
        PositionPreset::CenterLeft,
        PositionPreset::Center,
        PositionPreset::CenterRight,
        PositionPreset::BottomLeft,
        PositionPreset::BottomCenter,
        PositionPreset::BottomRight,
        PositionPreset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PositionPreset::TopLeft => "Haut gauche",
            PositionPreset::TopCenter => "Haut centre",
            PositionPreset::TopRight => "Haut droite",
            PositionPreset::CenterLeft => "Milieu gauche",
            PositionPreset::Center => "Centre",
            PositionPreset::CenterRight => "Milieu droite",
            PositionPreset::BottomLeft => "Bas gauche",
            PositionPreset::BottomCenter => "Bas centre",
            PositionPreset::BottomRight => "Bas droite",
            PositionPreset::Custom => "Personnalisée",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// Palette extracted from the cover art.
    #[default]
    Auto,
    /// Colours chosen in the settings.
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    pub style: Style,
    /// Wayland output name. Empty = primary/default output.
    pub output: String,
    pub hide_on_pause: bool,
    pub hide_without_lyrics: bool,
    /// Frame rate cap while animating (5 to 120).
    pub fps_limit: u32,
    /// Preferred MPRIS player bus name (empty = automatic priority).
    pub preferred_player: String,
    pub autostart: bool,
    /// Minimum gap between two lines to display instrumental dots (ms).
    pub instrumental_gap_ms: u64,
    /// Optional lyrics language hint (unused by providers for now).
    pub language: String,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            style: Style::Karaoke,
            output: String::new(),
            hide_on_pause: false,
            hide_without_lyrics: false,
            fps_limit: 60,
            preferred_player: String::new(),
            autostart: false,
            instrumental_gap_ms: 6000,
            language: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverlayConfig {
    pub position: PositionPreset,
    /// Top-left corner in logical pixels, used when `position = "custom"`.
    pub x: i32,
    pub y: i32,
    pub margin_x: i32,
    pub margin_y: i32,
    /// Logical size. `None` uses the style default size.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Font family name. Empty = system sans-serif.
    pub font_family: String,
    /// Animation engine: Better Lyrics (default) or Apple Music.
    pub animation: AnimationStyle,
    pub font_size: f32,
    pub line_height: f32,
    /// Opacity of the whole overlay (0..1).
    pub opacity: f32,
    /// Draw a translucent rounded background behind the lyrics.
    pub background: bool,
    pub background_opacity: f32,
    pub radius: f32,
    /// Text outline/shadow for readability over bright games.
    pub outline: bool,
    pub outline_width: f32,
    /// Global latency compensation in milliseconds (applied to lyric time).
    pub offset_ms: i32,
    /// Show the cover in the side panel when available.
    pub show_cover: bool,
    /// Show source credit (required for Unison lyrics).
    pub show_credit: bool,
    /// Show the animated dots during instrumental gaps.
    pub show_instrumental: bool,
    /// Show the song title/artist in the karaoke and scroll styles.
    pub show_track_info: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            position: PositionPreset::BottomCenter,
            x: 200,
            y: 600,
            margin_x: 36,
            margin_y: 72,
            width: None,
            height: None,
            font_family: String::new(),
            animation: AnimationStyle::BetterLyrics,
            font_size: 44.0,
            line_height: 1.25,
            opacity: 0.97,
            background: true,
            background_opacity: 0.42,
            radius: 22.0,
            outline: true,
            outline_width: 1.5,
            offset_ms: 0,
            show_cover: true,
            show_credit: true,
            show_instrumental: true,
            show_track_info: true,
        }
    }
}

impl OverlayConfig {
    /// Actual overlay size in logical pixels.
    pub fn size_for(&self, style: Style) -> (u32, u32) {
        let (dw, dh) = style.default_size();
        (
            self.width.unwrap_or(dw).max(160),
            self.height.unwrap_or(dh).max(80),
        )
    }

    /// Top-left position on a screen of the given logical size, clamped so the
    /// overlay stays visible.
    pub fn resolve_xy(&self, screen_w: i32, screen_h: i32, w: i32, h: i32) -> (i32, i32) {
        let mx = self.margin_x.max(0);
        let my = self.margin_y.max(0);
        let left = mx;
        let right = screen_w - w - mx;
        let hcenter = (screen_w - w) / 2;
        let top = my;
        let bottom = screen_h - h - my;
        let vcenter = (screen_h - h) / 2;
        let (x, y) = match self.position {
            PositionPreset::TopLeft => (left, top),
            PositionPreset::TopCenter => (hcenter, top),
            PositionPreset::TopRight => (right, top),
            PositionPreset::CenterLeft => (left, vcenter),
            PositionPreset::Center => (hcenter, vcenter),
            PositionPreset::CenterRight => (right, vcenter),
            PositionPreset::BottomLeft => (left, bottom),
            PositionPreset::BottomCenter => (hcenter, bottom),
            PositionPreset::BottomRight => (right, bottom),
            PositionPreset::Custom => (self.x, self.y),
        };
        let max_x = (screen_w - w).max(0);
        let max_y = (screen_h - h).max(0);
        (x.clamp(0, max_x), y.clamp(0, max_y))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ColorsConfig {
    pub mode: ColorMode,
    pub accent: String,
    pub sung: String,
    pub unsung: String,
    pub background: String,
    pub backing: String,
}

impl Default for ColorsConfig {
    fn default() -> Self {
        Self {
            mode: ColorMode::Auto,
            accent: "#ffb4a8".into(),
            sung: "#ffffff".into(),
            unsung: "#f2e9e4".into(),
            background: "#0b0b10".into(),
            backing: "#e8c27a".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SourcesConfig {
    /// Enabled sources in priority order. Known ids: `betterlyrics`, `unison`, `lrclib`.
    pub order: Vec<String>,
    /// Optional Better Lyrics API key (`X-API-Key`). Cached results work without it.
    pub betterlyrics_api_key: String,
}

pub const SOURCE_IDS: [&str; 3] = ["betterlyrics", "unison", "lrclib"];

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            order: SOURCE_IDS.iter().map(|s| s.to_string()).collect(),
            betterlyrics_api_key: String::new(),
        }
    }
}

impl SourcesConfig {
    /// Valid enabled source ids in order.
    pub fn enabled(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in &self.order {
            let id = id.trim().to_ascii_lowercase();
            if SOURCE_IDS.contains(&id.as_str()) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled().iter().any(|s| s == id)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        let mut list = self.enabled();
        if enabled {
            if !list.iter().any(|s| s == id) {
                list.push(id.to_string());
            }
        } else {
            list.retain(|s| s != id);
        }
        self.order = list;
    }

    pub fn move_source(&mut self, id: &str, delta: i32) {
        let mut list = self.enabled();
        let Some(pos) = list.iter().position(|s| s == id) else {
            return;
        };
        let new_pos = (pos as i32 + delta).clamp(0, list.len() as i32 - 1) as usize;
        if new_pos != pos {
            let item = list.remove(pos);
            list.insert(new_pos, item);
        }
        self.order = list;
    }
}

pub const SHORTCUT_IDS: [&str; 6] = [
    "toggle",
    "edit",
    "offset_plus",
    "offset_minus",
    "next_style",
    "next_lyrics",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ShortcutsConfig {
    pub enabled: bool,
    pub toggle: String,
    pub edit: String,
    pub offset_plus: String,
    pub offset_minus: String,
    pub next_style: String,
    pub next_lyrics: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            toggle: "LOGO+SHIFT+F9".into(),
            edit: "LOGO+SHIFT+F10".into(),
            offset_plus: "LOGO+SHIFT+F11".into(),
            offset_minus: "LOGO+SHIFT+F12".into(),
            next_style: "LOGO+SHIFT+F7".into(),
            next_lyrics: "LOGO+SHIFT+F8".into(),
        }
    }
}

impl ShortcutsConfig {
    pub fn trigger(&self, id: &str) -> &str {
        match id {
            "toggle" => &self.toggle,
            "edit" => &self.edit,
            "offset_plus" => &self.offset_plus,
            "offset_minus" => &self.offset_minus,
            "next_style" => &self.next_style,
            "next_lyrics" => &self.next_lyrics,
            _ => "",
        }
    }

    /// Update the trigger of a shortcut by its identifier.
    pub fn set_trigger(&mut self, id: &str, value: impl Into<String>) {
        let value = value.into();
        match id {
            "toggle" => self.toggle = value,
            "edit" => self.edit = value,
            "offset_plus" => self.offset_plus = value,
            "offset_minus" => self.offset_minus = value,
            "next_style" => self.next_style = value,
            "next_lyrics" => self.next_lyrics = value,
            _ => {}
        }
    }

    pub fn description(id: &str) -> &'static str {
        match id {
            "toggle" => "Afficher ou masquer l'overlay",
            "edit" => "Activer ou quitter le mode édition",
            "offset_plus" => "Avancer les paroles de 50 ms",
            "offset_minus" => "Retarder les paroles de 50 ms",
            "next_style" => "Style suivant",
            "next_lyrics" => "Paroles suivantes",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UpdateConfig {
    /// Check GitHub for a new release at startup and every 6 hours, then show
    /// the result in the settings window.
    pub auto: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { auto: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub overlay: OverlayConfig,
    pub colors: ColorsConfig,
    pub sources: SourcesConfig,
    pub shortcuts: ShortcutsConfig,
    pub update: UpdateConfig,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("lecture de la configuration : {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML invalide : {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("écriture TOML : {0}")]
    TomlSer(#[from] toml::ser::Error),
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = std::fs::read_to_string(path)?;
        let mut cfg: Config = toml::from_str(&text)?;
        cfg.sanitize();
        Ok(cfg)
    }

    /// Load or fall back to defaults, logging the error. Never fails.
    pub fn load_or_default(path: &Path) -> Config {
        match Config::load(path) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("configuration illisible ({e}) : valeurs par défaut utilisées");
                Config::default()
            }
        }
    }

    /// Write to a temporary file then rename, so a crash never truncates the config.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Clamp every value into a sane range and normalize enums/strings.
    pub fn sanitize(&mut self) {
        let g = &mut self.general;
        g.fps_limit = g.fps_limit.clamp(5, 144);
        g.instrumental_gap_ms = g.instrumental_gap_ms.clamp(2000, 60_000);
        g.output = g.output.trim().to_string();
        g.preferred_player = g.preferred_player.trim().to_string();

        let o = &mut self.overlay;
        o.font_size = if o.font_size.is_finite() {
            o.font_size.clamp(12.0, 160.0)
        } else {
            44.0
        };
        o.line_height = if o.line_height.is_finite() {
            o.line_height.clamp(0.9, 2.4)
        } else {
            1.25
        };
        o.opacity = if o.opacity.is_finite() {
            o.opacity.clamp(0.05, 1.0)
        } else {
            0.97
        };
        o.background_opacity = if o.background_opacity.is_finite() {
            o.background_opacity.clamp(0.0, 1.0)
        } else {
            0.42
        };
        o.radius = if o.radius.is_finite() {
            o.radius.clamp(0.0, 120.0)
        } else {
            22.0
        };
        o.outline_width = if o.outline_width.is_finite() {
            o.outline_width.clamp(0.0, 6.0)
        } else {
            1.5
        };
        o.offset_ms = o.offset_ms.clamp(-60_000, 60_000);
        o.margin_x = o.margin_x.clamp(0, 4000);
        o.margin_y = o.margin_y.clamp(0, 4000);
        o.x = o.x.clamp(-8000, 16000);
        o.y = o.y.clamp(-8000, 16000);
        if let Some(w) = o.width {
            o.width = Some(w.clamp(160, 7680));
        }
        if let Some(h) = o.height {
            o.height = Some(h.clamp(80, 4320));
        }
        o.font_family = o.font_family.trim().to_string();

        for c in [
            &mut self.colors.accent,
            &mut self.colors.sung,
            &mut self.colors.unsung,
            &mut self.colors.background,
            &mut self.colors.backing,
        ] {
            if crate::color::Rgba::from_hex(c).is_none() {
                *c = ColorsConfig::default().accent_or(c);
            }
        }

        self.sources.betterlyrics_api_key = self.sources.betterlyrics_api_key.trim().to_string();
        self.sources.order = self.sources.enabled();
    }
}

impl ColorsConfig {
    fn accent_or(&self, field: &str) -> String {
        let d = ColorsConfig::default();
        match field {
            "sung" => d.sung,
            "unsung" => d.unsung,
            "background" => d.background,
            "backing" => d.backing,
            _ => d.accent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip_toml() {
        let mut cfg = Config::default();
        cfg.sanitize();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let cfg: Config = toml::from_str("[general]\nstyle = \"scroll\"\n").unwrap();
        assert_eq!(cfg.general.style, Style::Scroll);
        assert_eq!(cfg.general.fps_limit, 60);
        assert_eq!(cfg.overlay.font_size, 44.0);
        // Automatic updates are on by default, also for older config files.
        assert!(cfg.update.auto);
    }

    #[test]
    fn update_toggle_roundtrips() {
        let mut cfg = Config::default();
        cfg.update.auto = false;
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("[update]"), "{text}");
        let back: Config = toml::from_str(&text).unwrap();
        assert!(!back.update.auto);
    }

    #[test]
    fn sanitize_clamps_values() {
        let mut cfg = Config::default();
        cfg.general.fps_limit = 1000;
        cfg.overlay.font_size = 900.0;
        cfg.overlay.opacity = 5.0;
        cfg.colors.accent = "not-a-color".into();
        cfg.sources.order = vec![
            "lrclib".into(),
            "unknown".into(),
            "lrclib".into(),
            "betterlyrics".into(),
        ];
        cfg.sanitize();
        assert_eq!(cfg.general.fps_limit, 144);
        assert_eq!(cfg.overlay.font_size, 160.0);
        assert_eq!(cfg.overlay.opacity, 1.0);
        assert_eq!(cfg.colors.accent, "#ffb4a8");
        assert_eq!(cfg.sources.order, vec!["lrclib", "betterlyrics"]);
    }

    #[test]
    fn positions_resolve_inside_screen() {
        let mut o = OverlayConfig::default();
        // 1920x1080 screen, 900x200 overlay, margin 36/72.
        assert_eq!(
            o.resolve_xy(1920, 1080, 900, 200),
            ((1920 - 900) / 2, 1080 - 200 - 72)
        );
        o.position = PositionPreset::TopLeft;
        assert_eq!(o.resolve_xy(1920, 1080, 900, 200), (36, 72));
        o.position = PositionPreset::BottomRight;
        assert_eq!(
            o.resolve_xy(1920, 1080, 900, 200),
            (1920 - 900 - 36, 1080 - 200 - 72)
        );
        o.position = PositionPreset::Custom;
        o.x = 5000;
        o.y = -30;
        assert_eq!(o.resolve_xy(1920, 1080, 900, 200), (1020, 0));
    }

    #[test]
    fn animation_style_defaults_and_parses() {
        let cfg = Config::default();
        assert_eq!(cfg.overlay.animation, AnimationStyle::BetterLyrics);
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("animation = \"better_lyrics\""), "{text}");
        let mut cfg = Config::default();
        cfg.overlay.animation = AnimationStyle::AppleMusic;
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.overlay.animation, AnimationStyle::AppleMusic);
        // Older config files without the field fall back to Better Lyrics.
        let old: Config = toml::from_str("[overlay]\nfont_size = 40.0\n").unwrap();
        assert_eq!(old.overlay.animation, AnimationStyle::BetterLyrics);
        assert_eq!(
            "apple music".parse::<AnimationStyle>().unwrap(),
            AnimationStyle::AppleMusic
        );
        assert_eq!(
            "défaut".parse::<AnimationStyle>().unwrap(),
            AnimationStyle::BetterLyrics
        );
        assert!("inconnu".parse::<AnimationStyle>().is_err());
        assert_eq!(AnimationStyle::ALL.len(), 2);
    }

    #[test]
    fn style_cycles_and_parses() {
        assert_eq!(Style::Karaoke.next(), Style::Scroll);
        assert_eq!(Style::Scroll.next(), Style::Panel);
        assert_eq!(Style::Panel.next(), Style::Karaoke);
        assert_eq!("panel".parse::<Style>().unwrap(), Style::Panel);
        assert!("nope".parse::<Style>().is_err());
    }

    #[test]
    fn source_order_helpers() {
        let mut s = SourcesConfig::default();
        assert_eq!(s.enabled(), vec!["betterlyrics", "unison", "lrclib"]);
        s.set_enabled("unison", false);
        assert_eq!(s.enabled(), vec!["betterlyrics", "lrclib"]);
        s.move_source("lrclib", -1);
        assert_eq!(s.enabled(), vec!["lrclib", "betterlyrics"]);
        s.set_enabled("unison", true);
        assert_eq!(s.enabled(), vec!["lrclib", "betterlyrics", "unison"]);
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("overlayrics-cfg-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = Config::default();
        cfg.general.style = Style::Panel;
        cfg.overlay.font_size = 52.0;
        cfg.save(&path).unwrap();
        let back = Config::load(&path).unwrap();
        assert_eq!(back, cfg);
        std::fs::write(&path, "this is not toml [").unwrap();
        let fallback = Config::load_or_default(&path);
        assert_eq!(fallback, Config::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
