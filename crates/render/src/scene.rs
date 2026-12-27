//! Scene building: turns a [`FrameRequest`] into draw lists (rounded shapes and
//! textured glyph quads) and rasterises glyphs into the CPU side of the glyph
//! atlas. All coordinates are physical pixels.

use std::collections::HashMap;

use anyhow::Result;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use overlayrics_core::anim::{
    self, focus_side_adjust, Easing, FocusConfig, FocusLook, PartState, ScrollRole,
};
use overlayrics_core::color::Rgba;
use overlayrics_core::config::{AnimationStyle, Style};
use overlayrics_core::model::{LyricLine, LyricWord, LyricsDoc, SyncLevel};
use overlayrics_core::palette::Palette;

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
    /// Colour before the sweep boundary.
    pub color_a: [f32; 4],
    /// Colour after the sweep boundary.
    pub color_b: [f32; 4],
    /// Screen-space sweep boundaries in pixels.
    pub sweep: [f32; 2],
    pub use_sweep: bool,
    pub blur: f32,
    pub is_color: bool,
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
    pub glyph_uploads: Vec<GlyphUpload>,
    pub atlas_reset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone)]
struct LayoutKey {
    text: String,
    size_bits: u32,
    weight: u16,
    family: String,
    max_width_bits: u32,
    line_height_bits: u32,
}

impl PartialEq for LayoutKey {
    fn eq(&self, other: &Self) -> bool {
        self.size_bits == other.size_bits
            && self.weight == other.weight
            && self.max_width_bits == other.max_width_bits
            && self.line_height_bits == other.line_height_bits
            && self.text == other.text
            && self.family == other.family
    }
}

impl Eq for LayoutKey {}

impl std::hash::Hash for LayoutKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.text.hash(state);
        self.size_bits.hash(state);
        self.weight.hash(state);
        self.family.hash(state);
        self.max_width_bits.hash(state);
        self.line_height_bits.hash(state);
    }
}

#[derive(Clone, Copy)]
struct RawGlyph {
    x: i32,
    y: i32,
    cache_key: cosmic_text::CacheKey,
    /// Byte offset of the cluster in the shaped text.
    start: usize,
    /// Wrapped row index inside the buffer.
    run: usize,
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

#[derive(Clone, Copy, Debug)]
struct Paint {
    a: [f32; 4],
    b: [f32; 4],
    sweep: [f32; 2],
    use_sweep: bool,
    blur: f32,
}

#[derive(Clone, Copy, Debug)]
struct Transform {
    x_scale: f32,
    y_scale: f32,
    pivot_x: f32,
    pivot_y: f32,
    dx: f32,
    lift_y: f32,
}

impl Transform {
    const IDENTITY: Transform = Transform {
        x_scale: 1.0,
        y_scale: 1.0,
        pivot_x: 0.0,
        pivot_y: 0.0,
        dx: 0.0,
        lift_y: 0.0,
    };
}

fn rgba(c: Rgba, alpha: f32) -> [f32; 4] {
    [
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        (c.a as f32 / 255.0) * alpha.clamp(0.0, 1.0),
    ]
}

/// Linear mix of two straight-alpha colours.
fn mix_rgba(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Separable Gaussian blur of a single-channel alpha plane.
fn gaussian_blur(plane: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let radius = (sigma * 2.2).ceil().max(1.0) as i32;
    let mut kernel = Vec::with_capacity((radius * 2 + 1) as usize);
    let mut sum = 0.0f32;
    for i in -radius..=radius {
        let x = i as f32 / sigma;
        let v = (-0.5 * x * x).exp();
        kernel.push(v);
        sum += v;
    }
    for k in &mut kernel {
        *k /= sum;
    }
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0f32;
            for (k, weight) in kernel.iter().enumerate() {
                let sx = (x as i32 + k as i32 - radius).clamp(0, (w - 1) as i32) as usize;
                acc += plane[row + sx] * weight;
            }
            tmp[row + x] = acc;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0f32;
            for (k, weight) in kernel.iter().enumerate() {
                let sy = (y as i32 + k as i32 - radius).clamp(0, (h - 1) as i32) as usize;
                acc += tmp[sy * w + x] * weight;
            }
            out[y * w + x] = acc;
        }
    }
    out
}

#[derive(Default)]
struct EmitSets {
    under: Vec<GlyphDraw>,
    glows: Vec<GlyphDraw>,
    regular: Vec<GlyphDraw>,
}

impl EmitSets {
    fn flush(self, out: &mut Vec<GlyphDraw>) {
        out.extend(self.under);
        out.extend(self.glows);
        out.extend(self.regular);
    }
}

fn quad(
    raw: &RawGlyph,
    e: &AtlasEntry,
    paint: Paint,
    tr: Transform,
    shift: (f32, f32),
) -> GlyphDraw {
    let mut x = (raw.x + e.left) as f32 + shift.0;
    let mut y = (raw.y - e.top) as f32 + shift.1;
    let mut w = e.w as f32;
    let mut h = e.h as f32;
    if (tr.x_scale - 1.0).abs() > 0.0005 {
        x = tr.pivot_x + (x - tr.pivot_x) * tr.x_scale;
        w *= tr.x_scale;
    }
    if (tr.y_scale - 1.0).abs() > 0.0005 {
        y = tr.pivot_y + (y - tr.pivot_y) * tr.y_scale;
        h *= tr.y_scale;
    }
    x += tr.dx;
    y += tr.lift_y;
    GlyphDraw {
        x,
        y,
        w,
        h,
        uv: [e.u0, e.v0, e.u1, e.v1],
        color_a: paint.a,
        color_b: paint.b,
        sweep: paint.sweep,
        use_sweep: paint.use_sweep,
        blur: paint.blur,
        is_color: e.is_color,
    }
}

fn scale_quad(q: &mut GlyphDraw, scale: f32, cx: f32, cy: f32) {
    if (scale - 1.0).abs() <= 0.0005 {
        return;
    }
    q.x = cx + (q.x - cx) * scale;
    q.y = cy + (q.y - cy) * scale;
    q.w *= scale;
    q.h *= scale;
}

fn scale_quads(quads: &mut [GlyphDraw], scale: f32, cx: f32, cy: f32) {
    for q in quads.iter_mut() {
        scale_quad(q, scale, cx, cy);
    }
}

/// Paint of one glyph or timed unit under the Apple Music sweep: unsung
/// before the word starts, sung once it ends, and a soft feathered edge that
/// travels left to right between the two. Returns the paint and the sweep
/// edges when the edge crosses the unit.
#[allow(clippy::too_many_arguments)]
fn apple_paint(
    t_ms: f32,
    start_ms: f32,
    end_ms: f32,
    x0: f32,
    x1: f32,
    feather_px: f32,
    unsung: [f32; 4],
    sung: [f32; 4],
) -> (Paint, Option<(f32, f32)>) {
    let progress = anim::apple_sweep_progress(t_ms, start_ms, end_ms);
    if progress <= 0.0 {
        let paint = Paint {
            a: unsung,
            b: unsung,
            sweep: [0.0, 0.0],
            use_sweep: false,
            blur: 0.0,
        };
        (paint, None)
    } else if progress >= 1.0 {
        let paint = Paint {
            a: sung,
            b: sung,
            sweep: [0.0, 0.0],
            use_sweep: false,
            blur: 0.0,
        };
        (paint, None)
    } else {
        let (b0, b1) = anim::apple_sweep_bounds(x0, x1, feather_px, progress);
        let paint = Paint {
            a: unsung,
            b: sung,
            sweep: [b0, b1],
            use_sweep: true,
            blur: 0.0,
        };
        (paint, Some((b0, b1)))
    }
}

/// Transform of one letter of a held (emphasized) word: scale and push around
/// the letter, plus the combined float lift (all in em converted to pixels).
fn apple_char_transform(
    gx: f32,
    gy: f32,
    gw: f32,
    gh: f32,
    font_px: f32,
    c: anim::AppleChar,
) -> Transform {
    Transform {
        x_scale: c.scale,
        y_scale: c.scale,
        pivot_x: gx + gw * 0.5,
        pivot_y: gy + gh,
        dx: c.dx_em * font_px,
        lift_y: -(c.lift_em + c.float_em) * font_px,
    }
}

/// Transform of a normal (non-emphasized) word: a pure upward float.
fn apple_float_transform(
    gx: f32,
    gy: f32,
    gw: f32,
    gh: f32,
    font_px: f32,
    lift_em: f32,
) -> Transform {
    Transform {
        x_scale: 1.0,
        y_scale: 1.0,
        pivot_x: gx + gw * 0.5,
        pivot_y: gy + gh,
        dx: 0.0,
        lift_y: -lift_em * font_px,
    }
}

/// Push the outline copies of one glyph into the under layer (drawn before
/// the glows and the glyphs).
fn push_outline(
    sets: &mut EmitSets,
    raw: &RawGlyph,
    e: &AtlasEntry,
    tr: Transform,
    outline: Option<(Paint, f32)>,
) {
    if let Some((paint, dist)) = outline {
        for (dx, dy) in OUTLINE_DIRS {
            sets.under
                .push(quad(raw, e, paint, tr, (dx * dist, dy * dist)));
        }
    }
}

/// Byte spans of whitespace-separated words in `text`, as Better Lyrics
/// splits line-synced lyrics into words.
fn text_word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

fn word_spans(words: &[LyricWord]) -> Vec<(usize, usize)> {
    let mut spans = Vec::with_capacity(words.len());
    let mut off = 0usize;
    for w in words {
        let start = off;
        let end = start + w.text.len();
        spans.push((start, end));
        off = end + 1; // single space between words
    }
    spans
}

/// Byte spans of the parts of a word, relative to the word text.
fn part_spans(word: &LyricWord) -> Vec<(usize, usize, bool, u64, u64)> {
    if word.parts.is_empty() {
        return vec![(0, word.text.len().max(1), false, word.start_ms, word.end_ms)];
    }
    let mut out = Vec::with_capacity(word.parts.len());
    let mut off = 0usize;
    for p in &word.parts {
        let start = off;
        let end = start + p.text.len();
        let (s_ms, e_ms) = if p.timed {
            (p.start_ms, p.end_ms)
        } else {
            // Untimed (literal) parts are sung over the whole word.
            (word.start_ms, word.end_ms)
        };
        out.push((start, end, p.timed, s_ms, e_ms));
        off = end;
    }
    out
}

fn find_span<T>(spans: &[(usize, usize, T)], pos: usize) -> Option<usize> {
    spans
        .iter()
        .position(|(s, e, _)| pos >= *s && pos < *e)
        .or_else(|| spans.iter().rposition(|(s, _, _)| pos >= *s))
}

/// Scroll state shared by both animation engines. Better Lyrics uses `prev`
/// and `anim_start` for its timed row glides; Apple Music uses the spring
/// (`pos`, `vel`) and the fractional focus position. `animation` resets the
/// state when the user switches engine.
#[derive(Clone, Copy, Default)]
struct ScrollState {
    fingerprint: u64,
    animation: Option<AnimationStyle>,
    active: Option<usize>,
    last_ms: f32,
    initialized: bool,
    // Better Lyrics: timed glide from the previous active row.
    prev: Option<usize>,
    anim_start: f32,
    // Apple Music: spring position/velocity and focus glide.
    pos: f32,
    vel: f32,
    /// Fractional row index of the visual focus. It glides from the old
    /// active row to the new one over [`anim::APPLE_FOCUS_TRANSITION_MS`], so
    /// each row's opacity, blur and scale transition smoothly.
    focus_pos: f32,
    focus_from: f32,
    focus_target: f32,
    focus_start_ms: f32,
}

