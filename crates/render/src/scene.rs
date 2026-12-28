//! Scene building: turns a [`FrameRequest`] into draw lists (rounded shapes and
//! textured glyph quads) and rasterises glyphs into the CPU side of the glyph
//! atlas. All coordinates are physical pixels.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use overlayrics_core::anim::{
    self, Easing, FocusConfig, FocusLook, LineTiming, ScrollCurves, Transition,
};
use overlayrics_core::color::Rgba;
use overlayrics_core::config::Style;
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
    /// Colour of a plain glyph (no sweep): fade-in overlays, base text.
    pub color_a: [f32; 4],
    /// Colour of the sung overlay (sweep glyphs) or glow source coverage.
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
    /// Plain colour.
    color: [f32; 4],
    /// Sung colour for a sweep overlay, or coverage colour for a glow mask.
    sweep_color: [f32; 4],
    /// Sweep stops in part widths.
    sweep: [f32; 2],
    /// Glyph span in part widths.
    word: [f32; 2],
    use_sweep: bool,
    rtl: bool,
    mask: bool,
}

impl Paint {
    fn plain(color: [f32; 4]) -> Self {
        Self {
            color,
            sweep_color: color,
            sweep: [0.0, 1.0],
            word: [0.0, 1.0],
            use_sweep: false,
            rtl: false,
            mask: false,
        }
    }

    /// Sung overlay painted through the sweep mask at the glyph's span.
    fn sweep(color: [f32; 4], sweep: [f32; 2], word: [f32; 2], rtl: bool) -> Self {
        Self {
            color,
            sweep_color: color,
            sweep,
            word,
            use_sweep: true,
            rtl,
            mask: false,
        }
    }

    /// Glow source: white coverage of the overlay, masked by the sweep when
    /// `use_sweep` is set.
    fn mask(
        coverage: [f32; 4],
        sweep: [f32; 2],
        word: [f32; 2],
        rtl: bool,
        use_sweep: bool,
    ) -> Self {
        Self {
            color: coverage,
            sweep_color: coverage,
            sweep,
            word,
            use_sweep,
            rtl,
            mask: true,
        }
    }

    /// Scale the alpha of the painted colour.
    fn faded(mut self, k: f32) -> Self {
        self.color[3] *= k;
        self.sweep_color[3] *= k;
        self
    }
}

/// Animated geometry of one glyph of a timed part.
#[derive(Clone, Copy)]
struct GlyphAnim {
    index: usize,
    tr: Transform,
    /// Glyph span in widths of its timed part: `(offset, width)`.
    span: [f32; 2],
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
        color_a: paint.color,
        color_b: paint.sweep_color,
        sweep: paint.sweep,
        word: paint.word,
        use_sweep: paint.use_sweep,
        rtl: paint.rtl,
        is_color: e.is_color,
        mask: paint.mask,
    }
}

/// Scale every quad of a line about `(ox, oy)` (the line transform-origin).
fn scale_glyphs(quads: &mut [GlyphDraw], scale: f32, ox: f32, oy: f32) {
    if (scale - 1.0).abs() <= 0.0005 {
        return;
    }
    for q in quads.iter_mut() {
        q.x = ox + (q.x - ox) * scale;
        q.y = oy + (q.y - oy) * scale;
        q.w *= scale;
        q.h *= scale;
    }
}

/// Outline copies of one glyph, pushed as a plain paint before the glyph.
fn push_outline(
    out: &mut Vec<GlyphDraw>,
    raw: &RawGlyph,
    e: &AtlasEntry,
    tr: Transform,
    paint: Paint,
    dist: f32,
) {
    for (dx, dy) in OUTLINE_DIRS {
        out.push(quad(raw, e, paint, tr, (dx * dist, dy * dist)));
    }
}

