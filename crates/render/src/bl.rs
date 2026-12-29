//! Adaptateur Overlayrics -> Braccato (moteur de Better Lyrics).
//!
//! Le moteur `braccato-core-rs` (MIT, branche `next` de better-lyrics/braccato)
//! dessine les paroles ; Overlayrics garde le fond, la pochette, l'en-tête, le
//! crédit et le mode édition, puis compose la couche Braccato par-dessus dans
//! la zone des paroles.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use braccato_core_rs::{
    layout::native::Typesetter,
    model::{detect_sync_type, Lyric, LyricPart},
    offscreen::Renderer,
    program::{ThemeProgram, ThemeSource},
    song::{build_song, Decorations},
};
use cosmic_text::fontdb;
use overlayrics_core::color::Rgba;
use overlayrics_core::model::{LyricLine, LyricWord, SyncLevel};
use overlayrics_core::LyricsDoc;

pub use braccato_core_rs::program::{Host, LayoutMode};

use crate::scene::Zone;

/// Polices de repli après la police choisie par l'utilisateur : Satoshi puis
/// les familles Noto (CJK, hébreu, arabe) et quelques familles génériques.
const FALLBACK_FAMILIES: &[&str] = &[
    "Satoshi",
    "Satoshi Variable",
    "Noto Sans",
    "Noto Sans CJK JP",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK KR",
    "Noto Sans Hebrew",
    "Noto Sans Arabic",
    "Noto Sans Thai",
    "Noto Sans Devanagari",
    "DejaVu Sans",
    "Liberation Sans",
    "FreeSans",
];

fn push_words(out: &mut Vec<LyricPart>, words: &[LyricWord], background: bool) {
    for (i, w) in words.iter().enumerate() {
        let mut parts: Vec<(String, u64, u64)> = w
            .parts
            .iter()
            .map(|p| {
                if p.timed {
                    (p.text.clone(), p.start_ms, p.end_ms)
                } else {
                    (p.text.clone(), w.start_ms, w.end_ms)
                }
            })
            .collect();
        if parts.is_empty() {
            parts.push((w.text.clone(), w.start_ms, w.end_ms));
        }
        if i + 1 < words.len() {
            if let Some(last) = parts.last_mut() {
                last.0.push(' ');
            }
        }
        out.extend(parts.into_iter().map(|(text, start, end)| LyricPart {
            words: text,
            start_time_ms: start as f64,
            duration_ms: end.saturating_sub(start) as f64,
            is_background: background,
            ..Default::default()
        }));
    }
}

fn line(l: &LyricLine, rich: bool) -> Lyric {
    let mut parts = Vec::new();
    if rich {
        push_words(&mut parts, &l.words, false);
        if !parts.is_empty() && !l.background.is_empty() {
            if let Some(last) = parts.last_mut() {
                last.words.push(' ');
            }
        }
        push_words(&mut parts, &l.background, true);
    }
    Lyric {
        start_time_ms: l.start_ms as f64,
        duration_ms: l.end_ms.saturating_sub(l.start_ms) as f64,
        words: format!("{} {}", l.text, l.bg_text).trim().to_string(),
        parts: (!parts.is_empty()).then_some(parts),
        agent: l.agent.clone(),
        is_instrumental: l.is_instrumental(),
        ..Default::default()
    }
}

pub fn to_braccato(doc: &LyricsDoc) -> Vec<Lyric> {
    let rich = matches!(doc.sync, SyncLevel::Word | SyncLevel::Syllable);
    doc.lines.iter().map(|l| line(l, rich)).collect()
}

/// Octets des polices système, dans l'ordre de repli.
pub fn system_fonts(families: &[&str]) -> Vec<Vec<u8>> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut out: Vec<Vec<u8>> = Vec::new();
    for family in families {
        let Some(id) = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight: fontdb::Weight::BOLD,
            ..Default::default()
        }) else {
            continue;
        };
        let Some(data) = db.with_face_data(id, |data, _| data.to_vec()) else {
            continue;
        };
        // Un même fichier (ou une collection `.ttc`, enregistrée en entier et
        // lue via fontique) n'est transmis qu'une fois, même si plusieurs
        // familles demandées y vivent.
        if !out.iter().any(|f| f.len() == data.len() && *f == data) {
            out.push(data);
        }
    }
    out
}

