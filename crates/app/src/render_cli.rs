//! Offscreen snapshot renderer: `overlayrics render --lyrics file.ttml --time 1560 --out frame.png`.
//!
//! Used by the A/B harness against the Better Lyrics browser engine. It needs
//! no Wayland compositor and no D-Bus session: the wgpu renderer draws into
//! its own texture and the PNG is written to disk.
//!
//! A cold renderer treats its first frame as a seek (scroll and focus snap).
//! `--preroll <ms>` first replays the animation from `time - ms` in 20 ms
//! steps, and `--sequence FROM:TO:FPS` renders a playback sequence into a
//! directory (with a 3 s preroll), so scroll curves and focus transitions are
//! sampled at the same point of their timeline as in continuous playback.

use anyhow::{bail, Context, Result};
use overlayrics_core::config::Style;
use overlayrics_core::palette::Palette;
use overlayrics_render::{FrameRequest, Renderer};
use std::path::Path;

/// Step of the preroll replay (ms): small enough that the renderer never sees
/// a time jump (its seek threshold is 500 ms) and line changes are detected
/// within 20 ms of their boundary.
const PREROLL_STEP_MS: u64 = 20;
/// Lead-in used by `--sequence` before its first saved frame (ms).
const SEQUENCE_PREROLL_MS: u64 = 3000;

/// Arguments of the `render` subcommand.
#[derive(Debug, Clone)]
pub struct RenderArgs {
    pub lyrics: String,
    pub time: u64,
    pub out: String,
    pub style: String,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub font_family: String,
    pub background: bool,
    pub outline: bool,
    pub show_credit: bool,
    pub show_track_info: bool,
    pub show_cover: bool,
    pub show_instrumental: bool,
    pub reduced_motion: bool,
    /// Replay this many milliseconds before `time` to build playback state.
    pub preroll_ms: u64,
    /// Playback sequence `FROM:TO:FPS`; `out` is then a directory.
    pub sequence: Option<String>,
}

struct Fixed {
    width: u32,
    height: u32,
    scale: f32,
    style: Style,
    font_family: String,
    font_size: f32,
    line_height: f32,
    background: bool,
    outline: bool,
    show_credit: bool,
    show_track_info: bool,
    show_cover: bool,
    show_instrumental: bool,
    reduced_motion: bool,
}

impl Fixed {
    fn request<'a>(
        &self,
        doc: &'a overlayrics_core::LyricsDoc,
        track_duration: Option<u64>,
        time_ms: u64,
    ) -> FrameRequest<'a> {
        let mut req = FrameRequest::new(
            self.width.max(1),
            self.height.max(1),
            self.scale.max(0.5),
            self.style,
            Palette::better_lyrics(),
        );
        req.font_family = self.font_family.clone();
        req.font_size = self.font_size;
        req.line_height = self.line_height;
        req.background = self.background;
        req.background_opacity = if self.background { 0.42 } else { 0.0 };
        req.outline = self.outline;
        req.show_credit = self.show_credit;
        req.show_track_info = self.show_track_info;
        req.show_cover = self.show_cover;
        req.show_instrumental = self.show_instrumental;
        req.lyrics = Some(doc);
        req.track = None;
        req.time_ms = time_ms;
        req.track_duration_ms = track_duration;
        req.playing = true;
        req.reduced_motion = self.reduced_motion;
        if !self.show_credit {
            req.credit = None;
        }
        req
    }
}

/// Draw one frame; when `out` is given, write it as a PNG with straight alpha.
fn draw(renderer: &mut Renderer, req: &FrameRequest<'_>, out: Option<&Path>) -> Result<()> {
    let mut pixels = renderer.render(req)?;
    let Some(path) = out else {
        return Ok(());
    };
    let w = req.width.max(1);
    let h = req.height.max(1);
    // The renderer returns premultiplied RGBA. PNG stores straight alpha.
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 0 {
            continue;
        }
        if a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let img = image::RgbaImage::from_raw(w, h, pixels)
        .ok_or_else(|| anyhow::anyhow!("tampon d'image de taille inattendue"))?;
    img.save(path)
        .with_context(|| format!("écriture de {} impossible", path.display()))?;
    Ok(())
}

/// Parse `FROM:TO:FPS` (milliseconds, milliseconds, frames per second).
fn parse_sequence(spec: &str) -> Result<(u64, u64, f32)> {
    let mut parts = spec.split(':');
    let (Some(from), Some(to), Some(fps), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        bail!("séquence attendue au format FROM:TO:FPS, reçu « {spec} »");
    };
    let from: u64 = from.parse().context("FROM invalide")?;
    let to: u64 = to.parse().context("TO invalide")?;
    let fps: f32 = fps.parse().context("FPS invalide")?;
    if to < from || !(fps.is_finite() && fps > 0.0) {
        bail!("séquence invalide : {spec}");
    }
    Ok((from, to, fps))
}

