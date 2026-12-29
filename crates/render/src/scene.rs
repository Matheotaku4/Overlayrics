//! Scene building: turns a [`FrameRequest`] into draw lists (rounded shapes and
//! textured glyph quads) for the parts Overlayrics still draws itself: the
//! background, the cover art, the track header, the credit, empty states and
//! the edit overlay. The lyric lines are drawn by the Braccato engine (see
//! [`crate::bl`]) in the zone computed here and composed over this scene. All
//! coordinates are physical pixels.

use std::collections::HashMap;

use anyhow::Result;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use overlayrics_core::color::Rgba;
use overlayrics_core::config::Style;
use overlayrics_core::palette::Palette;
use overlayrics_core::LyricsDoc;

use crate::FrameRequest;

pub const MODE_SOLID: u8 = 0;
pub const MODE_IMAGE: u8 = 1;
pub const MODE_RING: u8 = 2;

/// A textured glyph quad.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlyphDraw {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// `[u0, v0, u1, v1]` in the glyph atlas.
    pub uv: [f32; 4],
    /// Colour of a plain glyph (background text, header, credit).
    pub color_a: [f32; 4],
    /// Colour of the sung overlay (sweep glyphs) or glow source coverage.
    /// The chrome only draws plain glyphs, so it matches `color_a`.
    pub color_b: [f32; 4],
    /// Sweep stops `(e0, e1)` in widths of the timed part.
    pub sweep: [f32; 2],
    /// Glyph span in widths of the timed part: `(offset, width)`.
    pub word: [f32; 2],
    /// Draw the glyph as a sweep-masked overlay (`color_b`, alpha x lit).
    pub use_sweep: bool,
    /// Mirror the sweep for right-to-left words.
    pub rtl: bool,
    pub is_color: bool,
    /// Render white coverage of the lit overlay (source of a glow layer).
    pub mask: bool,
}

/// What the renderer must do with a batch of glyph instances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlyphEffect {
    /// Draw straight onto the target.
    Direct,
    /// Render to a scratch layer, blur with a Gaussian of `sigma_px` and
    /// composite the layer (focus blur).
    FocusBlur { sigma_px: f32 },
    /// Render the mask glyphs to a scratch layer, blur with `sigma_px` and
    /// composite white at 50 % alpha (word glow).
    Glow { sigma_px: f32 },
}

/// A range of glyphs drawn with one effect, in paint order.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphBatch {
    pub start: u32,
    pub end: u32,
    pub effect: GlyphEffect,
}

/// A rounded shape (panel, cover art, dot, ring, handle).
#[derive(Clone, Copy, Debug, Default)]
pub struct ShapeDraw {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub border: f32,
    pub color: [f32; 4],
    /// `MODE_SOLID`, `MODE_IMAGE` or `MODE_RING`.
    pub mode: u8,
}

/// A glyph bitmap waiting to be uploaded into the GPU atlas.
#[derive(Clone, Debug)]
pub struct GlyphUpload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Everything the GPU needs for one frame.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub shapes: Vec<ShapeDraw>,
    pub glyphs: Vec<GlyphDraw>,
    pub batches: Vec<GlyphBatch>,
    pub glyph_uploads: Vec<GlyphUpload>,
    pub atlas_reset: bool,
}

impl Scene {
    /// Append glyphs and record the effect applied to them.
    pub fn add_glyphs(&mut self, glyphs: impl IntoIterator<Item = GlyphDraw>, effect: GlyphEffect) {
        let start = self.glyphs.len() as u32;
        self.glyphs.extend(glyphs);
        let end = self.glyphs.len() as u32;
        if end > start {
            self.batches.push(GlyphBatch { start, end, effect });
        }
    }
}

/// Rectangular zone, in physical pixels, where the Braccato engine draws the
/// lyric lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    size_bits: u32,
    weight: u16,
    family: String,
    max_width_bits: u32,
    line_height_bits: u32,
}

struct RawGlyph {
    x: i32,
    y: i32,
    cache_key: cosmic_text::CacheKey,
}

struct ShapedText {
    glyphs: Vec<RawGlyph>,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, Debug)]
struct AtlasEntry {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    empty: bool,
    is_color: bool,
}

fn rgba(c: Rgba, alpha: f32) -> [f32; 4] {
    [
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        (c.a as f32 / 255.0) * alpha.clamp(0.0, 1.0),
    ]
}

/// Plain glyph quad for chrome text: no sweep, no transform, no outline shift.
fn quad(raw: &RawGlyph, e: &AtlasEntry, color: [f32; 4], shift: (f32, f32)) -> GlyphDraw {
    GlyphDraw {
        x: (raw.x + e.left) as f32 + shift.0,
        y: (raw.y - e.top) as f32 + shift.1,
        w: e.w as f32,
        h: e.h as f32,
        uv: [e.u0, e.v0, e.u1, e.v1],
        color_a: color,
        color_b: color,
        sweep: [0.0, 1.0],
        word: [0.0, 1.0],
        use_sweep: false,
        rtl: false,
        is_color: e.is_color,
        mask: false,
    }
}

const OUTLINE_DIRS: [(f32, f32); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (0.707, 0.707),
    (-0.707, 0.707),
    (0.707, -0.707),
    (-0.707, -0.707),
];

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, Debug)]
struct Outline {
    dist: f32,
    color: Rgba,
}

struct Ctx<'a, 'b> {
    req: &'a FrameRequest<'b>,
    w: f32,
    h: f32,
    s: f32,
    /// Global overlay opacity.
    g: f32,
    family: &'a str,
    lh: f32,
    palette: &'a Palette,
    outline: Option<Outline>,
    reduced_motion: bool,
}