/// True when the first strong character of `text` is right-to-left.
fn is_rtl_text(text: &str) -> bool {
    for ch in text.chars() {
        let cp = ch as u32;
        if matches!(cp, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
        {
            return true;
        }
        if ch.is_alphabetic() {
            return false;
        }
    }
    false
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

/// Interruptible opacity, blur and scale of one row's focus look.
#[derive(Clone, Copy, Debug)]
struct FocusTrans {
    opacity: Transition,
    blur: Transition,
    scale: Transition,
}

impl Default for FocusTrans {
    fn default() -> Self {
        Self::snap(FocusLook {
            opacity: 1.0,
            blur_px: 0.0,
            scale: anim::BL_REST_SCALE,
        })
    }
}

impl FocusTrans {
    fn snap(look: FocusLook) -> Self {
        Self {
            opacity: Transition::new(look.opacity),
            blur: Transition::new(look.blur_px),
            scale: Transition::new(look.scale),
        }
    }

    /// Retarget towards `look` from the current value at `now`.
    fn retarget(&mut self, look: FocusLook, now: f32) {
        self.opacity.retarget(
            look.opacity,
            now,
            anim::FOCUS_TRANSITION_MS,
            anim::FOCUS_EASING.easing(),
        );
        self.blur.retarget(
            look.blur_px,
            now,
            anim::FOCUS_TRANSITION_MS,
            anim::FOCUS_EASING.easing(),
        );
        self.scale.retarget(
            look.scale,
            now,
            anim::LINE_SCALE_MS,
            anim::LINE_EASING.easing(),
        );
    }

    fn look(&self, now: f32) -> FocusLook {
        FocusLook {
            opacity: self.opacity.value(now).clamp(0.0, 1.0),
            blur_px: self.blur.value(now).max(0.0),
            scale: self.scale.value(now).clamp(0.5, 1.2),
        }
    }
}

/// State of the Better Lyrics scrolling: additive per-row motion curves, the
/// committed layout scroll position, and per-row focus transitions.
#[derive(Default)]
struct ScrollState {
    fingerprint: u64,
    initialized: bool,
    last_ms: f32,
    /// Row whose layout top is the origin of `committed_top`.
    center: Option<usize>,
    /// Literal singing row of the last pass (line scale and highlight).
    scale_active: Option<usize>,
    /// Focus row of the last pass (`.blyrics--active`, host focus look).
    focus: Option<usize>,
    /// Lead line whose scroll target was last committed.
    committed_lead: Option<usize>,
    committed_top: f32,
    curves: Vec<ScrollCurves>,
    effects: Vec<FocusTrans>,
    targets: Vec<FocusLook>,
}

/// Which lyric line is active, and which one just stopped being active, so
/// its highlight can fade out over 500 ms.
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
    reduced_motion: bool,
    /// True when the lyric time jumped since the last frame (seek).
    jump: bool,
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
    atlas_x: u32,
    atlas_y: u32,
    atlas_row: u32,
    pending_uploads: Vec<GlyphUpload>,
    reset_requested: bool,
    scroll: ScrollState,
    highlight: HighlightTrack,
    last_time_ms: f32,
    has_frame: bool,
    time_jumped: bool,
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
            scroll: ScrollState::default(),
            highlight: HighlightTrack::default(),
            last_time_ms: 0.0,
            has_frame: false,
            time_jumped: false,
        }
    }

    /// Remember which lyric line is active. `None` means no lyric line is
    /// active right now (intro, instrumental gap); the previous line then
    /// fades its highlight out. A seek resets the fade.
    fn note_active_line(&mut self, doc_fp: u64, line_idx: Option<usize>, t_ms: f32, jump: bool) {
        let hl = &mut self.highlight;
        if !hl.valid || hl.doc_fp != doc_fp || jump {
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
    /// 500 ms ease in Better Lyrics.
    fn exit_fade(&self, doc_fp: u64, line_idx: usize, t_ms: f32) -> f32 {
        let hl = &self.highlight;
        if !hl.valid || hl.doc_fp != doc_fp || hl.prev != Some(line_idx) {
            return 0.0;
        }
        if t_ms < hl.prev_left_ms {
            return 0.0;
        }
        anim::fade_out(t_ms - hl.prev_left_ms)
    }

    /// Build one frame. Retries once if the glyph atlas filled up.
    pub fn build(&mut self, req: &FrameRequest<'_>, width: u32, height: u32) -> Result<Scene> {
        self.pending_uploads.clear();
        // A backward or large forward time jump is a seek: the animation state
        // snaps instead of replaying stale transitions.
        let t = req.time_ms as f32;
        self.time_jumped =
            self.has_frame && (t + 1.0 < self.last_time_ms || t > self.last_time_ms + 500.0);
        self.last_time_ms = t;
        self.has_frame = true;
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
        let paint = Paint::plain(ctx.col(color, alpha));
        if let Some(o) = &ctx.outline {
            let op = Paint::plain(ctx.col(o.color, 0.5 * alpha));
            let mut under = Vec::new();
            for raw in &shaped.glyphs {
                if let Some(e) = self.ensure_glyph(&raw.cache_key) {
                    push_outline(&mut under, raw, &e, Transform::IDENTITY, op, o.dist);
                }
            }
            scene.add_glyphs(under, GlyphEffect::Direct);
        }
        let mut regular = Vec::new();
        for raw in &shaped.glyphs {
            if let Some(e) = self.ensure_glyph(&raw.cache_key) {
                regular.push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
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
        let s = req.scale.max(0.5);
        let w = width as f32;
        let h = height as f32;
        let g = req.opacity.clamp(0.05, 1.0);
        let palette = &req.palette;
        let focus = FocusConfig::better_lyrics();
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
            reduced_motion: req.reduced_motion,
            jump: self.time_jumped,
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
            let (_phase, scale) = if ctx.reduced_motion {
                (0.0, 1.0)
            } else {
                anim::instrumental_dot(t_ms as f32, i)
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

    // ------------------------------------------------------------------
    // Lyric line drawing
    // ------------------------------------------------------------------

    /// Draw one lyric line with the Better Lyrics animation.
    fn draw_line(&mut self, scene: &mut Scene, ctx: &Ctx<'_, '_>, spec: &LineSpec<'_>) -> f32 {
        self.draw_line_blyrics(scene, ctx, spec)
    }

    /// Better Lyrics default theme: line-synced words fade in one word every
    /// 50 ms with a halo, a wobble and the letter wave; word-timed parts
    /// sweep with the linear gradient mask, glow, wobble and staggered
    /// letters. Reduced motion drops the wobble, the wave and the scale.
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
        // The host focus opacity and blur apply to the whole line, highlight
        // and glow included (the engine's highlight element lives inside the
        // line element); only the resting branch below folds it separately.
        let lit_mul = alpha_mul * spec.focus_opacity.clamp(0.0, 1.0);
        let line_glyph_start = scene.glyphs.len();

        let outline_alpha = if spec.active {
            0.6
        } else {
            0.6 * spec.focus_opacity
        };
        let outline_paint = ctx
            .outline
            .as_ref()
            .map(|o| (Paint::plain(ctx.col(o.color, outline_alpha)), o.dist));

        if !word_highlight && !line_highlight {
            // Inactive or plain line: uniform text. A line that just stopped
            // being active blends from the highlight colour back to the
            // resting colour over 500 ms.
            // `--blyrics-inactive-opacity: 0.3`: resting lines are white at
            // 30 %, dimmed further by the focus opacity.
            let base_alpha = if spec.active {
                0.9
            } else {
                0.3 * spec.focus_opacity.clamp(0.0, 1.0)
            } * alpha_mul;
            let base = ctx.col(spec.unsung, base_alpha);
            let color = if spec.exit_fade > 0.0 {
                let sung = ctx.col(spec.sung, spec.focus_opacity.clamp(0.6, 1.0) * alpha_mul);
                mix_rgba(base, sung, spec.exit_fade)
            } else {
                base
            };
            let paint = Paint::plain(color);
            let mut under = Vec::new();
            let mut regular = Vec::with_capacity(shaped.glyphs.len());
            for (i, raw) in shaped.glyphs.iter().enumerate() {
                let Some(e) = entries[i] else { continue };
                if let Some((op, dist)) = outline_paint {
                    push_outline(&mut under, raw, &e, Transform::IDENTITY, op, dist);
                }
                regular.push(quad(raw, &e, paint, Transform::IDENTITY, (0.0, 0.0)));
            }
            scene.add_glyphs(under, GlyphEffect::Direct);
            // Focus blur of a non-active line goes through a separable GPU
            // Gaussian pass with the line's continuous sigma.
            let effect = if !spec.active && spec.blur > 0.05 {
                GlyphEffect::FocusBlur {
                    sigma_px: spec.blur,
                }
            } else {
                GlyphEffect::Direct
            };
            scene.add_glyphs(regular, effect);
        } else if line_highlight {
            emit_line_synced_text(
                scene,
                ctx,
                spec,
                &shaped,
                &entries,
                outline_paint,
                t,
                lit_mul,
            );
        } else {
            emit_part_sweep_text(
                scene,
                ctx,
                spec,
                &shaped,
                &entries,
                outline_paint,
                t,
                lit_mul,
            );
        }

        // The whole line scales about the Better Lyrics transform-origin
        // (`left center`, `right center` for RTL / agents v2 and v3,
        // `center center` for agent v1000).
        if (spec.line_scale - 1.0).abs() > 0.0005 {
            let oy = spec.y + height * 0.5;
            scale_glyphs(
                &mut scene.glyphs[line_glyph_start..],
                spec.line_scale,
                spec.origin_x,
                oy,
            );
        }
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
                self.note_active_line(doc_fp, None, t as f32, ctx.jump);
                // Show the upcoming line dimmed underneath.
                if let Some(next) = doc.lines.iter().find(|l| l.start_ms >= gap.end_ms) {
                    let size = base * 0.56;
                    let align = line_align(doc, next, true);
                    let nh = self.measure_h(ctx, &next.text, size, 700, area.w);
                    let y = area.y + area.h * 0.61;
                    let spec = self.line_spec(
                        ctx,
                        doc,
                        next,
                        &next.text,
                        &next.words,
                        next.start_ms,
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
            self.note_active_line(doc_fp, None, t as f32, ctx.jump);
            // Before the first line: show it dimmed.
            let next = &doc.lines[0];
            let size = base * 0.7;
            let align = line_align(doc, next, true);
            let hgt = self.measure_h(ctx, &next.text, size, 700, area.w);
            let spec = self.line_spec(
                ctx,
                doc,
                next,
                &next.text,
                &next.words,
                next.start_ms,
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
        self.note_active_line(doc_fp, Some(idx), t as f32, ctx.jump);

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
            origin_x: line_origin_x(align, area.x, area.w, line.agent.as_deref()),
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
                ctx, doc, n, &n.text, &n.words, n.start_ms, area.x, y, area.w, next_size, n_align,
                false, false, false, 0.58, 0.0, 1.0, t,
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
        line: &'a LyricLine,
        text: &'a str,
        words: &'a [LyricWord],
        line_start: u64,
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
        let _ = _doc;
        // `lyrics.css`: transform-origin is `left center` by default,
        // `right center` for RTL lines and agents v2/v3, `center center` for
        // agent v1000.
        let origin_x = line_origin_x(align, x, max_w, line.agent.as_deref());
        LineSpec {
            text,
            words,
            line_start,
            x,
            y,
            max_w,
            font_px,
            weight: 700,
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
            origin_x,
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
                let mut hh = self.measure_h(ctx, &line.text, font_px, 700, max_w);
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
                    spec.exit_fade = self.exit_fade(doc_fp, row.line_idx, t_ms as f32);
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
                        bg_spec.exit_fade = self.exit_fade(doc_fp, row.line_idx, t_ms as f32);
                    }
                    self.draw_line(scene, ctx, &bg_spec);
                }
            }
        }
    }

    /// Draw the scrolling lyrics with the Better Lyrics animation.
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
        self.draw_scrolling_blyrics(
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
        );
    }

    /// Better Lyrics scrolling: lookahead focus, grouped scroll target,
    /// additive per-row motion curves with side-dependent durations, and
    /// interruptible opacity / blur / scale transitions. A seek snaps the
    /// state; pause freezes it because every curve is evaluated at the lyric
    /// time.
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
        let reduced = ctx.reduced_motion;
        let fp = doc_fingerprint(doc, rows.len());
        let n = rows.len();
        let reset = !self.scroll.initialized || self.scroll.fingerprint != fp;
        if reset {
            self.scroll = ScrollState {
                fingerprint: fp,
                initialized: true,
                last_ms: t,
                center: None,
                scale_active: None,
                focus: None,
                committed_lead: None,
                committed_top: 0.0,
                curves: (0..n).map(|_| ScrollCurves::new()).collect(),
                effects: vec![FocusTrans::default(); n],
                targets: vec![
                    FocusLook {
                        opacity: 1.0,
                        blur_px: 0.0,
                        scale: anim::BL_REST_SCALE,
                    };
                    n
                ],
            };
        }
        self.scroll.curves.resize_with(n, ScrollCurves::new);
        self.scroll.effects.resize_with(n, FocusTrans::default);
        self.scroll.targets.resize(
            n,
            FocusLook {
                opacity: 1.0,
                blur_px: 0.0,
                scale: anim::BL_REST_SCALE,
            },
        );

        let center_idx = active_row.unwrap_or(0).min(n - 1);
        let window = 7usize;
        // Layout positions of the window rows, relative to `center_idx`.
        let to_tops = self.rel_tops(ctx, doc, rows, font_px, area.w, center_idx, window);

        // Row timings for the scroll model (top/height only inside the window;
        // rows outside get an out-of-view sentinel).
        let mut timings: Vec<LineTiming> = (0..n)
            .map(|i| {
                let start = rows[i].start_ms as f32;
                let end = if let Some(next) = rows.get(i + 1) {
                    (next.start_ms as f32).max(start + 1.0)
                } else {
                    match rows[i].kind {
                        RowKind::Lyric => {
                            let line = &doc.lines[rows[i].line_idx];
                            line.end_ms.max(rows[i].start_ms + 1) as f32
                        }
                        RowKind::Gap => start + 60_000.0,
                    }
                };
                LineTiming {
                    start_ms: start,
                    duration_ms: (end - start).max(1.0),
                    top: -1.0e9,
                    height: 0.0,
                }
            })
            .collect();

        // Re-centre the coordinate system of the committed scroll position.
        let mut snap = reset || ctx.jump;
        if self.scroll.center != Some(center_idx) {
            if let Some(old_center) = self.scroll.center {
                if !snap {
                    let old_tops =
                        self.rel_tops(ctx, doc, rows, font_px, area.w, old_center, window);
                    if let Some((_, off)) = old_tops.iter().find(|(i, _)| *i == center_idx) {
                        self.scroll.committed_top -= *off;
                    } else {
                        snap = true;
                    }
                }
            }
            self.scroll.center = Some(center_idx);
        }
        // The DOM engine measures each line box as max(offsetHeight,
        // scrollHeight). The highlight overlay overflows below the text by
        // 0.25em, so a single-line box at 48 px is 96 px (64 px text + 0.42em
        // line padding + 0.25em overlay) and a wrapped box is text + 0.67em.
        // The scroll model uses that box height; the draw layout keeps the
        // text height and the 0.42em gap separately.
        let box_extra = font_px * (0.42 + 0.25);
        for (i, top) in &to_tops {
            let rh = self.row_height(ctx, doc, &rows[*i], font_px, area.w);
            timings[*i].top = *top;
            timings[*i].height = rh + box_extra;
        }

        // Focus follows the DOM engine: `.blyrics--active` lines come from
        // `focusLines(engine, scrollTimeS, earlyScrollConsiderS)` at
        // `scroll time = lyric time + 0.5 s` with a 0.54 s lookahead, so the
        // focus moves to a line 1.04 s before it starts. The host focus look
        // (opacity, blur) is anchored on the first focused row, matching the
        // reference host; the line scale and the highlight stay on the row
        // actually being sung.
        let scroll_time = t + anim::SCROLL_TIMING_OFFSET_MS;
        let focused = anim::focused_lines(&timings, scroll_time, anim::EARLY_SCROLL_CONSIDER_MS);
        let focus_idx = focused.first().copied();
        let active_changed = self.scroll.scale_active != active_row;
        let focus_changed = self.scroll.focus != focus_idx;
        let target_look = |i: usize| -> FocusLook {
            let is_active = active_row == Some(i);
            let mut look = match focus_idx {
                Some(f) => ctx.focus.look(i as f32 - f as f32, font_px),
                None => FocusLook {
                    opacity: 1.0,
                    blur_px: 0.0,
                    scale: anim::BL_REST_SCALE,
                },
            };
            // Reduced motion flattens the line scale: `--blyrics-scale: 1`.
            look.scale = if reduced {
                1.0
            } else {
                anim::line_scale_target(is_active)
            };
            look
        };
        if reset || snap || active_changed || focus_changed {
            for i in 0..n {
                let look = target_look(i);
                self.scroll.targets[i] = look;
                if reset || snap {
                    self.scroll.effects[i] = FocusTrans::snap(look);
                } else {
                    self.scroll.effects[i].retarget(look, t);
                }
            }
        }

        // Autoscroll: like `reachedUncommittedLine` in `tick.ts`, a new lead
        // line commits its scroll target when the scroll clock reaches its
        // start (0.5 s before the line starts), not when the line starts.
        let lead = anim::followed_lines(&timings, &focused).last().copied();
        let commit = reset
            || snap
            || lead.is_some_and(|l| {
                scroll_time >= timings[l].start_ms && self.scroll.committed_lead != Some(l)
            });
        if commit {
            if let Some(decision) = anim::compute_scroll_decision(
                &timings,
                area.h,
                target_frac,
                scroll_time,
                anim::EARLY_SCROLL_CONSIDER_MS,
                anim::LYRIC_ENDING_THRESHOLD_MS,
            ) {
                // `timings` are relative to the active row (its top is 0), but
                // the DOM clamps scrollTop in layout coordinates: [0, scrollHeight -
                // viewport]. Move the target to layout coordinates, clamp, then
                // return to the active-row frame used by the draw pass.
                let gap = font_px * 0.42;
                let heights: Vec<f32> = rows
                    .iter()
                    .map(|r| self.row_height(ctx, doc, r, font_px, area.w))
                    .collect();
                let center_abs_top: f32 = heights[..center_idx].iter().map(|h| h + gap).sum();
                let content_h: f32 = heights.iter().map(|h| h + gap).sum();
                // The engine adds bottom padding so the last line can reach
                // the target ratio (`computeScrollPadding`): the container is
                // tall enough for its last line centre plus the space below
                // the target, and at least fills the viewport.
                let last_lyric = rows.iter().rposition(|r| r.kind == RowKind::Lyric);
                let last_centre = match last_lyric {
                    Some(li) => {
                        let before: f32 = heights[..li].iter().map(|h| h + gap).sum();
                        before + (heights[li] + box_extra) * 0.5
                    }
                    None => area.h,
                };
                let below_target = area.h * (1.0 - target_frac);
                let padding_bottom = (last_centre + below_target - content_h)
                    .max(area.h - content_h)
                    .max(0.0)
                    .ceil();
                let max_scroll = (content_h + padding_bottom - area.h).max(0.0);
                let target_abs = (decision.to_scroll_top + center_abs_top).clamp(0.0, max_scroll);
                let target = target_abs - center_abs_top;
                let delta = target - self.scroll.committed_top;
                if reset || snap {
                    for c in &mut self.scroll.curves {
                        c.clear();
                    }
                    self.scroll.committed_top = target;
                } else {
                    if delta.abs() > anim::SCROLL_DEADBAND_PX {
                        let plan = anim::plan_line_scroll(
                            &timings,
                            decision.lead,
                            self.scroll.committed_top,
                            target,
                            area.h,
                            anim::ScrollPlanOptions {
                                differential_effects: !reduced,
                                continues_engine_scroll: true,
                                force_full_stagger: false,
                            },
                        );
                        for p in plan {
                            if let Some(c) = self.scroll.curves.get_mut(p.line_index) {
                                c.add(t, delta, p.duration_ms, Easing::SCROLL_EASE);
                            }
                        }
                    }
                    self.scroll.committed_top = target;
                }
                self.scroll.committed_lead = Some(decision.lead);
            }
        }
        self.scroll.scale_active = active_row;
        self.scroll.focus = focus_idx;
        self.scroll.last_ms = t;
        for c in &mut self.scroll.curves {
            c.prune(t);
        }

        let active_lyric = active_row
            .and_then(|i| rows.get(i))
            .filter(|r| r.kind == RowKind::Lyric)
            .map(|r| r.line_idx);
        self.note_active_line(fp, active_lyric, t, ctx.jump || reset);

        // Visual position: layout top - committed scroll + additive curves.
        let mut placed: Vec<(usize, f32)> = Vec::with_capacity(to_tops.len());
        for (i, rel) in &to_tops {
            let curve = self
                .scroll
                .curves
                .get(*i)
                .map(|c| c.offset(t))
                .unwrap_or(0.0);
            let y = area.y + *rel - self.scroll.committed_top + curve;
            let rh = self.row_height(ctx, doc, &rows[*i], font_px, area.w);
            if y + rh < area.y - 4.0 || y > area.y + area.h + 4.0 {
                continue;
            }
            placed.push((*i, y));
        }

        // Inactive rows first, then the active row on top.
        for pass_active in [false, true] {
            for (i, y) in &placed {
                let is_active = active_row == Some(*i);
                if is_active != pass_active {
                    continue;
                }
                let mut look =
                    self.scroll
                        .effects
                        .get(*i)
                        .map(|e| e.look(t))
                        .unwrap_or(FocusLook {
                            opacity: 1.0,
                            blur_px: 0.0,
                            scale: 1.0,
                        });
                if reduced {
                    look.scale = 1.0;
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
        let footer_h = if Self::credit_visible(req) && req.lyrics.is_some() {
            footer_size * 1.2 + 4.0 * s
        } else {
            0.0
        };
        let credit_y = content.y + content.h - footer_h + 4.0 * s;
        if Self::credit_visible(req) && req.lyrics.is_some() {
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
            anim::SCROLL_TARGET,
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
        let footer_h = if Self::credit_visible(req) && req.lyrics.is_some() {
            footer_size * 1.25 + 3.0 * s
        } else {
            0.0
        };
        if Self::credit_visible(req) && req.lyrics.is_some() {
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

/// Line-synced text: one word every 50 ms, each fading in over 330 ms `ease`
/// with a glow of at least 1.2 s, a 1 s wobble and the 0.9 s letter wave.
#[allow(clippy::too_many_arguments)]
fn emit_line_synced_text(
    scene: &mut Scene,
    ctx: &Ctx<'_, '_>,
    spec: &LineSpec<'_>,
    shaped: &ShapedText,
    entries: &[Option<AtlasEntry>],
    outline: Option<(Paint, f32)>,
    t: f32,
    alpha_mul: f32,
) {
    let reduced = ctx.reduced_motion;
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
        let (Some(e), Some(widx)) = (entries[i], glyph_word[i]) else {
            continue;
        };
        let x0 = (raw.x + e.left) as f32;
        let x1 = x0 + e.w as f32;
        let ent = word_ext
            .entry((raw.run, widx))
            .or_insert((f32::MAX, f32::MIN));
        ent.0 = ent.0.min(x0);
        ent.1 = ent.1.max(x1);
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut orphans = Vec::new();
    for (i, w) in glyph_word.iter().enumerate() {
        match w {
            Some(widx) => groups.entry(*widx).or_default().push(i),
            None => orphans.push(i),
        }
    }
    let a_unsung = ctx.col(spec.unsung, 0.3 * alpha_mul);
    let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
    let line_start = spec.line_start as f32;
    for (widx, indices) in groups {
        let wstart = line_start + widx as f32 * anim::LINE_SYNCED_WORD_DELAY_MS;
        let (dx_em, sx) = if reduced {
            (0.0, 1.0)
        } else {
            anim::wobble(t, wstart)
        };
        let (lift_em, _) = if reduced {
            (0.0, 1.0)
        } else {
            anim::letter_wave(t, wstart, anim::LETTER_WAVE_MS, false)
        };
        let filled = anim::fade_in(t, wstart);
        let radius_px = anim::glow_radius_px(t, wstart, wstart, spec.font_px);
        let glow =
            spec.draw_glow && !spec.is_bg && t >= wstart && filled > 0.001 && radius_px > 0.08;
        let sigma = (radius_px * 0.5).max(0.05);
        let mut under = Vec::new();
        let mut base = Vec::new();
        let mut overlay = Vec::new();
        let mut mask = Vec::new();
        for &gi in &indices {
            let raw = &shaped.glyphs[gi];
            let Some(e) = entries[gi] else { continue };
            let gx = (raw.x + e.left) as f32;
            let gy = (raw.y - e.top) as f32;
            let gw = e.w as f32;
            let gh = e.h as f32;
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
            if let Some((op, dist)) = outline {
                push_outline(&mut under, raw, &e, tr, op, dist);
            }
            base.push(quad(raw, &e, Paint::plain(a_unsung), tr, (0.0, 0.0)));
            if filled > 0.001 {
                if glow {
                    let mp =
                        Paint::mask(b_sung, [0.0, 1.0], [0.0, 1.0], false, false).faded(filled);
                    mask.push(quad(raw, &e, mp, tr, (0.0, 0.0)));
                }
                let op = Paint::plain(b_sung).faded(filled);
                overlay.push(quad(raw, &e, op, tr, (0.0, 0.0)));
            }
        }
        scene.add_glyphs(under, GlyphEffect::Direct);
        scene.add_glyphs(base, GlyphEffect::Direct);
        if glow && !mask.is_empty() {
            scene.add_glyphs(mask, GlyphEffect::Glow { sigma_px: sigma });
        }
        if filled > 0.001 {
            scene.add_glyphs(overlay, GlyphEffect::Direct);
        }
    }
    if !orphans.is_empty() {
        let mut under = Vec::new();
        let mut base = Vec::new();
        for &gi in &orphans {
            let raw = &shaped.glyphs[gi];
            let Some(e) = entries[gi] else { continue };
            if let Some((op, dist)) = outline {
                push_outline(&mut under, raw, &e, Transform::IDENTITY, op, dist);
            }
            base.push(quad(
                raw,
                &e,
                Paint::plain(a_unsung),
                Transform::IDENTITY,
                (0.0, 0.0),
            ));
        }
        scene.add_glyphs(under, GlyphEffect::Direct);
        scene.add_glyphs(base, GlyphEffect::Direct);
    }
}

/// Word / syllable timed text: every timed part has the sweep highlight
/// (`linear-gradient` mask moving from `-0.2..-0.1` to `1.4..1.5` in part
/// widths over 1.6x its duration, starting 0.1x early), a glow over
/// `max(1.2 s, 1.2x duration)` whose radius falls from `0.8rem` (`0.8/3 em`),
/// a 1 s wobble and the staggered letter wave.
#[allow(clippy::too_many_arguments)]
fn emit_part_sweep_text(
    scene: &mut Scene,
    ctx: &Ctx<'_, '_>,
    spec: &LineSpec<'_>,
    shaped: &ShapedText,
    entries: &[Option<AtlasEntry>],
    outline: Option<(Paint, f32)>,
    t: f32,
    alpha_mul: f32,
) {
    let reduced = ctx.reduced_motion;
    let spans = word_spans(spec.words);
    if spans.is_empty() {
        return;
    }
    let spans3: Vec<(usize, usize, usize)> = spans
        .iter()
        .enumerate()
        .map(|(i, (s, e))| (*s, *e, i))
        .collect();
    let first_start = spans.first().map(|s| s.0).unwrap_or(0);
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
        .map(|g| find_span(&spans3, g.start.saturating_sub(first_start)))
        .collect();
    let mut glyph_part: Vec<Option<usize>> = vec![None; shaped.glyphs.len()];
    let mut word_ext: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
    let mut part_cells: HashMap<(usize, usize, usize), (f32, f32)> = HashMap::new();
    let mut clusters: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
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
        let Some(pidx) = find_span(&part_spans_all[widx], rel) else {
            continue;
        };
        glyph_part[i] = Some(pidx);
        let ent = part_cells
            .entry((raw.run, widx, pidx))
            .or_insert((f32::MAX, f32::MIN));
        ent.0 = ent.0.min(x0);
        ent.1 = ent.1.max(x1);
        clusters.entry((widx, pidx)).or_default().push(raw.start);
    }
    for v in clusters.values_mut() {
        v.sort_unstable();
        v.dedup();
    }
    // Spread the glyph cells of a wrapped part over its word-span, and pick
    // the pivot of its wobble and letter wave.
    let mut cell_span: HashMap<(usize, usize, usize), [f32; 2]> = HashMap::new();
    let keys: Vec<(usize, usize)> = clusters.keys().copied().collect();
    for (widx, pidx) in keys {
        let mut cells: Vec<(usize, f32, f32)> = part_cells
            .iter()
            .filter(|((_, w, p), _)| *w == widx && *p == pidx)
            .map(|((run, _, _), (x0, x1))| (*run, *x0, *x1))
            .collect();
        cells.sort_by_key(|(run, _, _)| *run);
        let total: f32 = cells
            .iter()
            .map(|(_, x0, x1)| (x1 - x0).max(0.0))
            .sum::<f32>()
            .max(1e-3);
        let mut prefix = 0.0f32;
        for (run, x0, x1) in &cells {
            let width = (*x1 - *x0).max(0.0);
            cell_span.insert((widx, pidx, *run), [prefix / total, width / total]);
            prefix += width;
        }
    }
    let mut groups: BTreeMap<(usize, usize), Vec<GlyphAnim>> = BTreeMap::new();
    let mut orphans: Vec<usize> = Vec::new();
    for (i, raw) in shaped.glyphs.iter().enumerate() {
        let Some(e) = entries[i] else { continue };
        let (Some(widx), Some(pidx)) = (glyph_word[i], glyph_part[i]) else {
            orphans.push(i);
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
        let zero = p_dur <= 0.0;
        let cluster_list = clusters.get(&(widx, pidx));
        let count = cluster_list.map(|v| v.len()).unwrap_or(1);
        let letter = cluster_list
            .and_then(|v| v.binary_search(&raw.start).ok())
            .unwrap_or(0);
        let (wave_start, wave_dur) = anim::letter_wave_timing(pstart_f, p_dur, letter, count, zero);
        let long = !zero && p_dur > anim::LONG_NOTE_MS;
        let (dx_em, sx) = if reduced {
            (0.0, 1.0)
        } else {
            anim::wobble(t, pstart_f)
        };
        let (lift_em, swell) = if reduced {
            (0.0, 1.0)
        } else {
            anim::letter_wave(t, wave_start, wave_dur, long)
        };
        let gx = (raw.x + e.left) as f32;
        let gy = (raw.y - e.top) as f32;
        let gw = e.w as f32;
        let gh = e.h as f32;
        // The engine animates each `.blyrics--letter` inline-block span
        // (transform-origin center): the wave emphasis scales the letter on
        // both axes around its own box center, and the word-group wobble
        // scales it in X. Combining both around the glyph centre is the
        // closest single transform; the 1.025 wobble width shift is tiny.
        let tr = Transform {
            x_scale: sx * swell,
            y_scale: swell,
            pivot_x: gx + gw * 0.5,
            pivot_y: gy + gh * 0.5,
            dx: dx_em * spec.font_px,
            lift_y: -lift_em * spec.font_px,
        };
        let (x0, x1) = part_cells
            .get(&(raw.run, widx, pidx))
            .copied()
            .unwrap_or((gx, gx + gw));
        let span_cell = cell_span
            .get(&(widx, pidx, raw.run))
            .copied()
            .unwrap_or([0.0, 1.0]);
        let cw = (x1 - x0).max(1e-3);
        let local_start = (gx - x0) / cw;
        let local_width = gw / cw;
        let span = [
            span_cell[0] + local_start * span_cell[1],
            (local_width * span_cell[1]).max(1e-4),
        ];
        groups
            .entry((widx, pidx))
            .or_default()
            .push(GlyphAnim { index: i, tr, span });
    }

    let a_unsung = ctx.col(spec.unsung, 0.3 * alpha_mul);
    let b_sung = ctx.col(spec.sung, 1.0 * alpha_mul);
    let mut group_keys: Vec<(usize, usize)> = groups.keys().copied().collect();
    group_keys.sort_unstable();
    for (widx, pidx) in group_keys {
        let glyphs = &groups[&(widx, pidx)];
        let w = &spec.words[widx];
        let rtl = is_rtl_text(&w.text);
        let wstart = w.start_ms;
        let wend = w.end_ms.max(wstart + 1);
        let (pstart, pend) = part_spans_all[widx]
            .get(pidx)
            .map(|(_, _, (b, e2))| (*b, *e2))
            .unwrap_or((wstart, wend));
        let pstart_f = pstart as f32;
        let pend_f = pend as f32;
        let p_dur = (pend_f - pstart_f).max(0.0);
        let zero = p_dur <= 0.0;
        let edges_t = anim::sweep_edges(t, pstart_f, pend_f);
        let edges = [edges_t.0, edges_t.1];
        let fade = if zero {
            anim::fade_in(t, pstart_f)
        } else {
            0.0
        };
        let (visible, use_sweep_overlay) = if zero {
            (fade > 0.001, false)
        } else if edges[1] <= 0.0 {
            (false, true)
        } else if edges[0] >= 1.0 {
            (true, false)
        } else {
            (true, true)
        };
        let radius_px = anim::glow_radius_px(t, pstart_f, pend_f, spec.font_px);
        let glow = spec.draw_glow
            && !spec.is_bg
            && t >= pstart_f
            && radius_px > 0.08
            && if zero { fade > 0.001 } else { edges[1] > 0.0 };
        let sigma = (radius_px * 0.5).max(0.05);
        let mut under = Vec::new();
        let mut base = Vec::new();
        let mut overlay = Vec::new();
        let mut mask = Vec::new();
        for ga in glyphs {
            let raw = &shaped.glyphs[ga.index];
            let Some(e) = entries[ga.index] else {
                continue;
            };
            if let Some((op, dist)) = outline {
                push_outline(&mut under, raw, &e, ga.tr, op, dist);
            }
            base.push(quad(raw, &e, Paint::plain(a_unsung), ga.tr, (0.0, 0.0)));
            if !visible {
                continue;
            }
            let (opaint, mpaint) = if use_sweep_overlay {
                (
                    Paint::sweep(b_sung, edges, ga.span, rtl),
                    Paint::mask(b_sung, edges, ga.span, rtl, true),
                )
            } else if zero {
                (
                    Paint::plain(b_sung).faded(fade),
                    Paint::mask(b_sung, [0.0, 1.0], ga.span, rtl, false).faded(fade),
                )
            } else {
                (
                    Paint::plain(b_sung),
                    Paint::mask(b_sung, [0.0, 1.0], ga.span, rtl, false),
                )
            };
            overlay.push(quad(raw, &e, opaint, ga.tr, (0.0, 0.0)));
            if glow {
                mask.push(quad(raw, &e, mpaint, ga.tr, (0.0, 0.0)));
            }
        }
        scene.add_glyphs(under, GlyphEffect::Direct);
        scene.add_glyphs(base, GlyphEffect::Direct);
        if glow && !mask.is_empty() {
            scene.add_glyphs(mask, GlyphEffect::Glow { sigma_px: sigma });
        }
        if visible {
            scene.add_glyphs(overlay, GlyphEffect::Direct);
        }
    }
    if !orphans.is_empty() {
        let mut under = Vec::new();
        let mut base = Vec::new();
        for &gi in &orphans {
            let raw = &shaped.glyphs[gi];
            let Some(e) = entries[gi] else { continue };
            if let Some((op, dist)) = outline {
                push_outline(&mut under, raw, &e, Transform::IDENTITY, op, dist);
            }
            base.push(quad(
                raw,
                &e,
                Paint::plain(a_unsung),
                Transform::IDENTITY,
                (0.0, 0.0),
            ));
        }
        scene.add_glyphs(under, GlyphEffect::Direct);
        scene.add_glyphs(base, GlyphEffect::Direct);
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
    /// Horizontal transform-origin of the line scale, in pixels.
    origin_x: f32,
    draw_glow: bool,
    /// Remaining highlight (`1..0`) while the line fades out after leaving
    /// the active state; `0` for normal lines.
    exit_fade: f32,
}

/// Horizontal transform-origin of the line scale (`lyrics.css`): `left
/// center` by default, `right center` for RTL lines and agents v2/v3,
/// `center center` for agent v1000.
fn line_origin_x(align: Align, x: f32, max_w: f32, agent: Option<&str>) -> f32 {
    match agent {
        Some("v1000") => x + max_w * 0.5,
        Some("v2") | Some("v3") => x + max_w,
        _ => match align {
            Align::Right => x + max_w,
            _ => x,
        },
    }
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
        let mut r = FrameRequest::new(760, 440, 1.0, style, Palette::better_lyrics());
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
    fn sweep_overlay_uses_a_part_local_gradient_mask() {
        let doc = synced_doc();
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        req.time_ms = 0;
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        // First line: "Hello" 1000-1500, "world" 1500-2200. At t=1500 the
        // first word is past its sweep (fully lit), the second starts.
        req.time_ms = 1560;
        let scene = builder.build(&req, 760, 440).unwrap();
        let swept: Vec<&GlyphDraw> = scene
            .glyphs
            .iter()
            .filter(|g| g.use_sweep && !g.mask)
            .collect();
        assert!(!swept.is_empty(), "a sweep overlay must be drawn");
        let (e0, e1) = overlayrics_core::anim::sweep_edges(1560.0, 1500.0, 2200.0);
        for g in &swept {
            assert!(
                (g.sweep[0] - e0).abs() < 1e-4 && (g.sweep[1] - e1).abs() < 1e-4,
                "edges {:?}",
                g.sweep
            );
            // The glyph span stays inside the timed part.
            assert!(
                g.word[0] >= -0.01 && g.word[0] + g.word[1] <= 1.01,
                "word span {:?}",
                g.word
            );
            assert!(g.word[1] > 0.0);
        }
        // Sweep colours are the sung colour (white), not the dimmed base.
        assert!(swept.iter().all(|g| g.color_b[3] > 0.5));
    }

    #[test]
    fn glow_is_a_separate_gpu_blur_layer_and_follows_the_word() {
        let mut doc = synced_doc();
        doc.lines[0].words = vec![word("Hello", 1000, 1500), word("world", 1500, 2200)];
        doc.lines[0].background = Vec::new();
        doc.lines[0].bg_text = String::new();
        doc.refresh_derived();
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        req.time_ms = 1100;
        let scene = builder.build(&req, 760, 440).unwrap();
        let glows: Vec<&GlyphBatch> = scene
            .batches
            .iter()
            .filter(|b| matches!(b.effect, GlyphEffect::Glow { .. }))
            .collect();
        assert!(!glows.is_empty(), "an active word must emit a glow layer");
        let sigma = match glows[0].effect {
            GlyphEffect::Glow { sigma_px } => sigma_px,
            _ => unreachable!(),
        };
        // Radius starts at 0.8rem = 0.8/3 em, CSS drop-shadow blur radius is
        // two standard deviations (sigma = radius / 2).
        let radius_px = 44.0 * 0.8 / 3.0;
        assert!(
            sigma > radius_px * 0.4 && sigma <= radius_px * 0.5 + 1e-3,
            "sigma={sigma}"
        );
        // The glow source glyphs are mask glyphs with white coverage.
        for b in &glows {
            assert!(b.end > b.start);
            for g in &scene.glyphs[b.start as usize..b.end as usize] {
                assert!(g.mask);
                assert_eq!(g.color_b[0], 1.0);
                assert!(g.color_b[3] > 0.0);
            }
        }
        // After the glow duration of the second word (max(1.2 s, 1.2 x 0.7 s)
        // from 1500 ms, i.e. until 2700 ms) the layer is gone.
        req.time_ms = 2800;
        let scene = builder.build(&req, 760, 440).unwrap();
        assert!(!scene
            .batches
            .iter()
            .any(|b| matches!(b.effect, GlyphEffect::Glow { .. })));
    }

    #[test]
    fn line_synced_text_fades_in_with_a_glow_layer() {
        let mut doc = synced_doc();
        for line in &mut doc.lines {
            for w in &mut line.words {
                w.parts.clear();
            }
        }
        doc.sync = SyncLevel::Line;
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        req.time_ms = 1030;
        let scene = builder.build(&req, 760, 440).unwrap();
        // Overlay glyphs are plain (no sweep) and carry a partial fade alpha.
        let faded: Vec<&GlyphDraw> = scene
            .glyphs
            .iter()
            .filter(|g| !g.use_sweep && !g.mask && g.color_a[3] > 0.0 && g.color_a[3] < 0.75)
            .collect();
        assert!(!faded.is_empty(), "line-synced word must fade in");
        assert!(scene.glyphs.iter().all(|g| !g.use_sweep));
        // The halo uses a GPU glow layer of at least 1.2 s.
        assert!(scene
            .batches
            .iter()
            .any(|b| matches!(b.effect, GlyphEffect::Glow { sigma_px } if sigma_px > 1.0)));
    }

    #[test]
    fn batches_cover_every_glyph_in_order() {
        let doc = synced_doc();
        for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
            let mut req = frame(style);
            req.lyrics = Some(&doc);
            let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
            for t in [1100u64, 1600, 3000, 4200] {
                req.time_ms = t;
                let scene = builder.build(&req, 760, 440).unwrap();
                let mut cursor = 0u32;
                for b in &scene.batches {
                    assert_eq!(b.start, cursor, "gap or overlap in batches for {style:?}");
                    assert!(b.end > b.start);
                    cursor = b.end;
                }
                assert_eq!(
                    cursor as usize,
                    scene.glyphs.len(),
                    "uncovered glyphs for {style:?}"
                );
                // Blur and glow layers only wrap real ranges.
                for b in &scene.batches {
                    match b.effect {
                        GlyphEffect::FocusBlur { sigma_px } | GlyphEffect::Glow { sigma_px } => {
                            assert!(sigma_px > 0.0);
                        }
                        GlyphEffect::Direct => {}
                    }
                }
            }
        }
    }

    #[test]
    fn reduced_motion_flattens_scale_and_keeps_swipe_and_glow() {
        let doc = synced_doc();
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        req.reduced_motion = true;
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        for t in (0..=7000u64).step_by(60) {
            req.time_ms = t;
            let scene = builder.build(&req, 760, 440).unwrap();
            // No focus transition ever targets a scale below 1.
            for target in &builder.scroll.targets {
                assert_eq!(target.scale, 1.0, "reduced motion keeps scale at 1");
            }
            for fx in &builder.scroll.effects {
                assert!((fx.look(t as f32).scale - 1.0).abs() < 1e-4);
            }
            let _ = scene.glyphs.len();
        }
        // Word-level sweep and glow still happen at t=1100.
        req.time_ms = 1100;
        let scene = builder.build(&req, 760, 440).unwrap();
        assert!(scene.glyphs.iter().any(|g| g.use_sweep && !g.mask));
        assert!(scene
            .batches
            .iter()
            .any(|b| matches!(b.effect, GlyphEffect::Glow { .. })));
        // Without reduced motion, non-active rows target scale 0.95.
        let mut normal = frame(Style::Scroll);
        normal.lyrics = Some(&doc);
        let mut b2 = SceneBuilder::new(crate::ATLAS_SIZE);
        normal.time_ms = 1100;
        b2.build(&normal, 760, 440).unwrap();
        assert!(b2
            .scroll
            .targets
            .iter()
            .any(|t| (t.scale - 0.95).abs() < 1e-4));
    }

    #[test]
    fn scroll_state_animates_line_changes_and_snaps_on_seek() {
        let mut doc = synced_doc();
        // Three 1.5 s lines so the committed scroll moves at each change.
        doc.lines[0].start_ms = 1000;
        doc.lines[0].end_ms = 2500;
        doc.lines[1].start_ms = 2500;
        doc.lines[1].end_ms = 4000;
        let mut third = doc.lines[1].clone();
        third.start_ms = 4000;
        third.end_ms = 5500;
        third.text = "Third line".into();
        third.words = vec![word("Third", 4000, 4700), word("line", 4700, 5500)];
        doc.lines.push(third);
        for (i, line) in doc.lines.iter_mut().enumerate() {
            for w in &mut line.words {
                let st = line.start_ms + (i as u64) * 300;
                w.start_ms = st;
                w.end_ms = st + 700;
                for p in &mut w.parts {
                    p.start_ms = st;
                    p.end_ms = st + 700;
                }
            }
        }
        doc.refresh_derived();
        let mut req = frame(Style::Scroll);
        req.lyrics = Some(&doc);
        let mut builder = SceneBuilder::new(crate::ATLAS_SIZE);
        // Run at 30 ms steps through the first line change: the scroll
        // commits 0.5 s before the line starts (at 2000 ms) and animates.
        let mut saw_running = false;
        let mut last_committed = 0.0f32;
        for t in (0..=2900u64).step_by(30) {
            req.time_ms = t;
            builder.build(&req, 760, 440).unwrap();
            if t <= 1950 {
                last_committed = builder.scroll.committed_top;
            }
            let tf = t as f32;
            if builder.scroll.curves.iter().any(|c| c.is_running(tf)) {
                saw_running = true;
            }
        }
        assert!(
            saw_running,
            "a row change must start additive motion curves"
        );
        assert_ne!(
            builder.scroll.committed_top, last_committed,
            "target must move to the next group"
        );
        // Seeking backwards snaps: curves are cleared and the committed scroll
        // matches the target for the new time immediately.
        req.time_ms = 1000;
        builder.build(&req, 760, 440).unwrap();
        assert!(builder.scroll.curves.iter().all(|c| c.is_empty()));
        // A forward jump larger than 0.5 s also snaps.
        req.time_ms = 5200;
        builder.build(&req, 760, 440).unwrap();
        assert!(builder.scroll.curves.iter().all(|c| c.is_empty()));
    }

    #[test]
    fn focus_transitions_are_interruptible_and_origin_follows_agents() {
        let look_a = FocusLook {
            opacity: 1.0,
            blur_px: 0.0,
            scale: 1.0,
        };
        let look_b = FocusLook {
            opacity: 0.9,
            blur_px: 0.0,
            scale: 0.95,
        };
        let look_c = FocusLook {
            opacity: 0.73,
            blur_px: 0.5,
            scale: 0.95,
        };
        let mut tr = FocusTrans::snap(look_a);
        tr.retarget(look_b, 0.0);
        let mid = tr.look(83.0);
        assert!(mid.scale < 1.0 && mid.scale > 0.95 && mid.opacity < 1.0 && mid.opacity > 0.9);
        // Interrupt halfway: no jump, then settle on the new target.
        tr.retarget(look_c, 83.0);
        let after = tr.look(83.0);
        assert!(
            (after.opacity - mid.opacity).abs() < 1e-3,
            "no jump on interruption"
        );
        assert!((after.scale - mid.scale).abs() < 1e-3);
        let settled = tr.look(83.0 + 400.0);
        assert!((settled.opacity - 0.73).abs() < 1e-4);
        assert!((settled.blur_px - 0.5).abs() < 1e-4);
        assert!((settled.scale - 0.95).abs() < 1e-4);
        // The interior opacity changed continuously from `mid` to 0.73.
        assert!(tr.look(400.0).blur_px > 0.0);
        // Transform origins: left by default, right for v2/v3/right-aligned,
        // center for v1000.
        assert_eq!(line_origin_x(Align::Left, 10.0, 200.0, None), 10.0);
        assert_eq!(line_origin_x(Align::Center, 10.0, 200.0, None), 10.0);
        assert_eq!(line_origin_x(Align::Right, 10.0, 200.0, None), 210.0);
        assert_eq!(line_origin_x(Align::Left, 10.0, 200.0, Some("v2")), 210.0);
        assert_eq!(line_origin_x(Align::Left, 10.0, 200.0, Some("v3")), 210.0);
        assert_eq!(
            line_origin_x(Align::Left, 10.0, 200.0, Some("v1000")),
            110.0
        );
        assert!(is_rtl_text("שלום"));
        assert!(!is_rtl_text("Hello"));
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
    fn frame_defaults_match_better_lyrics_look() {
        let req = frame(Style::Scroll);
        assert_eq!(req.palette, Palette::better_lyrics());
        assert_eq!(req.palette.sung.to_hex(), "#ffffff");
        assert!(req.background);
        assert_eq!(req.font_size, 44.0);
        assert_eq!(req.background_opacity, 0.42);
    }

    #[test]
    fn better_lyrics_animation_sweeps_words_and_animates_line_synced_text() {
        // Line-synced words fade in word by word (no sweep); word-level parts
        // use the Better Lyrics sweep and halo. Assert the glyphs exist for
        // both kinds of timings, and the sweep appears for word-level timings
        // only, for all three styles.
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
    fn every_style_builds_over_the_whole_song() {
        let doc = synced_doc();
        for style in [Style::Karaoke, Style::Scroll, Style::Panel] {
            let mut req = frame(style);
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

    #[test]
    fn required_source_credit_stays_visible() {
        // A document with a credit (Unison, lrc.red, YouLyPlus) keeps its
        // credit even when the generic source label is turned off.
        let doc = synced_doc();
        let mut req = frame(Style::Karaoke);
        req.lyrics = Some(&doc);
        req.show_credit = false;
        assert!(SceneBuilder::credit_visible(&req));
        let mut plain = doc.clone();
        plain.credit = None;
        req.lyrics = Some(&plain);
        assert!(!SceneBuilder::credit_visible(&req));
        req.show_credit = true;
        assert!(SceneBuilder::credit_visible(&req));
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