/// Pile de polices pour une famille configurée (`None` : police système par
/// défaut), sans doublon, dans l'ordre de repli.
pub fn font_stack(primary: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |name: &str| {
        let name = name.trim();
        if !name.is_empty() && !out.iter().any(|f| f.eq_ignore_ascii_case(name)) {
            out.push(name.to_string());
        }
    };
    if !primary.trim().is_empty() {
        push(primary);
    }
    for family in FALLBACK_FAMILIES {
        push(family);
    }
    out
}

/// Silences instrumentaux à insérer dans la chanson Braccato (points animés
/// du thème entre deux passages chantés).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstrumentalGaps {
    /// Seuil d'un silence, en millisecondes (`instrumental_gap_ms`).
    pub min_gap_ms: u64,
    /// Durée du morceau, pour un silence final.
    pub track_duration_ms: Option<u64>,
}

/// Ajoute les silences instrumentaux de `doc` (intro, interlude, outro d'au
/// moins `min_gap_ms`) comme lignes instrumentales Braccato, dans l'ordre
/// chronologique. `doc.instrumental_gaps` ignore les documents non
/// synchronisés, le mode instrumental seul et les lignes déjà instrumentales.
pub fn insert_instrumental_gaps(lyrics: &mut Vec<Lyric>, doc: &LyricsDoc, gaps: InstrumentalGaps) {
    let found = doc.instrumental_gaps(gaps.min_gap_ms, gaps.track_duration_ms);
    if found.is_empty() {
        return;
    }
    lyrics.extend(found.into_iter().map(|g| Lyric {
        start_time_ms: g.start_ms as f64,
        duration_ms: g.end_ms.saturating_sub(g.start_ms) as f64,
        is_instrumental: true,
        ..Default::default()
    }));
    lyrics.sort_by(|a, b| a.start_time_ms.total_cmp(&b.start_time_ms));
}

/// Contour des glyphes des paroles, dessiné par les ombres du thème Braccato
/// (quatre copies nettes décalées autour de chaque glyphe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineStyle {
    /// Couleur du contour (noir sur texte clair, blanc sur texte sombre).
    pub color: Rgba,
    /// Distance du contour en pixels physiques.
    pub width_px: f32,
}

/// Réglages Overlayrics transmis au thème Braccato.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTweaks {
    /// Taille de police en pixels physiques (`--blyrics-font-size`).
    pub font_px: f32,
    /// Interligne sans unité (`--blyrics-line-height`).
    pub line_height: f32,
    /// Contour des glyphes (`--blyrics-word-text-shadow`).
    pub outline: Option<OutlineStyle>,
}

/// Applique les réglages Overlayrics au thème Braccato résolu et neutralise
/// l'anticipation de défilement propre au rendu hors écran.
fn apply_tweaks(program: &mut ThemeProgram, tweaks: ThemeTweaks) {
    // Le rendu hors écran de Braccato recalcule la cible de défilement sans
    // état : avec l'anticipation par défaut (0,54 s) et le seuil de fin de
    // ligne (0,5 s), la cible saute vers la ligne suivante 0,5 s avant son
    // début, puis le glissement repart de l'ancienne position au changement de
    // ligne : aller et retour à chaque phrase. Sans anticipation, la cible ne
    // change qu'au début d'une ligne ; le défilement anticipé de 0,5 s
    // (`--blyrics-scroll-timing-offset`) et son glissement restent intacts.
    program.settings.early_scroll_consider_s = 0.0;
    program.values.insert(
        "--blyrics-font-size".into(),
        format!("{}px", tweaks.font_px),
    );
    program.values.insert(
        "--blyrics-line-height".into(),
        format!("{}", tweaks.line_height),
    );
    match tweaks.outline.filter(|outline| outline.width_px > 0.0) {
        Some(outline) => {
            program.values.insert(
                "--blyrics-word-text-shadow".into(),
                outline_shadows(outline),
            );
        }
        None => {
            program.values.remove("--blyrics-word-text-shadow");
        }
    }
}