impl Ctx<'_, '_> {
    fn col(&self, c: Rgba, alpha: f32) -> [f32; 4] {
        rgba(c, alpha * self.g)
    }
}

/// Contour des glyphes : couleur (noir sur texte clair, blanc sur texte
/// sombre) et distance en pixels physiques, communs au chrome Overlayrics et
/// aux paroles dessinées par Braccato. `None` sans contour ou d'épaisseur nulle.
pub(crate) fn outline_style(req: &FrameRequest<'_>) -> Option<(Rgba, f32)> {
    if !req.outline {
        return None;
    }
    let s = req.scale.max(0.5);
    let dist = req.outline_width.max(0.0) * s * 1.25;
    if dist <= 0.0 {
        return None;
    }
    let light_text = req.palette.unsung.luminance() > 0.45 || req.palette.accent.luminance() > 0.45;
    let color = if light_text {
        Rgba::opaque(0, 0, 0)
    } else {
        Rgba::opaque(255, 255, 255)
    };
    Some((color, dist))
}

/// True when the lyric lines of `doc` are delegated to Braccato: any timed
/// document with text lines. An instrumental-only or empty document keeps the
/// Overlayrics empty state.
fn delegated(doc: &LyricsDoc) -> bool {
    !doc.lines.is_empty() && !doc.instrumental_only
}

/// Pulsing dot of the instrumental-only state (unchanged Better Lyrics curve).
fn instrumental_dot(t_ms: f32, index: usize) -> f32 {
    const PERIOD_MS: f32 = 1100.0;
    let phase = (t_ms / PERIOD_MS) * std::f32::consts::TAU - index as f32 * 0.55;
    let wave = 0.5 + 0.5 * phase.sin();
    0.72 + 0.38 * wave * wave
}

/// CPU-side scene builder: owns the font system, the shaping cache and the
/// glyph atlas.
pub struct SceneBuilder {
    font_system: FontSystem,
    has_fonts: bool,
    swash: SwashCache,
    layouts: HashMap<LayoutKey, Buffer>,
    atlas_size: u32,
    atlas: HashMap<cosmic_text::CacheKey, AtlasEntry>,
    atlas_x: u32,
    atlas_y: u32,
    atlas_row: u32,
    pending_uploads: Vec<GlyphUpload>,
    reset_requested: bool,
}

impl SceneBuilder {
    pub fn new(atlas_size: u32) -> Self {
        let font_system = FontSystem::new();
        // cosmic-text panics when shaping without any font in the database, so
        // guard against systems with no installed fonts.
        let has_fonts = font_system.db().faces().next().is_some();
        Self {
            font_system,
            has_fonts,
            swash: SwashCache::new(),
            layouts: HashMap::new(),
            atlas_size,
            atlas: HashMap::new(),
            atlas_x: 0,
            atlas_y: 0,
            atlas_row: 0,
            pending_uploads: Vec::new(),
            reset_requested: false,
        }
    }

    fn ctx<'a, 'b>(req: &'a FrameRequest<'b>, width: u32, height: u32) -> Ctx<'a, 'b> {
        let s = req.scale.max(0.5);
        let palette = &req.palette;
        let outline = outline_style(req).map(|(color, dist)| Outline { dist, color });
        Ctx {
            req,
            w: width as f32,
            h: height as f32,
            s,
            g: req.opacity.clamp(0.05, 1.0),
            family: &req.font_family,
            lh: req.line_height.clamp(1.0, 2.2),
            palette,
            outline,
            reduced_motion: req.reduced_motion,
        }
    }

    /// Build one frame. Retries once if the glyph atlas filled up.
    pub fn build(&mut self, req: &FrameRequest<'_>, width: u32, height: u32) -> Result<Scene> {
        self.pending_uploads.clear();
        if self.reset_requested {
            self.clear_atlas();
            self.reset_requested = false;
        }
        let mut scene = self.build_pass(req, width, height);
        if self.reset_requested {
            self.clear_atlas();
            self.reset_requested = false;
            self.pending_uploads.clear();
            scene = self.build_pass(req, width, height);
            scene.atlas_reset = true;
        }
        scene.glyph_uploads = std::mem::take(&mut self.pending_uploads);
        Ok(scene)
    }

    fn clear_atlas(&mut self) {
        self.atlas.clear();
        self.atlas_x = 0;
        self.atlas_y = 0;
        self.atlas_row = 0;
    }