/// Render one frame to a PNG, replaying `preroll_ms` before `time` first.
pub fn run(args: &RenderArgs) -> Result<()> {
    if let Some(spec) = &args.sequence {
        return run_sequence(args, spec);
    }
    let style = parse_style(&args.style)?;
    let content = std::fs::read_to_string(&args.lyrics)
        .with_context(|| format!("lecture de {} impossible", args.lyrics))?;
    let doc = overlayrics_core::parse::parse_auto(&content, Some(&args.lyrics))
        .with_context(|| format!("analyse de {} impossible", args.lyrics))?;
    let track_duration = doc
        .lines
        .iter()
        .map(|l| l.end_ms)
        .max()
        .or(doc.duration_ms)
        .map(|d| d.max(args.time + 1));

    let mut renderer = Renderer::new().context("création du moteur de rendu GPU impossible")?;
    tracing::info!("GPU : {}", renderer.gpu_name());
    let fixed = fixed_from(args, style);
    if args.preroll_ms > 0 {
        let start = args.time.saturating_sub(args.preroll_ms);
        let mut t = start;
        while t < args.time {
            let req = fixed.request(&doc, track_duration, t);
            draw(&mut renderer, &req, None)?;
            t += PREROLL_STEP_MS;
        }
    }
    let req = fixed.request(&doc, track_duration, args.time);
    draw(&mut renderer, &req, Some(Path::new(&args.out)))
}

/// Render a 120 fps-style frame sequence into the directory `args.out`.
fn run_sequence(args: &RenderArgs, spec: &str) -> Result<()> {
    let (from, to, fps) = parse_sequence(spec)?;
    let style = parse_style(&args.style)?;
    let content = std::fs::read_to_string(&args.lyrics)
        .with_context(|| format!("lecture de {} impossible", args.lyrics))?;
    let doc = overlayrics_core::parse::parse_auto(&content, Some(&args.lyrics))
        .with_context(|| format!("analyse de {} impossible", args.lyrics))?;
    let track_duration = doc
        .lines
        .iter()
        .map(|l| l.end_ms)
        .max()
        .or(doc.duration_ms)
        .map(|d| d.max(to + 1));
    let out_dir = Path::new(&args.out);
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("création de {} impossible", out_dir.display()))?;

    let mut renderer = Renderer::new().context("création du moteur de rendu GPU impossible")?;
    tracing::info!("GPU : {}", renderer.gpu_name());
    let fixed = fixed_from(args, style);

    // Preroll before the first saved frame so scroll curves, focus and
    // highlight fades are in their playback state at `from`.
    let mut t = from.saturating_sub(SEQUENCE_PREROLL_MS);
    while t < from {
        let req = fixed.request(&doc, track_duration, t);
        draw(&mut renderer, &req, None)?;
        t += PREROLL_STEP_MS;
    }

    let count = (((to - from) as f64 / 1000.0) * f64::from(fps)).round() as u64 + 1;
    for i in 0..count {
        // Same integer-millisecond rounding as tools/ab/capture.mjs.
        let t_ms = ((from as f64 + (i as f64 * 1000.0) / f64::from(fps)).round()) as u64;
        let req = fixed.request(&doc, track_duration, t_ms);
        let path = out_dir.join(format!("rust_{i:04}.png"));
        draw(&mut renderer, &req, Some(&path))?;
        if i % 30 == 0 {
            tracing::info!("frame {i}/{count} t={t_ms} ms");
        }
    }
    Ok(())
}

fn parse_style(name: &str) -> Result<Style> {
    match name.to_ascii_lowercase().as_str() {
        "karaoke" => Ok(Style::Karaoke),
        "scroll" => Ok(Style::Scroll),
        "panel" => Ok(Style::Panel),
        other => bail!("style inconnu « {other} » (karaoke, scroll ou panel)"),
    }
}

fn fixed_from(args: &RenderArgs, style: Style) -> Fixed {
    Fixed {
        width: args.width,
        height: args.height,
        scale: args.scale,
        style,
        font_family: args.font_family.clone(),
        font_size: args.font_size,
        line_height: args.line_height,
        background: args.background,
        outline: args.outline,
        show_credit: args.show_credit,
        show_track_info: args.show_track_info,
        show_cover: args.show_cover,
        show_instrumental: args.show_instrumental,
        reduced_motion: args.reduced_motion,
    }
}