/// Quatre copies nettes du glyphe autour de lui (gauche, droite, haut, bas) :
/// le contour des paroles, comme celui du chrome Overlayrics.
fn outline_shadows(outline: OutlineStyle) -> String {
    let color = outline.color;
    let alpha = f32::from(color.a) / 255.0 * 0.5;
    let rgba = format!("rgba({},{},{},{alpha:.3})", color.r, color.g, color.b);
    let d = outline.width_px;
    [(d, 0.0), (-d, 0.0), (0.0, d), (0.0, -d)]
        .iter()
        .map(|(x, y)| format!("{x:.2}px {y:.2}px 0px {rgba}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Un moteur par morceau. `Renderer` n’est pas `Send` : le créer ET l’utiliser sur le même fil.
pub fn new_renderer(
    doc: &LyricsDoc,
    fonts: Vec<Vec<u8>>,
    size: (u32, u32),
    font_px: f32,
) -> Result<Renderer, String> {
    new_renderer_with(
        doc,
        fonts,
        size,
        Host::default(),
        None,
        ThemeTweaks {
            font_px,
            line_height: 1.25,
            outline: None,
        },
    )
}

/// Même moteur, avec un hôte explicite : mode de disposition (`Scroll` ou
/// `Stage`), taille racine, mouvement réduit et état de lecture. `gaps` ajoute
/// les lignes instrumentales des longs silences ; `tweaks` transmet la taille
/// de police, l'interligne et le contour des glyphes.
pub fn new_renderer_with(
    doc: &LyricsDoc,
    fonts: Vec<Vec<u8>>,
    size: (u32, u32),
    host: Host,
    gaps: Option<InstrumentalGaps>,
    tweaks: ThemeTweaks,
) -> Result<Renderer, String> {
    let mut lyrics = to_braccato(doc);
    if let Some(gaps) = gaps {
        insert_instrumental_gaps(&mut lyrics, doc, gaps);
    }
    let sync = detect_sync_type(&lyrics, false);
    let source: ThemeSource =
        serde_json::from_str(include_str!("default-theme.json")).map_err(|e| e.to_string())?;
    let logical = (size.0 as f32, size.1 as f32);
    let mut program =
        source.select_for_display(sync, host.playing, host.fullscreen, logical, false);
    apply_tweaks(&mut program, tweaks);
    let song = build_song(
        &lyrics,
        &[],
        &Default::default(),
        &program.settings,
        Decorations {
            translations: true,
            romanizations: true,
        },
    );
    let typesetter = if fonts.is_empty() {
        Typesetter::bundled()
    } else {
        Typesetter::new(fonts).ok_or("police invalide")?
    };
    pollster::block_on(Renderer::from_program(
        song, program, host, typesetter, size, false,
    ))
}

/// Empreinte peu coûteuse d'un document : elle change dès que les paroles,
/// les temps ou les mots changent, sans cloner le document à chaque image.
pub fn song_fingerprint(doc: &LyricsDoc) -> u64 {
    let mut h = DefaultHasher::new();
    doc.title.hash(&mut h);
    doc.artist.hash(&mut h);
    doc.sync.rank().hash(&mut h);
    doc.duration_ms.hash(&mut h);
    doc.instrumental_only.hash(&mut h);
    doc.lines.len().hash(&mut h);
    for l in &doc.lines {
        l.start_ms.hash(&mut h);
        l.end_ms.hash(&mut h);
        l.text.hash(&mut h);
        l.bg_text.hash(&mut h);
        l.agent.hash(&mut h);
        l.is_instrumental().hash(&mut h);
        l.words.len().hash(&mut h);
        for w in &l.words {
            w.start_ms.hash(&mut h);
            w.end_ms.hash(&mut h);
            w.text.hash(&mut h);
            w.parts.len().hash(&mut h);
            for p in &w.parts {
                p.text.hash(&mut h);
                p.start_ms.hash(&mut h);
                p.end_ms.hash(&mut h);
                p.timed.hash(&mut h);
            }
        }
        l.background.len().hash(&mut h);
        for w in &l.background {
            w.start_ms.hash(&mut h);
            w.end_ms.hash(&mut h);
            w.text.hash(&mut h);
        }
    }
    h.finish()
}

/// Paramètres de la couche de paroles Braccato, en pixels physiques.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerSpec {
    /// Taille de la zone des paroles (pixels physiques).
    pub size: (u32, u32),
    /// Taille de police en pixels physiques (`font_size × échelle`).
    pub font_px: f32,
    /// Taille racine CSS en pixels physiques (`10 × échelle`).
    pub root: f32,
    /// `LayoutMode::Stage` pour le style karaoké, `Scroll` sinon.
    pub stage: bool,
    pub reduced_motion: bool,
    /// Insère les silences instrumentaux (`show_instrumental`).
    pub instrumental: bool,
    /// Seuil d'un silence instrumental, en millisecondes (`instrumental_gap_ms`).
    pub gap_ms: u64,
    /// Durée du morceau, pour un silence final.
    pub duration_ms: Option<u64>,
    /// Interligne sans unité (`--blyrics-line-height`).
    pub line_height: f32,
    /// Contour des glyphes ; `None` si désactivé ou d'épaisseur nulle.
    pub outline: Option<OutlineStyle>,
}

impl LayerSpec {
    fn gap_settings(&self) -> Option<InstrumentalGaps> {
        self.instrumental.then_some(InstrumentalGaps {
            min_gap_ms: self.gap_ms,
            track_duration_ms: self.duration_ms,
        })
    }
}

/// Une image de la couche de paroles : RGBA8 prémultiplié, `width × height`.
#[derive(Clone)]
pub struct Layer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Clé de reconstruction d'un moteur : document, taille de police, racine,
/// disposition, mouvement réduit, silences instrumentaux, famille, interligne
/// et contour.
type BuildKey = (
    u64,
    u32,
    u32,
    u32,
    bool,
    bool,
    u64,
    Option<u64>,
    String,
    u32,
    Option<(u8, u8, u8, u8, u32)>,
);

/// Calcule la clé de reconstruction d'un moteur pour un document, une famille
/// de polices et des paramètres de couche. Une épaisseur de contour nulle ne
/// dessine rien : elle a la même clé que l'absence de contour.
fn engine_key(doc_id: u64, family: &str, spec: LayerSpec) -> BuildKey {
    let outline = spec
        .outline
        .filter(|outline| outline.width_px > 0.0)
        .map(|outline| {
            (
                outline.color.r,
                outline.color.g,
                outline.color.b,
                outline.color.a,
                outline.width_px.to_bits(),
            )
        });
    (
        doc_id,
        spec.font_px.to_bits(),
        spec.root.to_bits(),
        u32::from(spec.stage),
        spec.reduced_motion,
        spec.instrumental,
        spec.gap_ms,
        spec.duration_ms,
        family.to_string(),
        spec.line_height.to_bits(),
        outline,
    )
}

/// Moteur Braccato persistant : un `Renderer` par morceau, recréé quand les
/// paroles ou les paramètres de thème changent, redimensionné sinon.
///
/// À créer et à utiliser sur un seul fil (le `Renderer` de Braccato n'est pas
/// `Send`).
pub struct LyricsLayer {
    renderer: Option<Renderer>,
    doc: Option<Arc<LyricsDoc>>,
    doc_id: u64,
    build_key: Option<BuildKey>,
    spec: Option<LayerSpec>,
    /// Dernières polices chargées, avec la clé de la famille demandée.
    fonts: Option<(String, Vec<Vec<u8>>)>,
    /// Nombre de moteurs construits (diagnostic).
    builds: u32,
}

impl Default for LyricsLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricsLayer {
    pub fn new() -> Self {
        Self {
            renderer: None,
            doc: None,
            doc_id: 0,
            build_key: None,
            spec: None,
            fonts: None,
            builds: 0,
        }
    }

    pub fn builds(&self) -> u32 {
        self.builds
    }

    fn fonts_for(&mut self, family: &str) -> Vec<Vec<u8>> {
        if let Some((key, fonts)) = &self.fonts {
            if key == family {
                return fonts.clone();
            }
        }
        let stack = font_stack(family);
        let refs: Vec<&str> = stack.iter().map(String::as_str).collect();
        let fonts = system_fonts(&refs);
        self.fonts = Some((family.to_string(), fonts.clone()));
        fonts
    }

    /// Rend la couche de paroles à `time_s` (secondes de paroles ; le moteur
    /// applique lui-même ses avances, ne rien ajouter).
    pub fn render(
        &mut self,
        doc: Arc<LyricsDoc>,
        family: &str,
        spec: LayerSpec,
        time_s: f32,
        playing: bool,
    ) -> Result<Layer, String> {
        let doc_changed = self
            .doc
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &doc));
        let doc_id = if doc_changed {
            self.doc_id.wrapping_add(1)
        } else {
            self.doc_id
        };
        let key = engine_key(doc_id, family, spec);
        if self.renderer.is_none() || self.build_key.as_ref() != Some(&key) {
            let fonts = self.fonts_for(family);
            let host = Host {
                mode: if spec.stage {
                    LayoutMode::Stage
                } else {
                    LayoutMode::Scroll
                },
                root: spec.root,
                reduced_motion: spec.reduced_motion,
                // Les règles « paused » du thème ne sont pas utilisées par le
                // thème par défaut ; `set_playing` suit l'état réel.
                playing: true,
                ..Default::default()
            };
            let mut renderer = new_renderer_with(
                &doc,
                fonts,
                spec.size,
                host,
                spec.gap_settings(),
                ThemeTweaks {
                    font_px: spec.font_px,
                    line_height: spec.line_height,
                    outline: spec.outline,
                },
            )?;
            // Préchauffage : la première image est bien plus lente (shaders,
            // atlas de glyphes, mise en page).
            let _ = renderer.render(time_s);
            self.doc_id = doc_id;
            self.build_key = Some(key);
            self.doc = Some(doc);
            self.spec = Some(spec);
            self.renderer = Some(renderer);
            self.builds += 1;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return Err("moteur Braccato absent".to_string());
        };
        if self.spec != Some(spec) {
            renderer.resize(spec.size)?;
            self.spec = Some(spec);
        }
        renderer.set_playing(playing);
        renderer.render(time_s)?;
        let pixels = renderer.readback()?;
        let (width, height) = spec.size;
        if pixels.len() != (width as usize) * (height as usize) * 4 {
            return Err(format!(
                "taille de couche inattendue : {} octets pour {width}×{height}",
                pixels.len()
            ));
        }
        Ok(Layer {
            width,
            height,
            pixels,
        })
    }
}