    fn swash_image(
        &mut self,
        key: &cosmic_text::CacheKey,
    ) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let img = self.swash.get_image(&mut self.font_system, *key).as_ref()?;
        if img.placement.width == 0 || img.placement.height == 0 || img.data.is_empty() {
            return None;
        }
        Some((
            img.placement.left,
            img.placement.top,
            img.placement.width,
            img.placement.height,
            img.data.clone(),
        ))
    }

    /// Reserve `w × h` pixels in the atlas. Returns `None` when the atlas is
    /// full; `reset_requested` is then set so the pass is rebuilt from scratch.
    fn alloc_atlas_rect(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w + 1 > self.atlas_size || h + 1 > self.atlas_size {
            return None;
        }
        if self.atlas_x + w + 1 > self.atlas_size {
            self.atlas_x = 0;
            self.atlas_y += self.atlas_row + 1;
            self.atlas_row = 0;
        }
        if self.atlas_y + h + 1 > self.atlas_size {
            self.reset_requested = true;
            return None;
        }
        let ax = self.atlas_x;
        let ay = self.atlas_y;
        self.atlas_x += w + 1;
        self.atlas_row = self.atlas_row.max(h);
        Some((ax, ay))
    }

    #[allow(clippy::too_many_arguments)]
    fn atlas_entry(
        &self,
        ax: u32,
        ay: u32,
        w: u32,
        h: u32,
        left: i32,
        top: i32,
        is_color: bool,
    ) -> AtlasEntry {
        let size = self.atlas_size as f32;
        AtlasEntry {
            u0: ax as f32 / size,
            v0: ay as f32 / size,
            u1: (ax + w) as f32 / size,
            v1: (ay + h) as f32 / size,
            left,
            top,
            w,
            h,
            empty: false,
            is_color,
        }
    }

    fn empty_entry() -> AtlasEntry {
        AtlasEntry {
            u0: 0.0,
            v0: 0.0,
            u1: 0.0,
            v1: 0.0,
            left: 0,
            top: 0,
            w: 0,
            h: 0,
            empty: true,
            is_color: false,
        }
    }

    fn ensure_glyph(&mut self, key: &cosmic_text::CacheKey) -> Option<AtlasEntry> {
        if self.reset_requested {
            return None;
        }
        if let Some(e) = self.atlas.get(key) {
            return if e.empty { None } else { Some(*e) };
        }
        let Some((left, top, w, h, data)) = self.swash_image(key) else {
            self.atlas.insert(*key, Self::empty_entry());
            return None;
        };
        let count = (w * h) as usize;
        let is_color = data.len() == count * 4;
        let mut pixels = Vec::with_capacity(count * 4);
        match data.len() {
            n if n == count * 4 => pixels.extend_from_slice(&data),
            n if n == count => {
                for a in &data[..n] {
                    pixels.extend_from_slice(&[255, 255, 255, *a]);
                }
            }
            n if n == count * 3 => {
                for px in data[..n].as_chunks::<3>().0 {
                    let a = ((px[0] as u16 + px[1] as u16 + px[2] as u16) / 3) as u8;
                    pixels.extend_from_slice(&[255, 255, 255, a]);
                }
            }
            _ => {
                self.atlas.insert(*key, Self::empty_entry());
                return None;
            }
        }
        let (ax, ay) = self.alloc_atlas_rect(w, h)?;
        let entry = self.atlas_entry(ax, ay, w, h, left, top, is_color);
        self.pending_uploads.push(GlyphUpload {
            x: ax,
            y: ay,
            w,
            h,
            data: pixels,
        });
        self.atlas.insert(*key, entry);
        Some(entry)
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_text(
        &mut self,
        text: &str,
        size_px: f32,
        weight: u16,
        family: &str,
        line_height: f32,
        max_width: f32,
        align: Align,
        origin_x: f32,
        origin_y: f32,
    ) -> ShapedText {
        let lh_px = (size_px * line_height).max(size_px * 1.05);
        if !self.has_fonts {
            return ShapedText {
                glyphs: Vec::new(),
                width: 0.0,
                height: lh_px,
            };
        }
        let key = LayoutKey {
            text: text.to_string(),
            size_bits: size_px.to_bits(),
            weight,
            family: family.to_string(),
            max_width_bits: max_width.to_bits(),
            line_height_bits: lh_px.to_bits(),
        };
        if !self.layouts.contains_key(&key) {
            if self.layouts.len() > 600 {
                self.layouts.clear();
            }
            let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(size_px, lh_px));
            let attrs = if family.is_empty() {
                Attrs::new()
                    .family(Family::SansSerif)
                    .weight(Weight(weight))
            } else {
                Attrs::new()
                    .family(Family::Name(family))
                    .weight(Weight(weight))
            };
            buffer.set_text(text, &attrs, Shaping::Advanced, None);
            buffer.set_size(Some(max_width.max(16.0)), None);
            buffer.shape_until_scroll(&mut self.font_system, false);
            self.layouts.insert(key.clone(), buffer);
        }
        let buffer = self.layouts.get(&key).expect("layout inserted above");
        let mut glyphs = Vec::new();
        let mut max_line_w = 0.0f32;
        let mut max_bottom = 0.0f32;
        let mut run_idx = 0usize;
        for run in buffer.layout_runs() {
            max_line_w = max_line_w.max(run.line_w);
            max_bottom = max_bottom.max(run.line_top + run.line_height);
            let row_x = match align {
                Align::Left => origin_x,
                Align::Center => origin_x + (max_width - run.line_w) * 0.5,
                Align::Right => origin_x + (max_width - run.line_w),
            };
            for g in run.glyphs {
                if text
                    .get(g.start..g.end)
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true)
                {
                    continue;
                }
                let phys = g.physical((row_x, origin_y + run.line_y), 1.0);
                glyphs.push(RawGlyph {
                    x: phys.x,
                    y: phys.y,
                    cache_key: phys.cache_key,
                });
            }
            run_idx += 1;
        }
        ShapedText {
            glyphs,
            width: max_line_w,
            height: max_bottom.max(lh_px).max(lh_px * run_idx as f32),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn put_text(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        text: &str,
        size_px: f32,
        weight: u16,
        max_w: f32,
        align: Align,
        x: f32,
        y: f32,
        color: Rgba,
        alpha: f32,
    ) -> f32 {
        let shaped = self.shape_text(
            text, size_px, weight, ctx.family, ctx.lh, max_w, align, x, y,
        );
        let paint = ctx.col(color, alpha);
        if let Some(o) = &ctx.outline {
            let op = ctx.col(o.color, 0.5 * alpha);
            let mut under = Vec::new();
            for raw in &shaped.glyphs {
                if let Some(e) = self.ensure_glyph(&raw.cache_key) {
                    for (dx, dy) in OUTLINE_DIRS {
                        under.push(quad(raw, &e, op, (dx * o.dist, dy * o.dist)));
                    }
                }
            }
            scene.add_glyphs(under, GlyphEffect::Direct);
        }
        let mut regular = Vec::new();
        for raw in &shaped.glyphs {
            if let Some(e) = self.ensure_glyph(&raw.cache_key) {
                regular.push(quad(raw, &e, paint, (0.0, 0.0)));
            }
        }
        scene.add_glyphs(regular, GlyphEffect::Direct);
        shaped.height.max(size_px * 1.05)
    }

    fn measure_h(
        &mut self,
        ctx: &Ctx<'_, '_>,
        text: &str,
        size_px: f32,
        weight: u16,
        max_w: f32,
    ) -> f32 {
        let sh = self.shape_text(
            text,
            size_px,
            weight,
            ctx.family,
            ctx.lh,
            max_w,
            Align::Left,
            0.0,
            0.0,
        );
        sh.height.max(size_px * 1.05)
    }

    fn truncate_to_width(
        &mut self,
        ctx: &Ctx<'_, '_>,
        text: &str,
        size_px: f32,
        weight: u16,
        max_w: f32,
    ) -> String {
        let sh = self.shape_text(
            text,
            size_px,
            weight,
            ctx.family,
            ctx.lh,
            100000.0,
            Align::Left,
            0.0,
            0.0,
        );
        if sh.width <= max_w || text.is_empty() {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate: String = chars[..mid].iter().collect::<String>() + "…";
            let w = self
                .shape_text(
                    &candidate,
                    size_px,
                    weight,
                    ctx.family,
                    ctx.lh,
                    100000.0,
                    Align::Left,
                    0.0,
                    0.0,
                )
                .width;
            if w <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let mut out: String = chars[..lo].iter().collect();
        out.push('…');
        out
    }

    // ------------------------------------------------------------------
    // Frame pass
    // ------------------------------------------------------------------

    fn build_pass(&mut self, req: &FrameRequest<'_>, width: u32, height: u32) -> Scene {
        let ctx = Self::ctx(req, width, height);
        let s = ctx.s;
        let (w, h) = (ctx.w, ctx.h);
        let palette = &req.palette;
        let mut scene = Scene::default();

        if req.background {
            scene.shapes.push(ShapeDraw {
                x: 0.0,
                y: 0.0,
                w,
                h,
                radius: (req.radius * s).min(w * 0.5).min(h * 0.5),
                border: 0.0,
                color: ctx.col(palette.background, req.background_opacity),
                mode: MODE_SOLID,
            });
        }

        match req.style {
            Style::Karaoke => self.draw_karaoke(&mut scene, &ctx),
            Style::Scroll => self.draw_scroll(&mut scene, &ctx),
            Style::Panel => self.draw_panel(&mut scene, &ctx),
        }

        if req.edit_mode {
            self.draw_edit_overlay(&mut scene, &ctx);
        }
        scene
    }

    /// Zone where Braccato draws the lyric lines for this request, in
    /// physical pixels. `None` when Overlayrics draws the state itself (no
    /// lyrics, empty or instrumental-only document).
    pub fn lyrics_zone(&mut self, req: &FrameRequest<'_>, width: u32, height: u32) -> Option<Zone> {
        let doc = req.lyrics?;
        if !delegated(doc) {
            return None;
        }
        let ctx = Self::ctx(req, width, height);
        let area = match req.style {
            Style::Scroll => self.scroll_area(&ctx),
            Style::Karaoke => self.karaoke_area(&ctx),
            Style::Panel => self.panel_area(&ctx),
        };
        Some(clamp_zone(area, width, height))
    }

    /// Rectangle of the scroll style lyrics area.
    fn scroll_area(&mut self, ctx: &Ctx<'_, '_>) -> Rect {
        let s = ctx.s;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = ctx.req.font_size * s;
        let header_h = self.track_header_height(ctx, content, base, 0.0);
        let footer_size = (base * 0.26).clamp(11.0 * s, 15.0 * s);
        let footer_h = if Self::credit_reserved(ctx.req) {
            footer_size * 1.2 + 4.0 * s
        } else {
            0.0
        };
        Rect {
            x: content.x,
            y: content.y + header_h,
            w: content.w,
            h: (content.h - header_h - footer_h).max(20.0),
        }
    }

    /// Rectangle of the karaoke style lyrics area.
    fn karaoke_area(&mut self, ctx: &Ctx<'_, '_>) -> Rect {
        let s = ctx.s;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = ctx.req.font_size * s;
        let header_h = self.track_header_height(ctx, content, base, -6.0 * s);
        let footer_h = if ctx.req.lyrics.is_some() {
            (base * 0.26).clamp(11.0 * s, 15.0 * s) * 1.2 + 2.0 * s
        } else {
            0.0
        };
        Rect {
            x: content.x,
            y: content.y + header_h * 0.4,
            w: content.w,
            h: (content.h - header_h * 0.4 - footer_h).max(20.0),
        }
    }

    /// Rectangle of the panel style lyrics area (below cover, title and artist).
    fn panel_area(&mut self, ctx: &Ctx<'_, '_>) -> Rect {
        let s = ctx.s;
        let pad = 22.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = ctx.req.font_size * s;
        let y = self.panel_head_end(ctx, content, base);
        let footer_size = (base * 0.25).clamp(11.0 * s, 14.0 * s);
        let footer_h = if Self::credit_reserved(ctx.req) {
            footer_size * 1.25 + 3.0 * s
        } else {
            0.0
        };
        Rect {
            x: content.x,
            y,
            w: content.w,
            h: (content.y + content.h - footer_h - y).max(20.0),
        }
    }

    /// Bottom edge of the panel head: cover (when shown), title and artist.
    fn panel_head_end(&mut self, ctx: &Ctx<'_, '_>, content: Rect, base: f32) -> f32 {
        let s = ctx.s;
        let req = ctx.req;
        let mut y = content.y;
        if req.show_cover && req.has_cover {
            let cover = (content.w * 0.58).min(220.0 * s).min(ctx.h * 0.34);
            if cover > 24.0 {
                y += cover + 10.0 * s;
            }
        }
        let title = req
            .track
            .map(|tr| tr.title.clone())
            .or_else(|| req.lyrics.and_then(|d| d.title.clone()))
            .unwrap_or_default();
        let artist = req
            .track
            .map(|tr| tr.artist.clone())
            .or_else(|| req.lyrics.and_then(|d| d.artist.clone()))
            .unwrap_or_default();
        if !title.is_empty() {
            let size = (base * 0.48).clamp(16.0 * s, 30.0 * s);
            y += self.measure_h(ctx, &title, size, 700, content.w);
        }
        if !artist.is_empty() {
            let size = (base * 0.32).clamp(12.0 * s, 20.0 * s);
            y += self.measure_h(ctx, &artist, size, 400, content.w);
        }
        y + 8.0 * s
    }

    /// Height of the track header, measured with the same shaping as the draw.
    fn track_header_height(
        &mut self,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        base: f32,
        _y_offset: f32,
    ) -> f32 {
        if !ctx.req.show_track_info {
            return 0.0;
        }
        let Some(tr) = ctx.req.track else { return 0.0 };
        let size = (base * 0.30).clamp(12.0 * ctx.s, 17.0 * ctx.s);
        let text = if tr.artist.is_empty() {
            tr.title.clone()
        } else {
            format!("{} — {}", tr.title, tr.artist)
        };
        let text = self.truncate_to_width(ctx, &text, size, 500, area.w);
        self.measure_h(ctx, &text, size, 500, area.w) + 6.0 * ctx.s
    }

    fn draw_edit_overlay(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let (w, h) = (ctx.w, ctx.h);
        let radius = (ctx.req.radius * s).min(w * 0.5).min(h * 0.5);
        scene.shapes.push(ShapeDraw {
            x: 2.0 * s,
            y: 2.0 * s,
            w: w - 4.0 * s,
            h: h - 4.0 * s,
            radius,
            border: 2.5 * s,
            color: ctx.col(ctx.palette.accent, 0.92),
            mode: MODE_RING,
        });
        // Resize handle at the bottom-right corner.
        scene.shapes.push(ShapeDraw {
            x: w - 30.0 * s,
            y: h - 30.0 * s,
            w: 16.0 * s,
            h: 16.0 * s,
            radius: 5.0 * s,
            border: 0.0,
            color: ctx.col(ctx.palette.accent, 0.95),
            mode: MODE_SOLID,
        });
        let hint = "Mode édition · glisser : déplacer · bord : redimensionner · molette : taille · Échap : terminer";
        let size = 11.0 * s;
        let full_w = self
            .shape_text(
                hint,
                size,
                400,
                ctx.family,
                ctx.lh,
                100000.0,
                Align::Left,
                0.0,
                0.0,
            )
            .width;
        let max_w = (w - 44.0 * s).max(40.0);
        let text = self.truncate_to_width(ctx, hint, size, 400, max_w - 20.0 * s);
        let tw = full_w.min(max_w - 20.0 * s);
        let pill_w = tw + 20.0 * s;
        let pill_h = (size * 2.0).max(22.0 * s);
        let px = 12.0 * s;
        let py = h - pill_h - 12.0 * s;
        scene.shapes.push(ShapeDraw {
            x: px,
            y: py,
            w: pill_w,
            h: pill_h,
            radius: pill_h * 0.5,
            border: 0.0,
            color: ctx.col(ctx.palette.background, 0.82),
            mode: MODE_SOLID,
        });
        self.put_text(
            scene,
            ctx,
            &text,
            size,
            500,
            pill_w - 20.0 * s,
            Align::Left,
            px + 10.0 * s,
            py + (pill_h - size * ctx.lh) * 0.5,
            ctx.palette.sung,
            0.9,
        );
    }

    // ------------------------------------------------------------------
    // Shared blocks
    // ------------------------------------------------------------------

    /// Attribution required by some sources (Unison, lrc.red) is always
    /// shown, even when the generic source label is turned off.
    fn credit_text(ctx: &Ctx<'_, '_>) -> Option<String> {
        let doc = ctx.req.lyrics?;
        if let Some(c) = ctx.req.credit.or(doc.credit.as_ref()) {
            return Some(c.text());
        }
        if !ctx.req.show_credit {
            return None;
        }
        Some(format!("Paroles : {}", doc.source_label))
    }

    /// True when the credit area must be reserved (required credit or
    /// generic source label enabled).
    fn credit_visible(req: &FrameRequest<'_>) -> bool {
        req.credit.is_some()
            || req.lyrics.and_then(|d| d.credit.as_ref()).is_some()
            || req.show_credit
    }

    /// True when the credit line is drawn for this request (a document and a
    /// visible credit are both needed).
    fn credit_reserved(req: &FrameRequest<'_>) -> bool {
        req.lyrics.is_some() && Self::credit_visible(req)
    }

    fn draw_credit(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        base: f32,
        align: Align,
    ) -> f32 {
        let Some(text) = Self::credit_text(ctx) else {
            return 0.0;
        };
        let size = (base * 0.26).clamp(11.0 * ctx.s, 15.0 * ctx.s);
        let text = self.truncate_to_width(ctx, &text, size, 400, area.w);
        let hgt = self.measure_h(ctx, &text, size, 400, area.w);
        let y = area.y + area.h - hgt;
        self.put_text(
            scene,
            ctx,
            &text,
            size,
            400,
            area.w,
            align,
            area.x,
            y,
            ctx.palette.unsung,
            0.62,
        );
        hgt
    }

    /// Draws an empty/no-lyrics state inside `area`. Returns nothing.
    fn draw_empty_state(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        base: f32,
        include_track: bool,
        compact: bool,
    ) {
        let req = ctx.req;
        let pal = ctx.palette;
        let mut lines: Vec<(String, f32, u16, Rgba, f32, f32)> = Vec::new();
        let mut top_gap = 0.0f32;
        let waiting =
            req.track.is_none() && !req.fetching && req.lyrics_error.is_none() && !req.no_lyrics;
        if waiting {
            lines.push((
                "En attente de musique…".into(),
                base * 0.58,
                700,
                pal.sung,
                0.95,
                base * 0.18,
            ));
            lines.push((
                "Lancez une lecture pour afficher les paroles".into(),
                base * 0.30,
                400,
                pal.unsung,
                0.68,
                0.0,
            ));
        } else {
            if include_track {
                if let Some(tr) = req.track {
                    let title = self.truncate_to_width(ctx, &tr.title, base * 0.56, 700, area.w);
                    lines.push((title, base * 0.56, 700, pal.sung, 0.95, base * 0.06));
                    if !tr.artist.is_empty() {
                        let artist =
                            self.truncate_to_width(ctx, &tr.artist, base * 0.32, 400, area.w);
                        lines.push((artist, base * 0.32, 400, pal.unsung, 0.75, base * 0.16));
                    } else {
                        top_gap += base * 0.16;
                    }
                }
            }
            if req.no_lyrics {
                let size = if compact { base * 0.42 } else { base * 0.46 };
                lines.push((
                    "Pas de paroles pour ce morceau".into(),
                    size,
                    500,
                    pal.unsung,
                    0.86,
                    0.0,
                ));
            } else if req.fetching {
                let size = if compact { base * 0.42 } else { base * 0.46 };
                lines.push((
                    "Recherche des paroles…".into(),
                    size,
                    500,
                    pal.unsung,
                    0.86,
                    0.0,
                ));
            } else if let Some(err) = req.lyrics_error {
                let size = if compact { base * 0.42 } else { base * 0.46 };
                lines.push((
                    "Aucune parole trouvée".into(),
                    size,
                    500,
                    pal.unsung,
                    0.86,
                    base * 0.07,
                ));
                let short: String = err.chars().take(90).collect();
                lines.push((short, base * 0.25, 400, pal.unsung, 0.55, 0.0));
            } else if req.paused {
                lines.push((
                    "Lecture en pause".into(),
                    base * 0.42,
                    500,
                    pal.unsung,
                    0.8,
                    0.0,
                ));
            } else if req.track.is_some() {
                lines.push((
                    "Paroles indisponibles pour le moment".into(),
                    base * 0.38,
                    500,
                    pal.unsung,
                    0.8,
                    0.0,
                ));
            }
        }
        if lines.is_empty() {
            return;
        }
        // Pre-truncate lines that would wrap and measure total height.
        let mut prepared: Vec<(String, f32, u16, Rgba, f32, f32)> = Vec::with_capacity(lines.len());
        let mut total = top_gap;
        for (text, size, weight, color, alpha, gap) in lines {
            let t = self.truncate_to_width(ctx, &text, size, weight, area.w);
            let hgt = self.measure_h(ctx, &t, size, weight, area.w);
            total += hgt + gap;
            prepared.push((t, size, weight, color, alpha, gap));
        }
        let mut y = area.y + (area.h - total).max(0.0) * 0.5 + top_gap;
        for (text, size, weight, color, alpha, gap) in prepared {
            let hgt = self.put_text(
                scene,
                ctx,
                &text,
                size,
                weight,
                area.w,
                Align::Center,
                area.x,
                y,
                color,
                alpha,
            );
            y += hgt + gap;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dots(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        cx: f32,
        cy: f32,
        font_px: f32,
        t_ms: u64,
        alpha: f32,
        color: Rgba,
    ) {
        let base_r = font_px * 0.075;
        for i in 0..3usize {
            let scale = if ctx.reduced_motion {
                1.0
            } else {
                instrumental_dot(t_ms as f32, i)
            };
            let r = base_r * scale;
            let x = cx + (i as f32 - 1.0) * base_r * 3.0;
            scene.shapes.push(ShapeDraw {
                x: x - r,
                y: cy - r,
                w: r * 2.0,
                h: r * 2.0,
                radius: r,
                border: 0.0,
                color: ctx.col(color, alpha),
                mode: MODE_SOLID,
            });
        }
    }

    fn draw_track_header(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        base: f32,
    ) -> f32 {
        if !ctx.req.show_track_info {
            return 0.0;
        }
        let Some(tr) = ctx.req.track else { return 0.0 };
        let size = (base * 0.30).clamp(12.0 * ctx.s, 17.0 * ctx.s);
        let text = if tr.artist.is_empty() {
            tr.title.clone()
        } else {
            format!("{} — {}", tr.title, tr.artist)
        };
        let text = self.truncate_to_width(ctx, &text, size, 500, area.w);
        let hgt = self.put_text(
            scene,
            ctx,
            &text,
            size,
            500,
            area.w,
            Align::Left,
            area.x,
            area.y,
            ctx.palette.unsung,
            0.66,
        );
        hgt + 6.0 * ctx.s
    }

    /// Instrumental-only document: three pulsing dots and a label.
    #[allow(clippy::too_many_arguments)]
    fn draw_instrumental_only(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        base: f32,
        dot_scale: f32,
        label_scale: f32,
        label_at: f32,
    ) {
        if !ctx.req.show_instrumental {
            return;
        }
        let t = ctx.req.time_ms;
        self.draw_dots(
            scene,
            ctx,
            area.x + area.w * 0.5,
            area.y + area.h * 0.42,
            base * dot_scale,
            t,
            0.95,
            ctx.palette.accent,
        );
        self.put_text(
            scene,
            ctx,
            "Instrumental",
            base * label_scale,
            500,
            area.w,
            Align::Center,
            area.x,
            area.y + area.h * label_at,
            ctx.palette.unsung,
            0.8,
        );
    }

    // ------------------------------------------------------------------
    // Styles: chrome only. The lines are drawn by Braccato (see `bl`).
    // ------------------------------------------------------------------

    fn draw_karaoke(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let req = ctx.req;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = req.font_size * s;

        // Header and footer first so the lyrics area does not collide with them.
        let header_h = self.draw_track_header(
            scene,
            ctx,
            Rect {
                x: content.x,
                y: content.y - 6.0 * s,
                ..content
            },
            base,
        );
        let footer_h = if req.lyrics.is_some() {
            (base * 0.26).clamp(11.0 * s, 15.0 * s) * 1.2 + 2.0 * s
        } else {
            0.0
        };
        let area = Rect {
            x: content.x,
            y: content.y + header_h * 0.4,
            w: content.w,
            h: (content.h - header_h * 0.4 - footer_h).max(20.0),
        };
        if req.lyrics.is_some() {
            self.draw_credit(
                scene,
                ctx,
                Rect {
                    x: content.x,
                    y: content.y + content.h - footer_h + 2.0 * s,
                    ..content
                },
                base,
                Align::Right,
            );
        }
        let Some(doc) = req.lyrics else {
            self.draw_empty_state(scene, ctx, area, base, true, false);
            return;
        };
        if doc.instrumental_only {
            self.draw_instrumental_only(scene, ctx, area, base, 1.4, 0.42, 0.56);
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base, true, false);
        }
    }

    fn draw_scroll(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let req = ctx.req;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = req.font_size * s;

        let header_h = self.draw_track_header(scene, ctx, content, base);
        let footer_size = (base * 0.26).clamp(11.0 * s, 15.0 * s);
        let footer_h = if Self::credit_reserved(req) {
            footer_size * 1.2 + 4.0 * s
        } else {
            0.0
        };
        let credit_y = content.y + content.h - footer_h + 4.0 * s;
        if Self::credit_reserved(req) {
            self.draw_credit(
                scene,
                ctx,
                Rect {
                    x: content.x,
                    y: credit_y,
                    w: content.w,
                    h: footer_size * 1.4,
                },
                base,
                Align::Right,
            );
        }
        let area = Rect {
            x: content.x,
            y: content.y + header_h,
            w: content.w,
            h: (content.h - header_h - footer_h).max(20.0),
        };
        let Some(doc) = req.lyrics else {
            self.draw_empty_state(scene, ctx, area, base, header_h <= 0.0, false);
            return;
        };
        if doc.instrumental_only {
            self.draw_instrumental_only(scene, ctx, area, base, 1.3, 0.4, 0.52);
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base, header_h <= 0.0, false);
        }
    }

    fn draw_panel(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let req = ctx.req;
        let pal = *ctx.palette;
        let pad = 22.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = req.font_size * s;
        let mut y = content.y;

        if req.show_cover && req.has_cover {
            let cover = (content.w * 0.58).min(220.0 * s).min(ctx.h * 0.34);
            if cover > 24.0 {
                scene.shapes.push(ShapeDraw {
                    x: content.x + (content.w - cover) * 0.5,
                    y,
                    w: cover,
                    h: cover,
                    radius: (14.0 * s).min(cover * 0.5),
                    border: 0.0,
                    color: ctx.col(Rgba::WHITE, 1.0),
                    mode: MODE_IMAGE,
                });
                y += cover + 10.0 * s;
            }
        }
        let title = req
            .track
            .map(|tr| tr.title.clone())
            .or_else(|| req.lyrics.and_then(|d| d.title.clone()))
            .unwrap_or_default();
        let artist = req
            .track
            .map(|tr| tr.artist.clone())
            .or_else(|| req.lyrics.and_then(|d| d.artist.clone()))
            .unwrap_or_default();
        if !title.is_empty() {
            let size = (base * 0.48).clamp(16.0 * s, 30.0 * s);
            let hgt = self.put_text(
                scene,
                ctx,
                &title,
                size,
                700,
                content.w,
                Align::Center,
                content.x,
                y,
                pal.sung,
                0.97,
            );
            y += hgt;
        }
        if !artist.is_empty() {
            let size = (base * 0.32).clamp(12.0 * s, 20.0 * s);
            let hgt = self.put_text(
                scene,
                ctx,
                &artist,
                size,
                400,
                content.w,
                Align::Center,
                content.x,
                y,
                pal.unsung,
                0.76,
            );
            y += hgt;
        }
        y += 8.0 * s;

        let footer_size = (base * 0.25).clamp(11.0 * s, 14.0 * s);
        let footer_h = if Self::credit_reserved(req) {
            footer_size * 1.25 + 3.0 * s
        } else {
            0.0
        };
        if Self::credit_reserved(req) {
            self.draw_credit(
                scene,
                ctx,
                Rect {
                    x: content.x,
                    y: content.y + content.h - footer_h + 3.0 * s,
                    w: content.w,
                    h: footer_size * 1.4,
                },
                base,
                Align::Center,
            );
        }
        let area = Rect {
            x: content.x,
            y,
            w: content.w,
            h: (content.y + content.h - footer_h - y).max(20.0),
        };

        let Some(doc) = req.lyrics else {
            self.draw_empty_state(scene, ctx, area, base * 0.9, false, true);
            return;
        };
        if doc.instrumental_only {
            self.draw_instrumental_only(scene, ctx, area, base, 1.2, 0.36, 0.50);
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base * 0.9, false, true);
        }
    }
}