/// Which lyric line is active, and which one just stopped being active, so
/// its highlight can cross-fade out over 400 ms as in Apple Music.
#[derive(Clone, Copy, Default)]
struct HighlightTrack {
    doc_fp: u64,
    active: Option<usize>,
    prev: Option<usize>,
    prev_left_ms: f32,
    valid: bool,
}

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
    focus: FocusConfig,
}

impl Ctx<'_, '_> {
    fn col(&self, c: Rgba, alpha: f32) -> [f32; 4] {
        rgba(c, alpha * self.g)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Lyric,
    Gap,
}

#[derive(Clone, Copy, Debug)]
struct RowItem {
    kind: RowKind,
    start_ms: u64,
    line_idx: usize,
}

fn doc_fingerprint(doc: &LyricsDoc, rows: usize) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    mix(rows as u64);
    mix(doc.lines.len() as u64);
    mix(doc.sync.rank() as u64);
    if let Some(l) = doc.lines.first() {
        mix(l.start_ms);
        mix(l.text.len() as u64);
    }
    if let Some(l) = doc.lines.last() {
        mix(l.start_ms);
        mix(l.text.len() as u64);
    }
    mix(doc.source_label.len() as u64);
    h
}

fn build_rows(doc: &LyricsDoc, gap_ms: u64, duration_ms: Option<u64>) -> Vec<RowItem> {
    if !doc.sync.is_synced() {
        return doc
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| RowItem {
                kind: RowKind::Lyric,
                start_ms: l.start_ms,
                line_idx: i,
            })
            .collect();
    }
    let gaps = doc.instrumental_gaps(gap_ms, duration_ms);
    let mut rows: Vec<RowItem> = Vec::with_capacity(doc.lines.len() + gaps.len());
    let mut gi = 0usize;
    for (i, line) in doc.lines.iter().enumerate() {
        while gi < gaps.len() && gaps[gi].end_ms <= line.start_ms {
            let g = &gaps[gi];
            rows.push(RowItem {
                kind: RowKind::Gap,
                start_ms: g.start_ms,
                line_idx: 0,
            });
            gi += 1;
        }
        rows.push(RowItem {
            kind: RowKind::Lyric,
            start_ms: line.start_ms,
            line_idx: i,
        });
    }
    while gi < gaps.len() {
        let g = &gaps[gi];
        rows.push(RowItem {
            kind: RowKind::Gap,
            start_ms: g.start_ms,
            line_idx: 0,
        });
        gi += 1;
    }
    rows.sort_by_key(|r| r.start_ms);
    rows
}