/// Compose la couche Braccato (RGBA8 prémultiplié) sur une image Overlayrics
/// (RGBA8 prémultiplié) dans la zone `zone`, avec l'opacité globale `opacity`.
pub fn compose(
    frame: &mut [u8],
    frame_size: (u32, u32),
    zone: &Zone,
    layer: &Layer,
    opacity: f32,
) -> Result<(), String> {
    let (fw, fh) = (frame_size.0 as usize, frame_size.1 as usize);
    if frame.len() != fw * fh * 4 {
        return Err("image de destination de taille inattendue".into());
    }
    let (lw, lh) = (layer.width as usize, layer.height as usize);
    if layer.pixels.len() != lw * lh * 4 {
        return Err("couche de paroles de taille inattendue".into());
    }
    let g = opacity.clamp(0.0, 1.0);
    let x0 = zone.x as usize;
    let y0 = zone.y as usize;
    let cols = lw.min(fw.saturating_sub(x0)).min(zone.w as usize);
    let rows = lh.min(fh.saturating_sub(y0)).min(zone.h as usize);
    if g >= 1.0 {
        for row in 0..rows {
            let src = &layer.pixels[row * lw * 4..(row * lw + cols) * 4];
            let dst_start = ((y0 + row) * fw + x0) * 4;
            let dst = &mut frame[dst_start..dst_start + cols * 4];
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
                let a = s[3] as u32;
                if a == 0 {
                    continue;
                }
                if a == 255 {
                    *d = *s;
                    continue;
                }
                let k = 255 - a;
                for c in 0..3 {
                    d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8;
                }
                d[3] = (a + (d[3] as u32 * k + 127) / 255).min(255) as u8;
            }
        }
    } else {
        for row in 0..rows {
            let src = &layer.pixels[row * lw * 4..(row * lw + cols) * 4];
            let dst_start = ((y0 + row) * fw + x0) * 4;
            let dst = &mut frame[dst_start..dst_start + cols * 4];
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
                let a = s[3] as f32 / 255.0 * g;
                if a <= 0.0 {
                    continue;
                }
                let k = 1.0 - a;
                for c in 0..3 {
                    d[c] = (s[c] as f32 * g + d[c] as f32 * k)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                d[3] = (s[3] as f32 * g + d[3] as f32 * k)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use overlayrics_core::model::{LineKind, LyricPart as CorePart};

    #[test]
    fn compose_uses_premultiplied_over() {
        // 2×1 frame: opaque black on the left, opaque white on the right.
        let mut frame = vec![0, 0, 0, 255, 255, 255, 255, 255];
        // 2×1 layer: half-transparent white on both pixels.
        let layer = Layer {
            width: 2,
            height: 1,
            pixels: vec![128, 128, 128, 128, 128, 128, 128, 128],
        };
        let zone = Zone {
            x: 0,
            y: 0,
            w: 2,
            h: 1,
        };
        compose(&mut frame, (2, 1), &zone, &layer, 1.0).unwrap();
        assert_eq!(&frame[0..4], &[128, 128, 128, 255]);
        assert_eq!(&frame[4..8], &[255, 255, 255, 255]);
    }

    #[test]
    fn compose_respects_zone_and_opacity() {
        let mut frame = vec![0u8; 2 * 2 * 4];
        let layer = Layer {
            width: 1,
            height: 1,
            pixels: vec![200, 100, 50, 255],
        };
        let zone = Zone {
            x: 1,
            y: 1,
            w: 1,
            h: 1,
        };
        compose(&mut frame, (2, 2), &zone, &layer, 0.5).unwrap();
        assert_eq!(&frame[0..4], &[0, 0, 0, 0]);
        assert_eq!(&frame[12..16], &[100, 50, 25, 128]);
    }

    #[test]
    fn fingerprint_tracks_word_times() {
        let a = LyricsDoc::default();
        let b = LyricsDoc {
            title: Some("x".into()),
            ..LyricsDoc::default()
        };
        assert_ne!(song_fingerprint(&a), song_fingerprint(&b));
    }

    #[test]
    fn font_stack_puts_primary_first_without_duplicates() {
        let stack = font_stack("Inter");
        assert_eq!(stack[0], "Inter");
        assert_eq!(stack.iter().filter(|f| *f == "Satoshi").count(), 1);
        let default = font_stack("");
        assert_eq!(default[0], "Satoshi");
        for needed in [
            "Satoshi Variable",
            "Noto Sans CJK JP",
            "Noto Sans Hebrew",
            "Noto Sans Arabic",
        ] {
            assert!(default.iter().any(|f| f == needed), "missing {needed}");
        }
        let dedup = font_stack("Noto Sans");
        assert_eq!(dedup.iter().filter(|f| *f == "Noto Sans").count(), 1);
        assert_eq!(dedup[0], "Noto Sans");
        assert_eq!(dedup[1], "Satoshi");
    }

    fn word(text: &str, start: u64, end: u64) -> LyricWord {
        LyricWord {
            text: text.into(),
            start_ms: start,
            end_ms: end,
            parts: Vec::new(),
        }
    }

    fn line(
        words: Vec<LyricWord>,
        background: Vec<LyricWord>,
        text: &str,
        bg_text: &str,
    ) -> LyricLine {
        let start = words.first().map_or(0, |w| w.start_ms);
        let end = words
            .last()
            .map(|w| w.end_ms)
            .unwrap_or(0)
            .max(background.last().map_or(0, |w| w.end_ms));
        LyricLine {
            start_ms: start,
            end_ms: end,
            agent: Some("v1".into()),
            singer: None,
            kind: LineKind::Lyrics,
            words,
            background,
            text: text.into(),
            bg_text: bg_text.into(),
        }
    }

    #[test]
    fn word_sync_builds_timed_parts_with_spaces() {
        let doc = LyricsDoc {
            sync: SyncLevel::Word,
            lines: vec![line(
                vec![word("She's", 1000, 1400), word("a", 1400, 1700)],
                vec![word("yeah", 1700, 2000)],
                "She's a",
                "yeah",
            )],
            ..LyricsDoc::default()
        };
        let lyrics = to_braccato(&doc);
        assert_eq!(lyrics.len(), 1);
        let l = &lyrics[0];
        assert_eq!(l.start_time_ms, 1000.0);
        assert_eq!(l.duration_ms, 1000.0);
        assert_eq!(l.words, "She's a yeah");
        assert_eq!(l.agent.as_deref(), Some("v1"));
        assert!(!l.is_instrumental);
        let parts = l.parts.as_ref().expect("parties mot à mot");
        let texts: Vec<(&str, f64, f64, bool)> = parts
            .iter()
            .map(|p| {
                (
                    p.words.as_str(),
                    p.start_time_ms,
                    p.duration_ms,
                    p.is_background,
                )
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                ("She's ", 1000.0, 400.0, false),
                ("a ", 1400.0, 300.0, false),
                ("yeah", 1700.0, 300.0, true),
            ]
        );
    }

    #[test]
    fn line_sync_drops_word_timing() {
        let mut doc = LyricsDoc {
            sync: SyncLevel::Line,
            lines: vec![line(
                vec![word("She's", 1000, 1400), word("a", 1400, 1700)],
                vec![],
                "She's a",
                "",
            )],
            ..LyricsDoc::default()
        };
        let lyrics = to_braccato(&doc);
        assert!(lyrics[0].parts.is_none());
        assert_eq!(lyrics[0].words, "She's a");
        doc.sync = SyncLevel::Plain;
        assert!(to_braccato(&doc)[0].parts.is_none());
    }

    #[test]
    fn syllable_parts_keep_their_own_timing() {
        let mut w = word("queen", 2000, 2600);
        w.parts = vec![
            CorePart {
                text: "quee".into(),
                start_ms: 2000,
                end_ms: 2300,
                timed: true,
            },
            CorePart {
                text: "n".into(),
                start_ms: 2300,
                end_ms: 2600,
                timed: true,
            },
        ];
        let doc = LyricsDoc {
            sync: SyncLevel::Syllable,
            lines: vec![line(vec![w], vec![], "queen", "")],
            ..LyricsDoc::default()
        };
        let lyrics = to_braccato(&doc);
        let parts = lyrics[0].parts.as_ref().expect("parties syllabe");
        let texts: Vec<(&str, f64, f64)> = parts
            .iter()
            .map(|p| (p.words.as_str(), p.start_time_ms, p.duration_ms))
            .collect();
        assert_eq!(texts, vec![("quee", 2000.0, 300.0), ("n", 2300.0, 300.0)]);
    }

    #[test]
    fn instrumental_lines_are_flagged() {
        let doc = LyricsDoc {
            lines: vec![LyricLine::instrumental(0, 5000)],
            ..LyricsDoc::default()
        };
        let lyrics = to_braccato(&doc);
        assert!(lyrics[0].is_instrumental);
        assert!(lyrics[0].parts.is_none());
    }

    #[test]
    fn instrumental_gaps_are_inserted_in_order() {
        let mut doc = LyricsDoc {
            sync: SyncLevel::Line,
            lines: vec![
                line(vec![word("a", 9000, 12000)], vec![], "a", ""),
                line(vec![word("b", 20000, 23000)], vec![], "b", ""),
            ],
            ..LyricsDoc::default()
        };
        let mut lyrics = to_braccato(&doc);
        insert_instrumental_gaps(
            &mut lyrics,
            &doc,
            InstrumentalGaps {
                min_gap_ms: 6000,
                track_duration_ms: Some(30000),
            },
        );
        let shape: Vec<(f64, f64, bool)> = lyrics
            .iter()
            .map(|l| (l.start_time_ms, l.duration_ms, l.is_instrumental))
            .collect();
        assert_eq!(
            shape,
            vec![
                (0.0, 9000.0, true),
                (9000.0, 3000.0, false),
                (12000.0, 8000.0, true),
                (20000.0, 3000.0, false),
                (23000.0, 7000.0, true),
            ]
        );
        // Seuil plus haut que chaque silence : rien n'est ajouté.
        let mut plain = to_braccato(&doc);
        insert_instrumental_gaps(
            &mut plain,
            &doc,
            InstrumentalGaps {
                min_gap_ms: 9500,
                track_duration_ms: None,
            },
        );
        assert_eq!(plain.len(), 2);
        // Document non synchronisé : aucun silence.
        doc.sync = SyncLevel::Plain;
        let mut unsynced = to_braccato(&doc);
        insert_instrumental_gaps(
            &mut unsynced,
            &doc,
            InstrumentalGaps {
                min_gap_ms: 1000,
                track_duration_ms: Some(30000),
            },
        );
        assert_eq!(unsynced.len(), 2);
    }

    #[test]
    fn fingerprint_is_stable_and_tracks_word_times() {
        let base = LyricsDoc {
            sync: SyncLevel::Word,
            lines: vec![line(
                vec![word("She's", 1000, 1400), word("a", 1400, 1700)],
                vec![],
                "She's a",
                "",
            )],
            ..LyricsDoc::default()
        };
        let same = base.clone();
        assert_eq!(song_fingerprint(&base), song_fingerprint(&same));
        let mut moved = base.clone();
        moved.lines[0].words[1].start_ms = 1450;
        assert_ne!(song_fingerprint(&base), song_fingerprint(&moved));
        let mut extra = base.clone();
        extra.lines.push(LyricLine::instrumental(2000, 4000));
        assert_ne!(song_fingerprint(&base), song_fingerprint(&extra));
    }

    #[test]
    fn tweaks_forward_line_height_outline_and_disable_early_scroll() {
        let mut program = ThemeProgram::default();
        program.settings.early_scroll_consider_s = 0.54;
        program.values.insert(
            "--blyrics-word-text-shadow".into(),
            "1px 1px 2px black".into(),
        );
        apply_tweaks(
            &mut program,
            ThemeTweaks {
                font_px: 44.0,
                line_height: 1.7,
                outline: Some(OutlineStyle {
                    color: Rgba::opaque(0, 0, 0),
                    width_px: 2.5,
                }),
            },
        );
        assert_eq!(
            program
                .values
                .get("--blyrics-font-size")
                .map(String::as_str),
            Some("44px")
        );
        assert_eq!(
            program
                .values
                .get("--blyrics-line-height")
                .map(String::as_str),
            Some("1.7")
        );
        // Sans cette remise à zéro, la cible de défilement saute vers la ligne
        // suivante puis revient au début de celle-ci (aller-retour par phrase).
        assert_eq!(program.settings.early_scroll_consider_s, 0.0);
        let shadow = program
            .values
            .get("--blyrics-word-text-shadow")
            .expect("contour transmis");
        assert_eq!(shadow.matches("rgba(0,0,0,0.500)").count(), 4);
        for expected in [
            "2.50px 0.00px 0px",
            "-2.50px 0.00px 0px",
            "0.00px 2.50px 0px",
            "0.00px -2.50px 0px",
        ] {
            assert!(
                shadow.contains(expected),
                "ombre manquante : {expected} dans {shadow}"
            );
        }

        // Le moteur relit ces valeurs dans son thème résolu : interligne 1,7 et
        // quatre ombres nettes à ±2,5 px, de la même couleur (noir, alpha 0,5).
        let theme = program.for_viewport(10.0, (1280.0, 720.0));
        assert!((theme.typography.leading - 1.7).abs() < 1e-6);
        let shadows = &theme.typography.shadows;
        assert_eq!(shadows.len(), 4);
        let mut offsets: Vec<(i32, i32)> = shadows
            .iter()
            .map(|(_, x, y, blur)| {
                assert_eq!(*blur, 0.0);
                ((x * 100.0).round() as i32, (y * 100.0).round() as i32)
            })
            .collect();
        offsets.sort();
        assert_eq!(offsets, vec![(-250, 0), (0, -250), (0, 250), (250, 0)]);
        assert!(shadows.iter().all(|shadow| shadow.0 == shadows[0].0));
        let mut white = program.clone();
        apply_tweaks(
            &mut white,
            ThemeTweaks {
                font_px: 44.0,
                line_height: 1.7,
                outline: Some(OutlineStyle {
                    color: Rgba::opaque(255, 255, 255),
                    width_px: 2.5,
                }),
            },
        );
        let white = white.for_viewport(10.0, (1280.0, 720.0));
        assert!(white.typography.shadows[0].0 != shadows[0].0);

        // Contour désactivé ou d'épaisseur nulle : aucune ombre n'est transmise.
        apply_tweaks(
            &mut program,
            ThemeTweaks {
                font_px: 30.0,
                line_height: 1.1,
                outline: Some(OutlineStyle {
                    color: Rgba::opaque(0, 0, 0),
                    width_px: 0.0,
                }),
            },
        );
        assert!(!program.values.contains_key("--blyrics-word-text-shadow"));
        assert_eq!(
            program
                .values
                .get("--blyrics-line-height")
                .map(String::as_str),
            Some("1.1")
        );
        let theme = program.for_viewport(10.0, (1280.0, 720.0));
        assert!((theme.typography.leading - 1.1).abs() < 1e-6);
        assert!(theme.typography.shadows.is_empty());
    }

    #[test]
    fn engine_key_tracks_line_height_and_outline() {
        let base = LayerSpec {
            size: (760, 440),
            font_px: 44.0,
            root: 10.0,
            stage: false,
            reduced_motion: false,
            instrumental: true,
            gap_ms: 7000,
            duration_ms: Some(180_000),
            line_height: 1.25,
            outline: Some(OutlineStyle {
                color: Rgba::opaque(0, 0, 0),
                width_px: 1.875,
            }),
        };
        let key = engine_key(1, "Satoshi", base);
        assert_eq!(key, engine_key(1, "Satoshi", base));
        assert_ne!(key, engine_key(2, "Satoshi", base), "document");
        assert_ne!(key, engine_key(1, "Noto Sans", base), "famille");

        let mut thicker = base;
        thicker.line_height = 1.8;
        assert_ne!(key, engine_key(1, "Satoshi", thicker), "interligne");

        let mut wider = base;
        wider.outline = Some(OutlineStyle {
            color: Rgba::opaque(0, 0, 0),
            width_px: 4.0,
        });
        assert_ne!(key, engine_key(1, "Satoshi", wider), "épaisseur du contour");

        let mut recolored = base;
        recolored.outline = Some(OutlineStyle {
            color: Rgba::opaque(255, 255, 255),
            width_px: 1.875,
        });
        assert_ne!(
            key,
            engine_key(1, "Satoshi", recolored),
            "couleur du contour"
        );

        let mut off = base;
        off.outline = None;
        assert_ne!(key, engine_key(1, "Satoshi", off), "contour désactivé");

        // Une épaisseur nulle ne dessine rien : même clé que sans contour.
        let mut zero = base;
        zero.outline = Some(OutlineStyle {
            color: Rgba::opaque(0, 0, 0),
            width_px: 0.0,
        });
        assert_eq!(
            engine_key(1, "Satoshi", off),
            engine_key(1, "Satoshi", zero)
        );
    }
}