fn clamp_zone(area: Rect, width: u32, height: u32) -> Zone {
    let x = area.x.round().clamp(0.0, width as f32) as u32;
    let y = area.y.round().clamp(0.0, height as f32) as u32;
    let w = area.w.round().max(1.0).min((width - x).max(1) as f32) as u32;
    let h = area.h.round().max(1.0).min((height - y).max(1) as f32) as u32;
    Zone { x, y, w, h }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overlayrics_core::config::Style;
    use overlayrics_core::model::{LineKind, LyricLine, LyricWord, SyncLevel, TrackInfo};

    fn line(start: u64, end: u64, text: &str) -> LyricLine {
        LyricLine {
            start_ms: start,
            end_ms: end,
            agent: None,
            singer: None,
            kind: LineKind::Lyrics,
            words: vec![LyricWord {
                text: text.into(),
                start_ms: start,
                end_ms: end,
                parts: Vec::new(),
            }],
            background: Vec::new(),
            text: text.into(),
            bg_text: String::new(),
        }
    }

    fn doc() -> LyricsDoc {
        LyricsDoc {
            sync: SyncLevel::Line,
            lines: vec![line(0, 1000, "Hello"), line(1000, 2000, "World")],
            title: Some("Killer Queen".into()),
            artist: Some("Queen".into()),
            source_label: "LRCLIB".into(),
            ..LyricsDoc::default()
        }
    }

    fn request<'a>(
        doc: &'a LyricsDoc,
        style: Style,
        w: u32,
        h: u32,
        scale: f32,
    ) -> FrameRequest<'a> {
        let mut req = FrameRequest::new(w, h, scale, style, Palette::better_lyrics());
        req.lyrics = Some(doc);
        req
    }

    #[test]
    fn scroll_zone_reserves_header_and_credit() {
        let doc = doc();
        let mut b = SceneBuilder::new(64);
        let plain = b.lyrics_zone(&request(&doc, Style::Scroll, 760, 440, 1.0), 760, 440);
        assert_eq!(
            plain,
            Some(Zone {
                x: 26,
                y: 26,
                w: 708,
                h: 370
            })
        );
        let mut req = request(&doc, Style::Scroll, 760, 440, 1.0);
        req.show_credit = false;
        assert_eq!(
            b.lyrics_zone(&req, 760, 440),
            Some(Zone {
                x: 26,
                y: 26,
                w: 708,
                h: 388
            })
        );
        let track = TrackInfo {
            title: "Killer Queen".into(),
            artist: "Queen".into(),
            ..TrackInfo::default()
        };
        let mut req = request(&doc, Style::Scroll, 760, 440, 1.0);
        req.track = Some(&track);
        let with_track = b.lyrics_zone(&req, 760, 440).unwrap();
        assert_eq!((with_track.x, with_track.w), (26, 708));
        assert!(with_track.y > 26, "zone plus basse sous l'en-tête");
        assert!(
            with_track.y + with_track.h <= 414,
            "la zone garde le crédit en bas"
        );
    }

    #[test]
    fn scroll_zone_scales_with_scale_factor() {
        let doc = doc();
        let mut b = SceneBuilder::new(64);
        let zone = b
            .lyrics_zone(&request(&doc, Style::Scroll, 1520, 880, 2.0), 1520, 880)
            .unwrap();
        assert_eq!(
            zone,
            Zone {
                x: 52,
                y: 52,
                w: 1416,
                h: 741
            }
        );
    }

    #[test]
    fn karaoke_zone_keeps_room_for_the_credit() {
        let doc = doc();
        let mut b = SceneBuilder::new(64);
        assert_eq!(
            b.lyrics_zone(&request(&doc, Style::Karaoke, 920, 200, 1.0), 920, 200),
            Some(Zone {
                x: 26,
                y: 26,
                w: 868,
                h: 132
            })
        );
    }

    #[test]
    fn panel_zone_sits_below_title_and_artist() {
        let doc = doc();
        let mut b = SceneBuilder::new(64);
        let zone = b
            .lyrics_zone(&request(&doc, Style::Panel, 660, 580, 1.0), 660, 580)
            .unwrap();
        assert_eq!((zone.x, zone.w), (22, 616));
        assert!(zone.y > 40, "la zone commence sous le titre et l'artiste");
        assert!(zone.y + zone.h <= 558, "la zone garde la marge basse");
        assert!(zone.h > 300);
        // Un document sans titre ni artiste laisse la zone remonter.
        let bare = LyricsDoc {
            lines: doc.lines.clone(),
            ..LyricsDoc::default()
        };
        let higher = b
            .lyrics_zone(&request(&bare, Style::Panel, 660, 580, 1.0), 660, 580)
            .unwrap();
        assert!(higher.y < zone.y);
        assert!(higher.y + higher.h <= 558);
    }

    #[test]
    fn zone_is_none_without_delegated_lyrics() {
        let doc = doc();
        let mut b = SceneBuilder::new(64);
        let mut req = FrameRequest::new(760, 440, 1.0, Style::Scroll, Palette::better_lyrics());
        assert_eq!(b.lyrics_zone(&req, 760, 440), None);
        let empty = LyricsDoc::default();
        req.lyrics = Some(&empty);
        assert_eq!(b.lyrics_zone(&req, 760, 440), None);
        let instrumental = LyricsDoc {
            instrumental_only: true,
            lines: vec![line(0, 1000, "Hello")],
            ..LyricsDoc::default()
        };
        req.lyrics = Some(&instrumental);
        assert_eq!(b.lyrics_zone(&req, 760, 440), None);
        req.lyrics = Some(&doc);
        assert!(b.lyrics_zone(&req, 760, 440).is_some());
    }
}