fn active_row_at(rows: &[RowItem], t_ms: u64) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    let idx = rows.partition_point(|r| r.start_ms <= t_ms);
    if idx == 0 {
        None
    } else {
        Some(idx - 1)
    }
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
    glow_atlas: HashMap<(cosmic_text::CacheKey, u32), Option<AtlasEntry>>,
    atlas_x: u32,
    atlas_y: u32,
    atlas_row: u32,
    pending_uploads: Vec<GlyphUpload>,
    reset_requested: bool,
    scroll: ScrollState,
    highlight: HighlightTrack,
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
            glow_atlas: HashMap::new(),
            atlas_x: 0,
            atlas_y: 0,
            atlas_row: 0,
            pending_uploads: Vec::new(),
            reset_requested: false,
            scroll: ScrollState::default(),
            highlight: HighlightTrack::default(),
        }
    }

    /// Remember which lyric line is active. `None` means no lyric line is
    /// active right now (intro, instrumental gap); the previous line then
    /// fades its highlight out.
    fn note_active_line(&mut self, doc_fp: u64, line_idx: Option<usize>, t_ms: f32) {
        let hl = &mut self.highlight;
        if !hl.valid || hl.doc_fp != doc_fp {
            *hl = HighlightTrack {
                doc_fp,
                active: line_idx,
                prev: None,
                prev_left_ms: t_ms,
                valid: true,
            };
            return;
        }
        if hl.active != line_idx {
            hl.prev = hl.active;
            hl.prev_left_ms = t_ms;
            hl.active = line_idx;
        }
    }

    /// Remaining highlight (`1..0`) of a line that stopped being active:
    /// 400 ms ease-out in Apple Music, 500 ms ease in Better Lyrics.
    fn exit_fade(&self, doc_fp: u64, line_idx: usize, t_ms: f32, animation: AnimationStyle) -> f32 {
        let hl = &self.highlight;
        if !hl.valid || hl.doc_fp != doc_fp || hl.prev != Some(line_idx) {
            return 0.0;
        }
        if t_ms < hl.prev_left_ms {
            return 0.0;
        }
        let elapsed = t_ms - hl.prev_left_ms;
        match animation {
            AnimationStyle::BetterLyrics => anim::fade_out(elapsed),
            AnimationStyle::AppleMusic => anim::exit_fade(elapsed),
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
        self.glow_atlas.clear();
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

    fn ensure_glyph(&mut self, key: &cosmic_text::CacheKey) -> Option<AtlasEntry> {
        if self.reset_requested {
            return None;
        }
        if let Some(e) = self.atlas.get(key) {
            return if e.empty { None } else { Some(*e) };
        }
        let Some((left, top, w, h, data)) = self.swash_image(key) else {
            self.atlas.insert(
                *key,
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
                },
            );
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
                self.atlas.insert(
                    *key,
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
                    },
                );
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

    /// Blurred copy of a glyph, used for the bloom and the emphasis halo.
    /// `sigma_px` is the Gaussian standard deviation in physical pixels; the
    /// entry is cached in the atlas per glyph and per quarter-pixel sigma and
    /// expanded by the halo radius on every side.
    fn ensure_glow(&mut self, key: &cosmic_text::CacheKey, sigma_px: f32) -> Option<AtlasEntry> {
        if self.reset_requested {
            return None;
        }
        let bucket = (sigma_px.max(0.5) * 4.0).round() as u32;
        let gkey = (*key, bucket);
        if let Some(entry) = self.glow_atlas.get(&gkey) {
            return *entry;
        }
        let Some((left, top, w, h, data)) = self.swash_image(key) else {
            self.glow_atlas.insert(gkey, None);
            return None;
        };
        let count = (w * h) as usize;
        if data.len() != count {
            // Colour glyphs (emoji) are drawn without a halo.
            self.glow_atlas.insert(gkey, None);
            return None;
        }
        let sigma = (bucket as f32 / 4.0).max(1.0);
        let pad = (sigma * 2.2).ceil() as u32;
        let gw = w + pad * 2;
        let gh = h + pad * 2;
        let mut plane = vec![0.0f32; (gw * gh) as usize];
        for y in 0..h {
            for x in 0..w {
                plane[((y + pad) * gw + x + pad) as usize] =
                    data[(y * w + x) as usize] as f32 / 255.0;
            }
        }
        let blurred = gaussian_blur(&plane, gw as usize, gh as usize, sigma);
        let peak = blurred.iter().fold(0.0f32, |m, v| m.max(*v));
        if peak <= 1e-4 {
            self.glow_atlas.insert(gkey, None);
            return None;
        }
        let (ax, ay) = self.alloc_atlas_rect(gw, gh)?;
        let gain = 1.0 / peak;
        let mut pixels = Vec::with_capacity((gw * gh * 4) as usize);
        for v in &blurred {
            let a = (v * gain * 255.0).round().clamp(0.0, 255.0) as u8;
            pixels.extend_from_slice(&[255, 255, 255, a]);
        }
        let entry = self.atlas_entry(ax, ay, gw, gh, left - pad as i32, top + pad as i32, false);
        self.pending_uploads.push(GlyphUpload {
            x: ax,
            y: ay,
            w: gw,
            h: gh,
            data: pixels,
        });
        self.glow_atlas.insert(gkey, Some(entry));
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
                    start: g.start,
                    run: run_idx,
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
        let paint = Paint {
            a: ctx.col(color, alpha),
            b: ctx.col(color, alpha),
            sweep: [0.0, 0.0],
            use_sweep: false,
            blur: 0.0,
        };
        let mut sets = EmitSets::default();
        for raw in &shaped.glyphs {
            let Some(e) = self.ensure_glyph(&raw.cache_key) else {
                continue;
            };
            if let Some(o) = &ctx.outline {
                let op = Paint {
                    a: ctx.col(o.color, 0.5 * alpha),
                    b: ctx.col(o.color, 0.5 * alpha),
                    sweep: [0.0, 0.0],
                    use_sweep: false,
                    blur: 0.0,
                };
                for (dx, dy) in OUTLINE_DIRS {
                    sets.under.push(quad(
                        raw,
                        &e,
                        op,
                        Transform::IDENTITY,
                        (dx * o.dist, dy * o.dist),
                    ));
                }
            }
            sets.regular
                .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
        }
        sets.flush(&mut scene.glyphs);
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
        let s = req.scale.max(0.5);
        let w = width as f32;
        let h = height as f32;
        let g = req.opacity.clamp(0.05, 1.0);
        let palette = &req.palette;
        let focus = FocusConfig::for_animation(req.animation);
        let outline = if req.outline && !req.font_family.is_empty() || req.outline {
            let light_text = palette.unsung.luminance() > 0.45 || palette.accent.luminance() > 0.45;
            let color = if light_text {
                Rgba::opaque(0, 0, 0)
            } else {
                Rgba::opaque(255, 255, 255)
            };
            Some(Outline {
                dist: req.outline_width.max(0.0) * s * 1.25,
                color,
            })
        } else {
            None
        };
        let ctx = Ctx {
            req,
            w,
            h,
            s,
            g,
            family: &req.font_family,
            lh: req.line_height.clamp(1.0, 2.2),
            palette,
            outline,
            focus,
        };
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

    fn credit_text(ctx: &Ctx<'_, '_>) -> Option<String> {
        if !ctx.req.show_credit {
            return None;
        }
        let doc = ctx.req.lyrics?;
        if let Some(c) = ctx.req.credit.or(doc.credit.as_ref()) {
            Some(c.text())
        } else {
            Some(format!("Paroles : {}", doc.source_label))
        }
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
            let (_phase, scale) = anim::instrumental_dot(t_ms as f32, i);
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

    // ------------------------------------------------------------------
    // Lyric line drawing
    // ------------------------------------------------------------------

    /// Bloom and emphasis halo of one glyph on the active line: only the
    /// already-sung part glows, and a held word adds the per-letter halo.
    #[allow(clippy::too_many_arguments)]
    fn push_apple_glow(
        &mut self,
        sets: &mut EmitSets,
        ctx: &Ctx<'_, '_>,
        spec: &LineSpec<'_>,
        raw: &RawGlyph,
        tr: Transform,
        gx: f32,
        gw: f32,
        progress: f32,
        sweep: Option<(f32, f32)>,
        emphasis: Option<anim::AppleChar>,
        alpha_mul: f32,
    ) {
        if !spec.draw_glow || spec.is_bg {
            return;
        }
        let coverage = match sweep {
            Some((b0, b1)) => ((gx + gw * 0.5 - b0) / (b1 - b0).max(1.0)).clamp(0.0, 1.0),
            None => {
                if progress >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        };
        if coverage <= 0.01 {
            return;
        }
        let bloom = anim::APPLE_BASE_GLOW_ALPHA * coverage * alpha_mul;
        let (alpha, sigma_px) = match emphasis {
            Some(c) if c.glow_alpha > 0.015 => (
                (bloom * 0.5 + c.glow_alpha * coverage * alpha_mul).min(1.0),
                (spec.font_px * c.glow_radius_em * 0.5).max(1.0),
            ),
            _ => (bloom, (spec.font_px * anim::APPLE_BLOOM_SIGMA_EM).max(1.0)),
        };
        if alpha <= 0.015 {
            return;
        }
        if let Some(ge) = self.ensure_glow(&raw.cache_key, sigma_px) {
            let color = ctx.col(spec.sung, alpha);
            let paint = Paint {
                a: color,
                b: color,
                sweep: [0.0, 0.0],
                use_sweep: false,
                blur: 0.0,
            };
            sets.glows.push(quad(raw, &ge, paint, tr, (0.0, 0.0)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line_apple(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        spec: &LineSpec<'_>,
    ) -> f32 {
        let shaped = self.shape_text(
            spec.text,
            spec.font_px,
            spec.weight,
            ctx.family,
            ctx.lh,
            spec.max_w,
            spec.align,
            spec.x,
            spec.y,
        );
        let height = shaped.height.max(spec.font_px * 1.05);
        if shaped.glyphs.is_empty() {
            return height;
        }
        let t_ms = spec.t_ms;
        let t = t_ms as f32;
        let entries: Vec<Option<AtlasEntry>> = shaped
            .glyphs
            .iter()
            .map(|g| self.ensure_glyph(&g.cache_key))
            .collect();

        let word_highlight =
            spec.active && spec.synced && spec.word_level && !spec.words.is_empty();
        let line_highlight = spec.active && spec.synced && !word_highlight;
        // The active line fades in while the focus settles on it.
        let focus_in = if spec.active && !spec.is_bg {
            spec.focus_opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let alpha_mul = if spec.is_bg { 0.85 } else { 1.0 } * focus_in;
        let feather_px = spec.font_px * anim::APPLE_WORD_FEATHER_EM;

        let mut sets = EmitSets::default();
        let outline_alpha = if spec.active {
            0.6
        } else {
            0.6 * spec.focus_opacity
        };
        let outline_paint = ctx.outline.as_ref().map(|o| {
            (
                Paint {
                    a: ctx.col(o.color, outline_alpha),
                    b: ctx.col(o.color, outline_alpha),
                    sweep: [0.0, 0.0],
                    use_sweep: false,
                    blur: 0.0,
                },
                o.dist,
            )
        });

        if !word_highlight && !line_highlight {
            // Inactive or plain line: uniform text. A line that just stopped
            // being active blends from the highlight colour back to the
            // resting colour over 400 ms.
            let base_alpha = if spec.active {
                0.9
            } else {
                0.88 * spec.focus_opacity.clamp(0.0, 1.0)
            } * alpha_mul;
            let base = ctx.col(spec.unsung, base_alpha);
            let color = if spec.exit_fade > 0.0 {
                let sung = ctx.col(spec.sung, spec.focus_opacity.clamp(0.6, 1.0) * alpha_mul);
                mix_rgba(base, sung, spec.exit_fade)
            } else {
                base
            };
            let paint = Paint {
                a: color,
                b: color,
                sweep: [0.0, 0.0],
                use_sweep: false,
                blur: if spec.active { 0.0 } else { spec.blur },
            };
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                sets.regular
                    .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
            }
        } else if line_highlight {
            // Line-synced lyrics: the line runs from line_start to line_end.
            // Each word gets an estimated window from its syllable weight,
            // then sweeps with the Apple Music feathered edge, floats up and,
            // when held long enough, gets the per-letter emphasis.
            let raw_spans = text_word_spans(spec.text);
            let spans = if raw_spans.is_empty() {
                vec![(0, spec.text.len())]
            } else {
                raw_spans
            };
            let spans3: Vec<(usize, usize, usize)> = spans
                .iter()
                .enumerate()
                .map(|(i, (s, e))| (*s, *e, i))
                .collect();
            let glyph_word: Vec<Option<usize>> = shaped
                .glyphs
                .iter()
                .map(|g| find_span(&spans3, g.start))
                .collect();
            let weights: Vec<f32> = spans
                .iter()
                .map(|(s, e)| anim::syllable_weight(&spec.text[*s..*e]))
                .collect();
            let windows = anim::apple_line_word_windows(
                &weights,
                spec.line_start as f32,
                spec.line_end as f32,
            );
            let word_emph: Vec<Option<anim::AppleEmphasis>> = spans
                .iter()
                .enumerate()
                .map(|(i, (s, e))| {
                    let (ws, we) = windows
                        .get(i)
                        .copied()
                        .unwrap_or((spec.line_start as f32, spec.line_end as f32));
                    anim::apple_emphasis_for(&spec.text[*s..*e], ws, we, i + 1 == spans.len())
                })
                .collect();
            let mut word_ext: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
            let mut word_letter_count: HashMap<usize, usize> = HashMap::new();
            let mut word_letter_map: HashMap<(usize, usize, usize), usize> = HashMap::new();
            let mut glyph_letter_word: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let Some(widx) = glyph_word[i] else { continue };
                let x0 = (raw.x + e.left) as f32;
                let x1 = x0 + e.w as f32;
                let ent = word_ext
                    .entry((raw.run, widx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
                let lkey = (widx, raw.run, raw.start);
                let count = word_letter_count.entry(widx).or_insert(0);
                glyph_letter_word[i] = Some(*word_letter_map.entry(lkey).or_insert_with(|| {
                    let idx = *count;
                    *count += 1;
                    idx
                }));
            }
            let a_unsung = ctx.col(spec.unsung, anim::APPLE_ACTIVE_UNSUNG_ALPHA * alpha_mul);
            let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let gx = (raw.x + e.left) as f32;
                let gy = (raw.y - e.top) as f32;
                let gw = e.w as f32;
                let gh = e.h as f32;
                let Some(widx) = glyph_word[i] else {
                    let paint = Paint {
                        a: a_unsung,
                        b: a_unsung,
                        sweep: [0.0, 0.0],
                        use_sweep: false,
                        blur: 0.0,
                    };
                    push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                    sets.regular
                        .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
                    continue;
                };
                let (ws, we) = windows
                    .get(widx)
                    .copied()
                    .unwrap_or((spec.line_start as f32, spec.line_end as f32));
                let (wx0, wx1) = word_ext
                    .get(&(raw.run, widx))
                    .copied()
                    .unwrap_or((gx, gx + gw));
                let (paint, sweep) = apple_paint(t, ws, we, wx0, wx1, feather_px, a_unsung, b_sung);
                let letter_idx = glyph_letter_word[i].unwrap_or(0);
                let letter_count = word_letter_count.get(&widx).copied().unwrap_or(1);
                let mut emphasis_state = None;
                let tr = if let Some(ep) = word_emph.get(widx).copied().flatten() {
                    let cstart = anim::apple_emphasis_char_start(
                        ws,
                        ep.duration_ms,
                        letter_idx,
                        letter_count,
                    );
                    let state = anim::apple_emphasis_char(
                        t,
                        cstart,
                        letter_idx,
                        letter_count,
                        ep,
                        spec.is_bg,
                    );
                    emphasis_state = Some(state);
                    apple_char_transform(gx, gy, gw, gh, spec.font_px, state)
                } else {
                    let lift = anim::apple_word_float(t, ws, we);
                    apple_float_transform(gx, gy, gw, gh, spec.font_px, lift)
                };
                push_outline(&mut sets, raw, &e, tr, outline_paint);
                let progress = anim::apple_sweep_progress(t, ws, we);
                self.push_apple_glow(
                    &mut sets,
                    ctx,
                    spec,
                    raw,
                    tr,
                    gx,
                    gw,
                    progress,
                    sweep,
                    emphasis_state,
                    alpha_mul,
                );
                sets.regular.push(quad(raw, &e, paint, tr, (0.0, 0.0)));
            }
        } else {
            // Word / syllable level (rich sync): each timed part sweeps with
            // the Apple Music feathered edge; whole words float up and held
            // words get the per-letter emphasis.
            let spans = word_spans(spec.words);
            let spans3: Vec<(usize, usize, usize)> = spans
                .iter()
                .enumerate()
                .map(|(i, (s, e))| (*s, *e, i))
                .collect();
            let first_start = spans.first().map(|s| s.0).unwrap_or(0);
            // (start, end, (start_ms, end_ms)) per timed part of each word.
            type PartTiming = (usize, usize, (u64, u64));
            let part_spans_all: Vec<Vec<PartTiming>> = spec
                .words
                .iter()
                .map(|w| {
                    part_spans(w)
                        .into_iter()
                        .map(|(s, e, _, b, e2)| (s, e, (b, e2)))
                        .collect()
                })
                .collect();
            // Whole-word timing for the float and the emphasis: union of parts.
            let word_timing: Vec<(f32, f32, Option<anim::AppleEmphasis>)> = spec
                .words
                .iter()
                .enumerate()
                .map(|(widx, w)| {
                    let mut ws = w.start_ms;
                    let mut we = w.end_ms.max(w.start_ms + 1);
                    if let Some(parts) = part_spans_all.get(widx) {
                        for (_, _, (b, e2)) in parts {
                            ws = ws.min(*b);
                            we = we.max(*e2);
                        }
                    }
                    let wsf = ws as f32;
                    let wef = we.max(ws + 1) as f32;
                    let emph =
                        anim::apple_emphasis_for(&w.text, wsf, wef, widx + 1 == spec.words.len());
                    (wsf, wef, emph)
                })
                .collect();
            let glyph_word: Vec<Option<usize>> = shaped
                .glyphs
                .iter()
                .map(|g| {
                    let rel = g.start.saturating_sub(first_start);
                    find_span(&spans3, rel)
                })
                .collect();
            let mut word_ext: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
            let mut part_ext: HashMap<(usize, usize, usize), (f32, f32)> = HashMap::new();
            let mut word_letter_count: HashMap<usize, usize> = HashMap::new();
            let mut word_letter_map: HashMap<(usize, usize, usize), usize> = HashMap::new();
            let mut glyph_part: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
            let mut glyph_letter_word: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let Some(widx) = glyph_word[i] else { continue };
                let x0 = (raw.x + e.left) as f32;
                let x1 = x0 + e.w as f32;
                let ent = word_ext
                    .entry((raw.run, widx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
                let wstart = spans[widx].0;
                let rel = raw.start.saturating_sub(wstart);
                let pidx = find_span(&part_spans_all[widx], rel).unwrap_or(0);
                glyph_part[i] = Some(pidx);
                let ent = part_ext
                    .entry((raw.run, widx, pidx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
                let wkey = (widx, raw.run, raw.start);
                let wcount = word_letter_count.entry(widx).or_insert(0);
                glyph_letter_word[i] = Some(*word_letter_map.entry(wkey).or_insert_with(|| {
                    let idx = *wcount;
                    *wcount += 1;
                    idx
                }));
            }
            let a_unsung = ctx.col(spec.unsung, anim::APPLE_ACTIVE_UNSUNG_ALPHA * alpha_mul);
            let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let gx = (raw.x + e.left) as f32;
                let gy = (raw.y - e.top) as f32;
                let gw = e.w as f32;
                let gh = e.h as f32;
                let (Some(widx), Some(pidx)) = (glyph_word[i], glyph_part[i]) else {
                    let paint = Paint {
                        a: a_unsung,
                        b: a_unsung,
                        sweep: [0.0, 0.0],
                        use_sweep: false,
                        blur: 0.0,
                    };
                    push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                    sets.regular
                        .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
                    continue;
                };
                let w = &spec.words[widx];
                let (pstart, pend) = part_spans_all[widx]
                    .get(pidx)
                    .map(|(_, _, (b, e2))| (*b, *e2))
                    .unwrap_or((w.start_ms, w.end_ms));
                let pstart_f = pstart as f32;
                let pend_f = pend as f32;
                let (ax0, ax1) = part_ext
                    .get(&(raw.run, widx, pidx))
                    .copied()
                    .unwrap_or((gx, gx + gw));
                let (paint, sweep) =
                    apple_paint(t, pstart_f, pend_f, ax0, ax1, feather_px, a_unsung, b_sung);
                let (wstart_f, wend_f, emph) = word_timing[widx];
                let letter_idx = glyph_letter_word[i].unwrap_or(0);
                let letter_count = word_letter_count.get(&widx).copied().unwrap_or(1);
                let mut emphasis_state = None;
                let tr = if let Some(ep) = emph {
                    let cstart = anim::apple_emphasis_char_start(
                        wstart_f,
                        ep.duration_ms,
                        letter_idx,
                        letter_count,
                    );
                    let state = anim::apple_emphasis_char(
                        t,
                        cstart,
                        letter_idx,
                        letter_count,
                        ep,
                        spec.is_bg,
                    );
                    emphasis_state = Some(state);
                    apple_char_transform(gx, gy, gw, gh, spec.font_px, state)
                } else {
                    let lift = anim::apple_word_float(t, wstart_f, wend_f);
                    apple_float_transform(gx, gy, gw, gh, spec.font_px, lift)
                };
                push_outline(&mut sets, raw, &e, tr, outline_paint);
                let progress = anim::apple_sweep_progress(t, pstart_f, pend_f);
                self.push_apple_glow(
                    &mut sets,
                    ctx,
                    spec,
                    raw,
                    tr,
                    gx,
                    gw,
                    progress,
                    sweep,
                    emphasis_state,
                    alpha_mul,
                );
                sets.regular.push(quad(raw, &e, paint, tr, (0.0, 0.0)));
            }
        }

        if (spec.line_scale - 1.0).abs() > 0.0005 {
            let cx = spec.x + shaped.width * 0.5;
            let cy = spec.y + height * 0.5;
            scale_quads(&mut sets.under, spec.line_scale, cx, cy);
            scale_quads(&mut sets.glows, spec.line_scale, cx, cy);
            scale_quads(&mut sets.regular, spec.line_scale, cx, cy);
        }
        sets.flush(&mut scene.glyphs);
        height
    }

    /// Draw one lyric line with the selected animation engine.
    fn draw_line(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>, spec: &LineSpec<'_>) -> f32 {
        match ctx.req.animation {
            AnimationStyle::BetterLyrics => self.draw_line_blyrics(scene, ctx, spec),
            AnimationStyle::AppleMusic => self.draw_line_apple(scene, ctx, spec),
        }
    }

    /// Better Lyrics default theme: line-synced words fade in one word every
    /// 50 ms with a halo, a wobble and the letter lift wave; word-timed parts
    /// sweep, glow, wobble and stagger their letters.
    #[allow(clippy::too_many_arguments)]
    fn draw_line_blyrics(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        spec: &LineSpec<'_>,
    ) -> f32 {
        let shaped = self.shape_text(
            spec.text,
            spec.font_px,
            spec.weight,
            ctx.family,
            ctx.lh,
            spec.max_w,
            spec.align,
            spec.x,
            spec.y,
        );
        let height = shaped.height.max(spec.font_px * 1.05);
        if shaped.glyphs.is_empty() {
            return height;
        }
        let t_ms = spec.t_ms;
        let t = t_ms as f32;
        let entries: Vec<Option<AtlasEntry>> = shaped
            .glyphs
            .iter()
            .map(|g| self.ensure_glyph(&g.cache_key))
            .collect();

        let word_highlight =
            spec.active && spec.synced && spec.word_level && !spec.words.is_empty();
        let line_highlight = spec.active && spec.synced && !word_highlight;
        let alpha_mul = if spec.is_bg { 0.85 } else { 1.0 };

        let mut sets = EmitSets::default();
        let outline_alpha = if spec.active {
            0.6
        } else {
            0.6 * spec.focus_opacity
        };
        let outline_paint = ctx.outline.as_ref().map(|o| {
            (
                Paint {
                    a: ctx.col(o.color, outline_alpha),
                    b: ctx.col(o.color, outline_alpha),
                    sweep: [0.0, 0.0],
                    use_sweep: false,
                    blur: 0.0,
                },
                o.dist,
            )
        });

        if !word_highlight && !line_highlight {
            // Inactive or plain line: uniform text. A line that just stopped
            // being active blends from the highlight colour back to the
            // resting colour over 500ms.
            let base_alpha = if spec.active {
                0.9
            } else {
                0.88 * spec.focus_opacity.clamp(0.0, 1.0)
            } * alpha_mul;
            let base = ctx.col(spec.unsung, base_alpha);
            let color = if spec.exit_fade > 0.0 {
                let sung = ctx.col(spec.sung, spec.focus_opacity.clamp(0.6, 1.0) * alpha_mul);
                mix_rgba(base, sung, spec.exit_fade)
            } else {
                base
            };
            let paint = Paint {
                a: color,
                b: color,
                sweep: [0.0, 0.0],
                use_sweep: false,
                blur: if spec.active { 0.0 } else { spec.blur },
            };
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                sets.regular
                    .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
            }
        } else if line_highlight {
            // Line-synced lyrics: Better Lyrics reveals the line word by word
            // (one word every 50ms), each word fading in over 330ms with a
            // halo, a short wobble and the letter lift wave.
            let spans = text_word_spans(spec.text);
            let spans3: Vec<(usize, usize, usize)> = spans
                .iter()
                .enumerate()
                .map(|(i, (s, e))| (*s, *e, i))
                .collect();
            let glyph_word: Vec<Option<usize>> = shaped
                .glyphs
                .iter()
                .map(|g| find_span(&spans3, g.start))
                .collect();
            let mut word_ext: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let Some(widx) = glyph_word[i] else { continue };
                let x0 = (raw.x + e.left) as f32;
                let x1 = x0 + e.w as f32;
                let ent = word_ext
                    .entry((raw.run, widx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
            }
            let a_unsung = ctx.col(spec.unsung, 0.8 * alpha_mul);
            let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
            let line_start = spec.line_start as f32;
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let gx = (raw.x + e.left) as f32;
                let gy = (raw.y - e.top) as f32;
                let gw = e.w as f32;
                let gh = e.h as f32;
                let Some(widx) = glyph_word[i] else {
                    let paint = Paint {
                        a: a_unsung,
                        b: a_unsung,
                        sweep: [0.0, 0.0],
                        use_sweep: false,
                        blur: 0.0,
                    };
                    push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                    sets.regular
                        .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
                    continue;
                };
                let wstart = line_start + widx as f32 * anim::LINE_SYNCED_WORD_DELAY_MS;
                let (dx_em, sx) = anim::wobble(t, wstart);
                let (lift_em, _) = anim::letter_wave(t, wstart, anim::LETTER_WAVE_MS, false);
                let (wx0, wx1) = word_ext
                    .get(&(raw.run, widx))
                    .copied()
                    .unwrap_or((gx, gx + gw));
                let tr = Transform {
                    x_scale: sx,
                    y_scale: 1.0,
                    pivot_x: (wx0 + wx1) * 0.5,
                    pivot_y: gy + gh,
                    dx: dx_em * spec.font_px,
                    lift_y: -lift_em * spec.font_px,
                };
                let filled = anim::fade_in(t, wstart);
                let color = mix_rgba(a_unsung, b_sung, filled);
                let paint = Paint {
                    a: color,
                    b: color,
                    sweep: [0.0, 0.0],
                    use_sweep: false,
                    blur: 0.0,
                };
                push_outline(&mut sets, raw, &e, tr, outline_paint);
                if spec.draw_glow && !spec.is_bg && filled > 0.01 {
                    let gop = anim::glow_opacity(t, wstart, wstart);
                    if gop > 0.015 {
                        let sigma = spec.font_px * anim::GLOW_RADIUS_EM * 0.5;
                        if let Some(ge) = self.ensure_glow(&raw.cache_key, sigma) {
                            let gp = Paint {
                                a: ctx.col(spec.sung, gop * filled * alpha_mul),
                                b: ctx.col(spec.sung, gop * filled * alpha_mul),
                                sweep: [0.0, 0.0],
                                use_sweep: false,
                                blur: 0.0,
                            };
                            sets.glows.push(quad(raw, &ge, gp, tr, (0.0, 0.0)));
                        }
                    }
                }
                sets.regular.push(quad(raw, &e, paint, tr, (0.0, 0.0)));
            }
        } else {
            // Word / syllable level (rich sync): per-part sweep, halo, wobble
            // and staggered letter wave as in Better Lyrics.
            let spans = word_spans(spec.words);
            let spans3: Vec<(usize, usize, usize)> = spans
                .iter()
                .enumerate()
                .map(|(i, (s, e))| (*s, *e, i))
                .collect();
            let first_start = spans.first().map(|s| s.0).unwrap_or(0);
            // (start, end, (start_ms, end_ms)) per timed part of each word.
            type PartTiming = (usize, usize, (u64, u64));
            let part_spans_all: Vec<Vec<PartTiming>> = spec
                .words
                .iter()
                .map(|w| {
                    part_spans(w)
                        .into_iter()
                        .map(|(s, e, _, b, e2)| (s, e, (b, e2)))
                        .collect()
                })
                .collect();
            let glyph_word: Vec<Option<usize>> = shaped
                .glyphs
                .iter()
                .map(|g| {
                    let rel = g.start.saturating_sub(first_start);
                    find_span(&spans3, rel)
                })
                .collect();
            let mut word_ext: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
            let mut part_ext: HashMap<(usize, usize, usize), (f32, f32)> = HashMap::new();
            let mut part_letter_count: HashMap<(usize, usize), usize> = HashMap::new();
            let mut letter_map: HashMap<(usize, usize, usize, usize), usize> = HashMap::new();
            let mut glyph_letter: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
            let mut glyph_part: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let Some(widx) = glyph_word[i] else { continue };
                let x0 = (raw.x + e.left) as f32;
                let x1 = x0 + e.w as f32;
                let ent = word_ext
                    .entry((raw.run, widx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
                let wstart = spans[widx].0;
                let rel = raw.start.saturating_sub(wstart);
                let pidx = find_span(&part_spans_all[widx], rel).unwrap_or(0);
                glyph_part[i] = Some(pidx);
                let ent = part_ext
                    .entry((raw.run, widx, pidx))
                    .or_insert((f32::MAX, f32::MIN));
                ent.0 = ent.0.min(x0);
                ent.1 = ent.1.max(x1);
                let lkey = (widx, pidx, raw.run, raw.start);
                let count = part_letter_count.entry((widx, pidx)).or_insert(0);
                let lidx = *letter_map.entry(lkey).or_insert_with(|| {
                    let idx = *count;
                    *count += 1;
                    idx
                });
                glyph_letter[i] = Some(lidx);
            }
            let a_unsung = ctx.col(spec.unsung, 0.8 * alpha_mul);
            let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                let gx = (raw.x + e.left) as f32;
                let gy = (raw.y - e.top) as f32;
                let gw = e.w as f32;
                let gh = e.h as f32;
                let (Some(widx), Some(pidx), Some(lidx)) =
                    (glyph_word[i], glyph_part[i], glyph_letter[i])
                else {
                    let paint = Paint {
                        a: a_unsung,
                        b: a_unsung,
                        sweep: [0.0, 0.0],
                        use_sweep: false,
                        blur: 0.0,
                    };
                    push_outline(&mut sets, raw, &e, Transform::IDENTITY, outline_paint);
                    sets.regular
                        .push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
                    continue;
                };
                let w = &spec.words[widx];
                let wstart = w.start_ms;
                let wend = w.end_ms.max(wstart + 1);
                let (pstart, pend) = part_spans_all[widx]
                    .get(pidx)
                    .map(|(_, _, (b, e2))| (*b, *e2))
                    .unwrap_or((wstart, wend));
                let pstart_f = pstart as f32;
                let pend_f = pend as f32;
                let p_dur = (pend_f - pstart_f).max(0.0);
                let zero_dur = p_dur <= 0.0;
                let (ax0, ax1) = part_ext
                    .get(&(raw.run, widx, pidx))
                    .copied()
                    .unwrap_or((gx, gx + gw));
                let (wx0, wx1) = word_ext
                    .get(&(raw.run, widx))
                    .copied()
                    .unwrap_or((gx, gx + gw));
                let state = anim::part_state(t_ms, pstart, pend);
                let (filled, sweep) = if zero_dur {
                    (anim::fade_in(t, pstart_f), None)
                } else {
                    match state {
                        PartState::Past => {
                            // The sweep lasts 1.6× the part duration: it keeps
                            // finishing the last letters after the part ended.
                            let edges = anim::sweep_edges(t, pstart_f, pend_f);
                            if edges.0 < 1.0 {
                                let b0 = ax0 + edges.0 * (ax1 - ax0);
                                let b1 = ax0 + edges.1 * (ax1 - ax0);
                                (1.0, Some((b0, b1)))
                            } else {
                                (1.0, None)
                            }
                        }
                        PartState::Upcoming => (0.0, None),
                        PartState::Active => {
                            let edges = anim::sweep_edges(t, pstart_f, pend_f);
                            let b0 = ax0 + edges.0 * (ax1 - ax0);
                            let b1 = ax0 + edges.1 * (ax1 - ax0);
                            (0.0, Some((b0, b1)))
                        }
                    }
                };
                let paint = match sweep {
                    Some((b0, b1)) => Paint {
                        a: a_unsung,
                        b: b_sung,
                        sweep: [b0, b1],
                        use_sweep: true,
                        blur: 0.0,
                    },
                    None => {
                        let color = mix_rgba(a_unsung, b_sung, filled);
                        Paint {
                            a: color,
                            b: color,
                            sweep: [0.0, 0.0],
                            use_sweep: false,
                            blur: 0.0,
                        }
                    }
                };
                let (dx_em, sx) = anim::wobble(t, pstart_f);
                let letter_count = part_letter_count.get(&(widx, pidx)).copied().unwrap_or(1);
                let long_note = p_dur > anim::LONG_NOTE_MS;
                let (wave_start, wave_dur) =
                    anim::letter_wave_timing(pstart_f, p_dur, lidx, letter_count, zero_dur);
                let (lift_em, swell) = anim::letter_wave(t, wave_start, wave_dur, long_note);
                let tr = Transform {
                    x_scale: sx,
                    y_scale: swell,
                    pivot_x: (wx0 + wx1) * 0.5,
                    pivot_y: gy + gh,
                    dx: dx_em * spec.font_px,
                    lift_y: -lift_em * spec.font_px,
                };
                push_outline(&mut sets, raw, &e, tr, outline_paint);
                if spec.draw_glow && !spec.is_bg {
                    let gop = anim::glow_opacity(t, pstart_f, pend_f);
                    if gop > 0.015 {
                        let coverage = match sweep {
                            Some((b0, b1)) => {
                                let cx = gx + gw * 0.5;
                                let span = (b1 - b0).max(1.0);
                                ((cx - b0) / span).clamp(0.0, 1.0)
                            }
                            None => filled,
                        };
                        if coverage > 0.01 {
                            let sigma = spec.font_px * anim::GLOW_RADIUS_EM * 0.5;
                            if let Some(ge) = self.ensure_glow(&raw.cache_key, sigma) {
                                let gp = Paint {
                                    a: ctx.col(spec.sung, gop * coverage * alpha_mul),
                                    b: ctx.col(spec.sung, gop * coverage * alpha_mul),
                                    sweep: [0.0, 0.0],
                                    use_sweep: false,
                                    blur: 0.0,
                                };
                                sets.glows.push(quad(raw, &ge, gp, tr, (0.0, 0.0)));
                            }
                        }
                    }
                }
                sets.regular.push(quad(raw, &e, paint, tr, (0.0, 0.0)));
            }
        }

        if (spec.line_scale - 1.0).abs() > 0.0005 {
            let cx = spec.x + shaped.width * 0.5;
            let cy = spec.y + height * 0.5;
            scale_quads(&mut sets.under, spec.line_scale, cx, cy);
            scale_quads(&mut sets.glows, spec.line_scale, cx, cy);
            scale_quads(&mut sets.regular, spec.line_scale, cx, cy);
        }
        sets.flush(&mut scene.glyphs);
        height
    }

    // ------------------------------------------------------------------
    // Karaoke style
    // ------------------------------------------------------------------

    fn draw_karaoke(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let req = ctx.req;
        let pal = *ctx.palette;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = req.font_size * s;
        let t = req.time_ms;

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
            self.draw_dots(
                scene,
                ctx,
                area.x + area.w * 0.5,
                area.y + area.h * 0.42,
                base * 1.4,
                t,
                0.95,
                pal.accent,
            );
            self.put_text(
                scene,
                ctx,
                "Instrumental",
                base * 0.42,
                500,
                area.w,
                Align::Center,
                area.x,
                area.y + area.h * 0.56,
                pal.unsung,
                0.8,
            );
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base, true, false);
            return;
        }
        let synced = doc.sync.is_synced();
        let doc_fp = doc_fingerprint(doc, doc.lines.len());
        // Instrumental gap?
        if synced {
            let gaps = doc.instrumental_gaps(
                req.instrumental_gap_ms,
                req.track_duration_ms.or(doc.duration_ms),
            );
            if let Some(gap) = gaps.iter().find(|g| t >= g.start_ms && t < g.end_ms) {
                if req.show_instrumental {
                    self.draw_dots(
                        scene,
                        ctx,
                        area.x + area.w * 0.5,
                        area.y + area.h * 0.40,
                        base * 1.5,
                        t,
                        0.95,
                        pal.accent,
                    );
                }
                self.note_active_line(doc_fp, None, t as f32);
                // Show the upcoming line dimmed underneath.
                if let Some(next) = doc.lines.iter().find(|l| l.start_ms >= gap.end_ms) {
                    let size = base * 0.56;
                    let align = line_align(doc, next, true);
                    let nh = self.measure_h(ctx, &next.text, size, 600, area.w);
                    let y = area.y + area.h * 0.61;
                    let spec = self.line_spec(
                        ctx,
                        doc,
                        next,
                        &next.text,
                        &next.words,
                        next.start_ms,
                        next.end_ms,
                        area.x,
                        y,
                        area.w,
                        size,
                        align,
                        false,
                        false,
                        false,
                        0.62,
                        0.0,
                        1.0,
                        t,
                    );
                    self.draw_line(scene, ctx, &spec);
                    let _ = nh;
                }
                return;
            }
        }
        let active_idx = if synced {
            doc.active_line(t)
        } else {
            let page = ((t / 3500) as usize).min(doc.lines.len().saturating_sub(1));
            Some(page)
        };
        let Some(idx) = active_idx else {
            self.note_active_line(doc_fp, None, t as f32);
            // Before the first line: show it dimmed.
            let next = &doc.lines[0];
            let size = base * 0.7;
            let align = line_align(doc, next, true);
            let hgt = self.measure_h(ctx, &next.text, size, 600, area.w);
            let spec = self.line_spec(
                ctx,
                doc,
                next,
                &next.text,
                &next.words,
                next.start_ms,
                next.end_ms,
                area.x,
                area.y + (area.h - hgt) * 0.5,
                area.w,
                size,
                align,
                false,
                false,
                false,
                0.6,
                0.0,
                1.0,
                t,
            );
            self.draw_line(scene, ctx, &spec);
            return;
        };
        let line = &doc.lines[idx];
        let next_line = doc.lines.get(idx + 1);
        self.note_active_line(doc_fp, Some(idx), t as f32);

        let active_size = base;
        let next_size = base * 0.60;
        let gap = base * 0.28;

        // Measure before drawing to centre the block vertically.
        let mut active_h = self.measure_h(ctx, &line.text, active_size, 700, area.w);
        if !line.background.is_empty() && !line.bg_text.is_empty() {
            active_h += self.measure_h(ctx, &line.bg_text, active_size * 0.62, 500, area.w)
                - active_size * 0.10;
        }
        let mut next_h = 0.0;
        if let Some(n) = next_line {
            next_h = self.measure_h(ctx, &n.text, next_size, 500, area.w);
            if !n.background.is_empty() && !n.bg_text.is_empty() {
                next_h += self.measure_h(ctx, &n.bg_text, next_size * 0.66, 500, area.w) * 0.9;
            }
        }
        let _ = next_h;
        let total = active_h
            + if next_line.is_some() {
                gap + next_h
            } else {
                0.0
            };
        let mut y = area.y + (area.h - total) * 0.46;
        let align = line_align(doc, line, true);
        let word_level = doc.sync.rank() >= SyncLevel::Word.rank();
        let spec = LineSpec {
            text: &line.text,
            words: &line.words,
            line_start: line.start_ms,
            line_end: line.end_ms,
            x: area.x,
            y,
            max_w: area.w,
            font_px: active_size,
            weight: 700,
            align,
            active: synced,
            synced,
            word_level,
            is_bg: false,
            sung: pal.accent,
            unsung: pal.unsung,
            focus_opacity: 1.0,
            blur: 0.0,
            t_ms: t,
            line_scale: 1.0,
            draw_glow: synced,
            exit_fade: 0.0,
        };
        let h1 = self.draw_line(scene, ctx, &spec);
        y += h1;
        if !line.background.is_empty() && !line.bg_text.is_empty() {
            let bg_size = active_size * 0.62;
            y -= active_size * 0.10;
            let bg_align = line_align(doc, line, true);
            let mut bg_spec = self.line_spec(
                ctx,
                doc,
                line,
                &line.bg_text,
                &line.background,
                line.start_ms,
                line.end_ms,
                area.x,
                y,
                area.w,
                bg_size,
                bg_align,
                synced,
                synced,
                word_level,
                0.9,
                0.0,
                1.0,
                t,
            );
            bg_spec.is_bg = true;
            let hb = self.draw_line(scene, ctx, &bg_spec);
            y += hb;
        }
        if let Some(n) = next_line {
            y += gap;
            let n_align = line_align(doc, n, true);
            let n_spec = self.line_spec(
                ctx, doc, n, &n.text, &n.words, n.start_ms, n.end_ms, area.x, y, area.w, next_size,
                n_align, false, false, false, 0.58, 0.0, 1.0, t,
            );
            self.draw_line(scene, ctx, &n_spec);
            y += next_h;
            if !n.background.is_empty() && !n.bg_text.is_empty() {
                let bg_size = next_size * 0.66;
                let bg_spec = self.line_spec(
                    ctx,
                    doc,
                    n,
                    &n.bg_text,
                    &n.background,
                    n.start_ms,
                    n.end_ms,
                    area.x,
                    y,
                    area.w,
                    bg_size,
                    n_align,
                    false,
                    false,
                    false,
                    0.45,
                    0.0,
                    1.0,
                    t,
                );
                self.draw_line(scene, ctx, &bg_spec);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_spec<'a>(
        &self,
        ctx: &Ctx<'_, '_>,
        _doc: &LyricsDoc,
        _line: &'a LyricLine,
        text: &'a str,
        words: &'a [LyricWord],
        line_start: u64,
        line_end: u64,
        x: f32,
        y: f32,
        max_w: f32,
        font_px: f32,
        align: Align,
        active: bool,
        synced: bool,
        word_level: bool,
        focus_opacity: f32,
        blur: f32,
        line_scale: f32,
        t_ms: u64,
    ) -> LineSpec<'a> {
        let pal = *ctx.palette;
        let _ = (_doc, _line);
        LineSpec {
            text,
            words,
            line_start,
            line_end,
            x,
            y,
            max_w,
            font_px,
            weight: 600,
            align,
            active,
            synced,
            word_level,
            is_bg: false,
            sung: pal.accent,
            unsung: pal.unsung,
            focus_opacity,
            blur,
            t_ms,
            line_scale,
            draw_glow: active,
            exit_fade: 0.0,
        }
    }

    // ------------------------------------------------------------------
    // Scrolling lyrics (shared by Scroll and Panel)
    // ------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn row_height(
        &mut self,
        ctx: &Ctx<'_, '_>,
        doc: &LyricsDoc,
        row: &RowItem,
        font_px: f32,
        max_w: f32,
    ) -> f32 {
        match row.kind {
            RowKind::Gap => font_px * 1.1,
            RowKind::Lyric => {
                let line = &doc.lines[row.line_idx];
                let mut hh = self.measure_h(ctx, &line.text, font_px, 600, max_w);
                if !line.background.is_empty() && !line.bg_text.is_empty() {
                    hh += self.measure_h(ctx, &line.bg_text, font_px * 0.62, 500, max_w)
                        - font_px * 0.10;
                }
                hh
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rel_tops(
        &mut self,
        ctx: &Ctx<'_, '_>,
        doc: &LyricsDoc,
        rows: &[RowItem],
        font_px: f32,
        max_w: f32,
        center: usize,
        window: usize,
    ) -> Vec<(usize, f32)> {
        let lo = center.saturating_sub(window);
        let hi = (center + window).min(rows.len() - 1);
        let gap = font_px * 0.42;
        let heights: Vec<f32> = (lo..=hi)
            .map(|i| self.row_height(ctx, doc, &rows[i], font_px, max_w))
            .collect();
        let ci = center - lo;
        let mut tops = vec![0.0f32; heights.len()];
        for i in (ci + 1)..heights.len() {
            tops[i] = tops[i - 1] + heights[i - 1] + gap;
        }
        for i in (0..ci).rev() {
            tops[i] = tops[i + 1] - heights[i] - gap;
        }
        (lo..=hi).zip(tops).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        doc: &LyricsDoc,
        row: &RowItem,
        area: Rect,
        y: f32,
        font_px: f32,
        single_center: bool,
        look: FocusLook,
        is_active: bool,
        doc_fp: u64,
        t_ms: u64,
    ) {
        let pal = *ctx.palette;
        match row.kind {
            RowKind::Gap => {
                if ctx.req.show_instrumental {
                    let alpha = if is_active { 0.95 } else { look.opacity * 0.8 };
                    let cy = y + font_px * 0.55;
                    let cx = area.x
                        + if single_center || !doc.duet {
                            area.w * 0.5
                        } else {
                            area.w * 0.3
                        };
                    self.draw_dots(scene, ctx, cx, cy, font_px, t_ms, alpha, pal.accent);
                }
            }
            RowKind::Lyric => {
                let line = &doc.lines[row.line_idx];
                let align = line_align(doc, line, single_center);
                let synced = doc.sync.is_synced();
                let active = is_active && synced;
                let word_level = doc.sync.rank() >= SyncLevel::Word.rank();
                let mut spec = self.line_spec(
                    ctx,
                    doc,
                    line,
                    &line.text,
                    &line.words,
                    line.start_ms,
                    line.end_ms,
                    area.x,
                    y,
                    area.w,
                    font_px,
                    align,
                    active,
                    synced,
                    word_level,
                    look.opacity,
                    look.blur_px,
                    look.scale,
                    t_ms,
                );
                if !is_active {
                    spec.exit_fade =
                        self.exit_fade(doc_fp, row.line_idx, t_ms as f32, ctx.req.animation);
                }
                let h1 = self.draw_line(scene, ctx, &spec);
                if !line.background.is_empty() && !line.bg_text.is_empty() {
                    let bg_size = font_px * 0.62;
                    let mut bg_spec = self.line_spec(
                        ctx,
                        doc,
                        line,
                        &line.bg_text,
                        &line.background,
                        line.start_ms,
                        line.end_ms,
                        area.x,
                        y + h1 - font_px * 0.10,
                        area.w,
                        bg_size,
                        align,
                        active,
                        synced,
                        word_level,
                        look.opacity * 0.88,
                        look.blur_px,
                        look.scale,
                        t_ms,
                    );
                    if !is_active {
                        bg_spec.exit_fade =
                            self.exit_fade(doc_fp, row.line_idx, t_ms as f32, ctx.req.animation);
                    }
                    self.draw_line(scene, ctx, &bg_spec);
                }
            }
        }
    }

    /// Draw the scrolling lyrics with the selected animation engine. The
    /// scroll state resets when the engine changes.
    #[allow(clippy::too_many_arguments)]
    fn draw_scrolling_lyrics(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        doc: &LyricsDoc,
        rows: &[RowItem],
        font_px: f32,
        target_frac: f32,
        active_row: Option<usize>,
        single_center: bool,
        t_ms: u64,
    ) {
        let style = ctx.req.animation;
        if self.scroll.animation != Some(style) {
            self.scroll = ScrollState {
                animation: Some(style),
                ..ScrollState::default()
            };
        }
        match style {
            AnimationStyle::BetterLyrics => self.draw_scrolling_blyrics(
                scene,
                ctx,
                area,
                doc,
                rows,
                font_px,
                target_frac,
                active_row,
                single_center,
                t_ms,
            ),
            AnimationStyle::AppleMusic => self.draw_scrolling_apple(
                scene,
                ctx,
                area,
                doc,
                rows,
                font_px,
                target_frac,
                active_row,
                single_center,
                t_ms,
            ),
        }
    }

    /// Better Lyrics scrolling: each row glides from its previous position
    /// to its new one with the theme's line-dependent duration and
    /// `cubic-bezier(0.86, 0, 0.2, 1)`; the focus look follows the visual
    /// distance from the lead line.
    #[allow(clippy::too_many_arguments)]
    fn draw_scrolling_blyrics(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        doc: &LyricsDoc,
        rows: &[RowItem],
        font_px: f32,
        target_frac: f32,
        active_row: Option<usize>,
        single_center: bool,
        t_ms: u64,
    ) {
        if rows.is_empty() || area.h < 10.0 {
            return;
        }
        let t = t_ms as f32;
        let fp = doc_fingerprint(doc, rows.len());
        if !self.scroll.initialized || self.scroll.fingerprint != fp {
            self.scroll = ScrollState {
                fingerprint: fp,
                animation: Some(AnimationStyle::BetterLyrics),
                active: None,
                prev: None,
                anim_start: t,
                last_ms: t,
                initialized: true,
                ..ScrollState::default()
            };
        }
        if active_row != self.scroll.active {
            let smooth = match (self.scroll.active, active_row) {
                (Some(p), Some(a)) => {
                    t >= self.scroll.last_ms - 30.0
                        && (t - self.scroll.last_ms) < 900.0
                        && (a as i32 - p as i32).abs() <= 3
                }
                _ => false,
            };
            self.scroll.prev = if smooth { self.scroll.active } else { None };
            self.scroll.active = active_row;
            self.scroll.anim_start = t;
        }
        self.scroll.last_ms = t;
        let active_lyric = active_row
            .and_then(|i| rows.get(i))
            .filter(|r| r.kind == RowKind::Lyric)
            .map(|r| r.line_idx);
        self.note_active_line(fp, active_lyric, t);

        let center = active_row.unwrap_or(0).min(rows.len() - 1);
        let gap = font_px * 0.42;
        let window = 4usize;
        let to_tops = self.rel_tops(ctx, doc, rows, font_px, area.w, center, window);
        let prev_tops = self
            .scroll
            .prev
            .map(|p| self.rel_tops(ctx, doc, rows, font_px, area.w, p, window));
        let center_h = self.row_height(ctx, doc, &rows[center], font_px, area.w);
        let unit = (center_h + gap).max(1.0);
        let active_top = area.y + area.h * target_frac - center_h * 0.5;

        let prev = self.scroll.prev;
        let active_now = self.scroll.active;
        let dir: i32 = match (prev, active_now) {
            (Some(p), Some(a)) if p < a => 1,
            (Some(p), Some(a)) if p > a => -1,
            _ => 0,
        };
        // Compute positions of every visible row.
        let mut placed: Vec<(usize, f32)> = Vec::with_capacity(to_tops.len());
        for (i, rel) in &to_tops {
            let y_to = active_top + rel;
            let mut y = y_to;
            if let (Some(_p), Some(a)) = (prev, active_now) {
                let role = if *i == a {
                    ScrollRole::Active
                } else if (dir > 0 && *i < a) || (dir < 0 && *i > a) {
                    ScrollRole::Above
                } else {
                    ScrollRole::Below
                };
                let dur = anim::scroll_duration_ms(role, (*i as f32 - a as f32).abs());
                let progress = ((t - self.scroll.anim_start) / dur).clamp(0.0, 1.0);
                let easing = Easing::SCROLL_EASE;
                let y_from = prev_tops
                    .as_ref()
                    .and_then(|v| v.iter().find(|(j, _)| j == i).map(|(_, r)| active_top + r))
                    .unwrap_or(y_to);
                y = y_from + (y_to - y_from) * easing.eval(progress);
            }
            let rh = self.row_height(ctx, doc, &rows[*i], font_px, area.w);
            if y + rh < area.y - 4.0 || y > area.y + area.h + 4.0 {
                continue;
            }
            placed.push((*i, y));
        }
        let y_center = placed
            .iter()
            .find(|(i, _)| *i == center)
            .map(|(_, y)| *y)
            .unwrap_or(active_top);

        // Inactive rows first, then the active row on top.
        for pass_active in [false, true] {
            for (i, y) in &placed {
                let is_active = Some(*i) == active_now && active_now.is_some();
                if is_active != pass_active {
                    continue;
                }
                let mut look = if is_active {
                    FocusLook {
                        opacity: 1.0,
                        blur_px: 0.0,
                        scale: anim::BL_ACTIVE_SCALE,
                    }
                } else {
                    let dist = (y - y_center) / unit;
                    let mut l = ctx.focus.look(dist, font_px);
                    l.opacity = focus_side_adjust(dist < 0.0, dist.abs(), l.opacity);
                    l
                };
                // Better Lyrics `--blyrics-scale-transition-duration: 0.166s`:
                // the newly active line grows from 0.95 to 1.0 while the line
                // that stops being active shrinks back to 0.95.
                if let (Some(p), Some(a)) = (prev, active_now) {
                    if *i == a || *i == p {
                        let progress = ((t - self.scroll.anim_start)
                            / anim::BL_SCALE_TRANSITION_MS)
                            .clamp(0.0, 1.0);
                        look.scale = anim::bl_line_scale(*i == a, progress);
                    }
                }
                self.draw_row(
                    scene,
                    ctx,
                    doc,
                    &rows[*i],
                    area,
                    *y,
                    font_px,
                    single_center,
                    look,
                    is_active,
                    fp,
                    t_ms,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scrolling_apple(
        &mut self,
        scene: &mut Scene,
        ctx: &Ctx<'_, '_>,
        area: Rect,
        doc: &LyricsDoc,
        rows: &[RowItem],
        font_px: f32,
        target_frac: f32,
        active_row: Option<usize>,
        single_center: bool,
        t_ms: u64,
    ) {
        if rows.is_empty() || area.h < 10.0 {
            return;
        }
        let t = t_ms as f32;
        let fp = doc_fingerprint(doc, rows.len());
        let mut first_frame = false;
        if !self.scroll.initialized || self.scroll.fingerprint != fp {
            self.scroll = ScrollState {
                fingerprint: fp,
                animation: Some(AnimationStyle::AppleMusic),
                active: None,
                pos: 0.0,
                vel: 0.0,
                last_ms: t,
                initialized: true,
                ..ScrollState::default()
            };
            first_frame = true;
        }
        let prev_active = self.scroll.active;
        let prev_pos = self.scroll.pos;
        let prev_t = self.scroll.last_ms;
        let active_lyric = active_row
            .and_then(|i| rows.get(i))
            .filter(|r| r.kind == RowKind::Lyric)
            .map(|r| r.line_idx);
        self.note_active_line(fp, active_lyric, t);

        let center = active_row.unwrap_or(0).min(rows.len() - 1);
        let window = 5usize;
        let to_tops = self.rel_tops(ctx, doc, rows, font_px, area.w, center, window);
        let center_h = self.row_height(ctx, doc, &rows[center], font_px, area.w);
        let active_top = area.y + area.h * target_frac - center_h * 0.5;

        // Apple Music scroll: a damped spring carries the whole list so the
        // active row glides to `target_frac`. A nearby line change keeps the
        // current position and velocity; a seek or a distant jump snaps.
        let mut snap = first_frame;
        let active_changed = active_row != prev_active;
        if active_changed {
            let nearby = match (prev_active, active_row) {
                (Some(p), Some(a)) => {
                    (a as i32 - p as i32).abs() <= 3 && t >= prev_t - 30.0 && (t - prev_t) < 900.0
                }
                _ => false,
            };
            if nearby && !first_frame && prev_t > 0.0 {
                if let Some(p) = prev_active {
                    let old_tops = self.rel_tops(ctx, doc, rows, font_px, area.w, p, window);
                    if let Some((_, rel)) = old_tops.iter().find(|(j, _)| *j == center) {
                        // Keep the new center row where it already is on screen.
                        self.scroll.pos = prev_pos + *rel;
                    } else {
                        snap = true;
                    }
                } else {
                    snap = true;
                }
            } else {
                snap = true;
            }
            self.scroll.active = active_row;
        }
        if snap {
            self.scroll.pos = active_top;
            self.scroll.vel = 0.0;
        } else {
            let interlude = active_row
                .map(|i| rows[i].kind == RowKind::Gap)
                .unwrap_or(false);
            let is_end = active_row.map(|i| i + 1 >= rows.len()).unwrap_or(false);
            let interval = active_row.and_then(|i| {
                if i > 0 {
                    Some(rows[i].start_ms.saturating_sub(rows[i - 1].start_ms) as f32)
                } else {
                    None
                }
            });
            let params = anim::apple_scroll_spring(interlude, interval, is_end);
            let dt = (t - prev_t).clamp(0.0, 100.0);
            if dt > 0.0 {
                anim::spring_step(
                    &mut self.scroll.pos,
                    &mut self.scroll.vel,
                    active_top,
                    params,
                    dt,
                );
            }
        }
        // A tick with no time progress (paused media clock) leaves the spring
        // where it is; once time resumes it converges to the target.
        self.scroll.last_ms = t;

        // Focus transition: when the active line changes, the fractional
        // focus position glides from the old active row to the new one over
        // 400 ms, so every row's opacity, blur and scale ease to its new
        // value while the list scrolls. A seek or first frame snaps.
        let focus_idx = active_row.map(|i| i as f32).unwrap_or(0.0);
        if snap {
            self.scroll.focus_pos = focus_idx;
            self.scroll.focus_from = focus_idx;
            self.scroll.focus_target = focus_idx;
            self.scroll.focus_start_ms = t;
        } else if active_changed {
            self.scroll.focus_from = self.scroll.focus_pos;
            self.scroll.focus_target = focus_idx;
            self.scroll.focus_start_ms = t;
        }
        let focus_progress =
            ((t - self.scroll.focus_start_ms) / anim::APPLE_FOCUS_TRANSITION_MS).clamp(0.0, 1.0);
        let focus_eased = ctx.focus.easing.eval(focus_progress);
        self.scroll.focus_pos = self.scroll.focus_from
            + (self.scroll.focus_target - self.scroll.focus_from) * focus_eased;

        let active_now = self.scroll.active;
        let y_center = self.scroll.pos;
        let mut placed: Vec<(usize, f32)> = Vec::with_capacity(to_tops.len());
        for (i, rel) in &to_tops {
            let y = y_center + rel;
            let rh = self.row_height(ctx, doc, &rows[*i], font_px, area.w);
            if y + rh < area.y - 4.0 || y > area.y + area.h + 4.0 {
                continue;
            }
            placed.push((*i, y));
        }

        // Inactive rows first, then the active row on top.
        for pass_active in [false, true] {
            for (i, y) in &placed {
                let is_active = Some(*i) == active_now && active_now.is_some();
                if is_active != pass_active {
                    continue;
                }
                // Signed distance in rows from the animated focus position:
                // 0 on the active row, fractional while the focus glides.
                let dist = *i as f32 - self.scroll.focus_pos;
                let look = ctx.focus.look(dist, font_px);
                self.draw_row(
                    scene,
                    ctx,
                    doc,
                    &rows[*i],
                    area,
                    *y,
                    font_px,
                    single_center,
                    look,
                    is_active,
                    fp,
                    t_ms,
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Scroll style
    // ------------------------------------------------------------------

    fn draw_scroll(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>) {
        let s = ctx.s;
        let req = ctx.req;
        let pal = *ctx.palette;
        let pad = 26.0 * s;
        let content = Rect {
            x: pad,
            y: pad,
            w: (ctx.w - 2.0 * pad).max(40.0),
            h: (ctx.h - 2.0 * pad).max(20.0),
        };
        let base = req.font_size * s;
        let t = req.time_ms;

        let header_h = self.draw_track_header(scene, ctx, content, base);
        let footer_size = (base * 0.26).clamp(11.0 * s, 15.0 * s);
        let footer_h = if req.show_credit && req.lyrics.is_some() {
            footer_size * 1.2 + 4.0 * s
        } else {
            0.0
        };
        let credit_y = content.y + content.h - footer_h + 4.0 * s;
        if req.show_credit && req.lyrics.is_some() {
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
            self.draw_dots(
                scene,
                ctx,
                area.x + area.w * 0.5,
                area.y + area.h * 0.42,
                base * 1.3,
                t,
                0.95,
                pal.accent,
            );
            self.put_text(
                scene,
                ctx,
                "Instrumental",
                base * 0.4,
                500,
                area.w,
                Align::Center,
                area.x,
                area.y + area.h * 0.52,
                pal.unsung,
                0.8,
            );
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base, header_h <= 0.0, false);
            return;
        }
        let rows = build_rows(
            doc,
            req.instrumental_gap_ms,
            req.track_duration_ms.or(doc.duration_ms),
        );
        let active_row = if doc.sync.is_synced() {
            active_row_at(&rows, t)
        } else {
            let page = (t / 3500) as usize;
            Some((page * 2).min(rows.len() - 1))
        };
        self.draw_scrolling_lyrics(
            scene,
            ctx,
            area,
            doc,
            &rows,
            base,
            anim::scroll_target(ctx.req.animation),
            active_row,
            true,
            t,
        );
    }

    // ------------------------------------------------------------------
    // Side panel style
    // ------------------------------------------------------------------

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
        let t = req.time_ms;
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
        let footer_h = if req.show_credit && req.lyrics.is_some() {
            footer_size * 1.25 + 3.0 * s
        } else {
            0.0
        };
        if req.show_credit && req.lyrics.is_some() {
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
            self.draw_dots(
                scene,
                ctx,
                area.x + area.w * 0.5,
                area.y + area.h * 0.40,
                base * 1.2,
                t,
                0.95,
                pal.accent,
            );
            self.put_text(
                scene,
                ctx,
                "Instrumental",
                base * 0.36,
                500,
                area.w,
                Align::Center,
                area.x,
                area.y + area.h * 0.50,
                pal.unsung,
                0.8,
            );
            return;
        }
        if doc.lines.is_empty() {
            self.draw_empty_state(scene, ctx, area, base * 0.9, false, true);
            return;
        }
        let rows = build_rows(
            doc,
            req.instrumental_gap_ms,
            req.track_duration_ms.or(doc.duration_ms),
        );
        let active_row = if doc.sync.is_synced() {
            active_row_at(&rows, t)
        } else {
            let page = (t / 3500) as usize;
            Some((page * 2).min(rows.len() - 1))
        };
        let lyric_px = base * 0.86;
        self.draw_scrolling_lyrics(
            scene, ctx, area, doc, &rows, lyric_px, 0.40, active_row, false, t,
        );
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

struct LineSpec<'a> {
    text: &'a str,
    words: &'a [LyricWord],
    line_start: u64,
    line_end: u64,
    x: f32,
    y: f32,
    max_w: f32,
    font_px: f32,
    weight: u16,
    align: Align,
    active: bool,
    synced: bool,
    word_level: bool,
    is_bg: bool,
    sung: Rgba,
    unsung: Rgba,
    focus_opacity: f32,
    blur: f32,
    t_ms: u64,
    line_scale: f32,
    draw_glow: bool,
    /// Remaining highlight (`1..0`) while the line fades out after leaving
    /// the active state; `0` for normal lines.
    exit_fade: f32,
}

fn line_align(doc: &LyricsDoc, line: &LyricLine, single_center: bool) -> Align {
    if doc.duet {
        if doc.is_secondary_singer(line) {
            Align::Right
        } else {
            Align::Left
        }
    } else if single_center {
        Align::Center
    } else {
        Align::Left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overlayrics_core::model::{SourceCredit, SyncLevel};
    use overlayrics_core::palette::Palette;

    fn frame<'a>(style: Style) -> FrameRequest<'a> {
        let mut r = FrameRequest::new(760, 440, 1.0, style, Palette::dark());
        r.time_ms = 0;
        r
    }

    fn word(text: &str, start: u64, end: u64) -> LyricWord {
        LyricWord {
            text: text.into(),
            start_ms: start,
            end_ms: end,
            parts: vec![overlayrics_core::LyricPart::new(text, start, end)],
        }
    }

    fn synced_doc() -> LyricsDoc {
        let mut doc = LyricsDoc {
            source: "lrclib".into(),
            source_label: "LRCLIB".into(),
            sync: SyncLevel::Word,
            credit: Some(SourceCredit {
                service: "LRCLIB".into(),
                url: "https://lrclib.net".into(),
                submitter: None,
                submitter_url: None,
            }),
            ..LyricsDoc::default()
        };
        doc.lines.push(LyricLine {
            start_ms: 1000,
            end_ms: 3000,
            agent: None,
            singer: None,
            kind: overlayrics_core::model::LineKind::Lyrics,
            words: vec![word("Hello", 1000, 1500), word("world", 1500, 2200)],
            background: vec![word("(ooh)", 1800, 2600)],
            text: "Hello world".into(),
            bg_text: "(ooh)".into(),
        });
        doc.lines.push(LyricLine {
            start_ms: 4000,
            end_ms: 6000,
            agent: None,
            singer: None,
            kind: overlayrics_core::model::LineKind::Lyrics,
            words: vec![word("Second", 4000, 5000), word("line", 5000, 6000)],
            background: Vec::new(),
            text: "Second line".into(),
            bg_text: String::new(),
        });
        doc.refresh_derived();
        doc
    }

    #[test]
    fn gaussian_blur_spreads_and_keeps_mass() {
        let mut plane = vec![0.0f32; 25];
        plane[12] = 1.0;
        let out = gaussian_blur(&plane, 5, 5, 1.0);
        let sum_in: f32 = plane.iter().sum();
        let sum_out: f32 = out.iter().sum();
        assert!((sum_in - sum_out).abs() < 0.05, "sum={sum_out}");
        assert!(out[12] < 1.0 && out[12] > 0.1, "center={}", out[12]);
        // Symmetric in both directions.
        assert!((out[11] - out[13]).abs() < 1e-4);
        assert!((out[7] - out[17]).abs() < 1e-4);
        assert!(out[11] > out[6]);
    }

    #[test]
    fn line_synced_words_split_on_whitespace() {
        let text = "  Let's  Dance tonight ";
        let spans = text_word_spans(text);
        let words: Vec<&str> = spans.iter().map(|(s, e)| &text[*s..*e]).collect();
        assert_eq!(words, vec!["Let's", "Dance", "tonight"]);
        assert!(text_word_spans("   ").is_empty());
    }

    #[test]
    fn word_spans_follow_single_spaces() {
        let words = vec![word("Hello", 0, 1), word("world", 1, 2)];
        let spans = word_spans(&words);
        assert_eq!(spans, vec![(0, 5), (6, 11)]);
        let spans3: Vec<(usize, usize, usize)> = spans
            .iter()
            .enumerate()
            .map(|(i, (s, e))| (*s, *e, i))
            .collect();
        assert_eq!(find_span(&spans3, 0), Some(0));
        assert_eq!(find_span(&spans3, 5), Some(0));
        assert_eq!(find_span(&spans3, 6), Some(1));
        assert_eq!(find_span(&spans3, 10), Some(1));
    }

    #[test]
    fn rows_include_instrumental_gaps() {
        let doc = synced_doc();
        let rows = build_rows(&doc, 6000, Some(20_000));
        // Outro gap (6 s -> 20 s) becomes an instrumental row.
        assert!(rows
            .iter()
            .any(|r| r.kind == RowKind::Gap && r.start_ms == 6000));
        assert!(rows
            .iter()
            .any(|r| r.kind == RowKind::Lyric && r.start_ms == 1000));
        // At 4500 ms the active row is the second lyric line.
        let active = active_row_at(&rows, 4500).unwrap();
        assert_eq!(rows[active].kind, RowKind::Lyric);
        assert_eq!(rows[active].line_idx, 1);
        // Inside the outro gap the active row is the gap, not the last line.
        let active = active_row_at(&rows, 9000).unwrap();
        assert_eq!(rows[active].kind, RowKind::Gap);
        assert_eq!(active_row_at(&rows, 0), None);
    }

    #[test]
    fn every_style_builds_without_panicking() {
        for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
            let doc = synced_doc();
            let mut req = frame(style);
            req.lyrics = Some(&doc);
            req.has_cover = true;
            req.show_cover = true;
            req.time_ms = 1800;
            req.playing = true;
            let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
            let scene = builder.build(&req, 760, 440).unwrap();
            // Background panel is always drawn.
            assert!(scene
                .shapes
                .iter()
                .any(|s| s.mode == MODE_SOLID && s.w == 760.0 && s.h == 440.0));
        }
    }

    #[test]
    fn empty_state_and_edit_overlay_add_shapes() {
        let mut req = frame(Style::Karaoke);
        req.edit_mode = true;
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        let scene = builder.build(&req, 920, 200).unwrap();
        assert!(scene.shapes.iter().any(|s| s.mode == MODE_RING));
        assert!(scene
            .shapes
            .iter()
            .any(|s| s.mode == MODE_SOLID && s.w == 920.0));
    }

    #[test]
    fn gaps_draw_instrumental_dots() {
        let mut doc = synced_doc();
        doc.lines[0].start_ms = 10_000;
        doc.lines[0].end_ms = 12_000;
        doc.lines[0].words = vec![word("Late", 10_000, 10_500), word("line", 10_500, 12_000)];
        doc.lines[0].text = "Late line".into();
        doc.lines[1].start_ms = 20_000;
        doc.lines[1].end_ms = 22_000;
        doc.lines[1].words = vec![word("Later", 20_000, 20_500), word("line", 20_500, 22_000)];
        doc.lines[1].text = "Later line".into();
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        req.time_ms = 15_000;
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        let scene = builder.build(&req, 760, 440).unwrap();
        // Three dots for the gap row, with a radius smaller than half their width.
        let dots = scene
            .shapes
            .iter()
            .filter(|s| (s.radius - s.w * 0.5).abs() < 0.01 && s.w < 40.0)
            .count();
        assert!(dots >= 3, "expected instrumental dots, got {dots}");
    }

    #[test]
    fn apple_animation_sweeps_words_and_line_synced_text() {
        // Word-level line with a held word ("Hold", 2.3 s -> emphasis) and a
        // line-synced line (one whole-line word, timings estimated from the
        // syllable weight). Without a system font no glyph is shaped, so the
        // glyph assertions only run when a font is available.
        let mut doc = synced_doc();
        doc.lines[0].words = vec![word("Hold", 1000, 3300), word("on", 3300, 4200)];
        doc.lines[0].background = Vec::new();
        doc.lines[0].bg_text = String::new();
        doc.lines[1].start_ms = 4600;
        doc.lines[1].end_ms = 7000;
        doc.lines[1].words = vec![word("Second line", 4600, 7000)];
        doc.refresh_derived();
        doc.sync = SyncLevel::Word;
        let mut line_doc = doc.clone();
        line_doc.sync = SyncLevel::Line;
        line_doc.lines[0].words[0].parts.clear();
        line_doc.lines[0].words[1].parts.clear();
        line_doc.lines[1].words[0].parts.clear();
        for doc in [&doc, &line_doc] {
            for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
                let mut req = frame(style);
                req.animation = AnimationStyle::AppleMusic;
                req.lyrics = Some(doc);
                let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
                let mut saw_glyphs = false;
                let mut saw_sweep = false;
                for step in 0..=140u64 {
                    req.time_ms = 900 + step * 40;
                    let scene = builder.build(&req, 920, 440).unwrap();
                    if !scene.glyphs.is_empty() {
                        saw_glyphs = true;
                    }
                    if scene.glyphs.iter().any(|g| g.use_sweep) {
                        saw_sweep = true;
                    }
                }
                if saw_glyphs {
                    assert!(saw_sweep, "style {style:?}: Apple Music sweep expected");
                }
            }
        }
    }

    #[test]
    fn frame_defaults_to_better_lyrics_animation() {
        let req = frame(Style::Scroll);
        assert_eq!(req.animation, AnimationStyle::BetterLyrics);
        assert!(req.background);
        assert_eq!(req.font_size, 44.0);
        assert_eq!(req.background_opacity, 0.42);
    }

    #[test]
    fn better_lyrics_animation_sweeps_words_and_animates_line_synced_text() {
        // Default preset: line-synced words fade in word by word (no sweep),
        // word-level parts use the Better Lyrics sweep and halo. Assert the
        // glyphs exist for both kinds of timings, and the sweep appears for
        // word-level timings only, for all three styles.
        let mut word_doc = synced_doc();
        word_doc.lines[0].words = vec![word("Hold", 1000, 3300), word("on", 3300, 4200)];
        word_doc.lines[0].background = Vec::new();
        word_doc.lines[0].bg_text = String::new();
        word_doc.lines[1].start_ms = 4600;
        word_doc.lines[1].end_ms = 7000;
        word_doc.lines[1].words = vec![word("Second line", 4600, 7000)];
        word_doc.refresh_derived();
        word_doc.sync = SyncLevel::Word;
        let mut line_doc = word_doc.clone();
        line_doc.sync = SyncLevel::Line;
        for line in &mut line_doc.lines {
            for w in &mut line.words {
                w.parts.clear();
            }
        }
        for (level, doc, expect_sweep) in [("line", &line_doc, false), ("word", &word_doc, true)] {
            for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
                let mut req = frame(style);
                assert_eq!(req.animation, AnimationStyle::BetterLyrics);
                req.lyrics = Some(doc);
                let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
                let mut saw_glyphs = false;
                let mut saw_sweep = false;
                for step in 0..=200u64 {
                    req.time_ms = 900 + step * 40;
                    let scene = builder.build(&req, 760, 440).unwrap();
                    if !scene.glyphs.is_empty() {
                        saw_glyphs = true;
                    }
                    if scene.glyphs.iter().any(|g| g.use_sweep) {
                        saw_sweep = true;
                    }
                }
                if saw_glyphs {
                    assert_eq!(
                        saw_sweep, expect_sweep,
                        "{level}-synced, style {style:?}: sweep presence"
                    );
                }
            }
        }
    }

    #[test]
    fn every_style_and_animation_builds_without_panicking() {
        let doc = synced_doc();
        for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
            for animation in AnimationStyle::ALL {
                let mut req = frame(style);
                req.animation = animation;
                req.lyrics = Some(&doc);
                let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
                // Play through the whole song, including the transition to
                // the next line and the held instrumental gap.
                for t in (0..=12_000u64).step_by(60) {
                    req.time_ms = t;
                    let scene = builder.build(&req, 760, 440).unwrap();
                    let _ = scene.glyphs.len() + scene.shapes.len();
                }
            }
        }
    }

    #[test]
    fn minimal_preset_draws_small_text_without_background() {
        let doc = synced_doc();
        let mut cfg = overlayrics_core::config::Config::default();
        overlayrics_core::presets::Preset::Minimal.apply(&mut cfg);
        let o = &cfg.overlay;
        assert!(!o.background && o.background_opacity == 0.0);
        assert_eq!(o.font_size, 26.0);
        let mut req = frame(cfg.general.style);
        req.font_size = o.font_size;
        req.line_height = o.line_height;
        req.background = o.background;
        req.background_opacity = o.background_opacity;
        req.radius = o.radius;
        req.outline = o.outline;
        req.outline_width = o.outline_width;
        req.opacity = o.opacity;
        req.show_track_info = o.show_track_info;
        req.show_cover = o.show_cover;
        req.lyrics = Some(&doc);
        req.time_ms = 1500;
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        let scene = builder.build(&req, 760, 440).unwrap();
        // No full-size background panel is emitted.
        let full_bg = scene
            .shapes
            .iter()
            .any(|s| s.x == 0.0 && s.y == 0.0 && s.w == 760.0 && s.h == 440.0 && s.color[3] > 0.0);
        assert!(!full_bg, "Minimal must not draw a background panel");
        // With the default look the background panel is present.
        let mut normal = frame(Style::Karaoke);
        normal.lyrics = Some(&doc);
        let scene_bg = builder.build(&normal, 760, 440).unwrap();
        assert!(scene_bg.shapes.iter().any(|s| {
            s.x == 0.0 && s.y == 0.0 && s.w == 760.0 && s.h == 440.0 && s.color[3] > 0.0
        }));
    }
}
