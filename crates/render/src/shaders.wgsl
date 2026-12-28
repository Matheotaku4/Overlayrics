// Overlayrics GPU shaders.
//
// * Glyphs are drawn as instanced quads. The sweep highlight is a soft mask
//   evaluated in word-local coordinates: the lit amount is
//   `clamp(1 - (x - e0) / (e1 - e0), 0, 1)` where `x` is the fragment position
//   in word widths and `(e0, e1)` are the two stops of the Better Lyrics
//   `linear-gradient` mask (feather `0.1`). RTL words mirror `x`.
// * Focus blur and word glow are done by separate render passes (separable
//   Gaussian blur and full-screen composites), not inside the glyph shader.
// * Shapes are rounded boxes (panels, cover art, dots, rings).
//
// All colours are straight RGBA on input; outputs are premultiplied alpha.

struct Screen {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

fn to_clip(pos: vec2<f32>) -> vec4<f32> {
    let x = pos.x / screen.size.x * 2.0 - 1.0;
    let y = 1.0 - pos.y / screen.size.y * 2.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

// ---------------------------------------------------------------------------
// Glyphs (instanced)
// ---------------------------------------------------------------------------

struct GlyphIn {
    // x, y, width, height in physical pixels.
    @location(0) rect: vec4<f32>,
    // u0, v0, u1, v1 in the glyph atlas.
    @location(1) uv_rect: vec4<f32>,
    // Colour of a plain glyph (no sweep).
    @location(2) color_plain: vec4<f32>,
    // Colour of the sung overlay (sweep glyphs, fade-in overlays, glow source).
    @location(3) color_sweep: vec4<f32>,
    // Sweep stops e0, e1 (word widths) and the glyph span
    // (offset in word widths, width in word widths).
    @location(4) sweep: vec4<f32>,
    // x: use_sweep, y: rtl, z: is_color, w: mask (glow source coverage)
    @location(5) flags: vec4<f32>,
};

struct GlyphOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_plain: vec4<f32>,
    @location(2) color_sweep: vec4<f32>,
    @location(3) sweep: vec2<f32>,
    @location(4) word_x: f32,
    @location(5) flags: vec4<f32>,
};

@vertex
fn vs_glyph(input: GlyphIn, @builtin(vertex_index) vi: u32) -> GlyphOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let pos = input.rect.xy + c * input.rect.zw;
    var out: GlyphOut;
    out.clip = to_clip(pos);
    out.uv = mix(input.uv_rect.xy, input.uv_rect.zw, c);
    out.color_plain = input.color_plain;
    out.color_sweep = input.color_sweep;
    out.sweep = input.sweep.xy;
    var wx = input.sweep.z + c.x * input.sweep.w;
    if (input.flags.y > 0.5) {
        wx = 1.0 - wx;
    }
    out.word_x = wx;
    out.flags = input.flags;
    return out;
}

@group(1) @binding(0) var atlas_tex: texture_2d<f32>;
@group(1) @binding(1) var atlas_samp: sampler;

@fragment
fn fs_glyph(in: GlyphOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_samp, in.uv);
    let use_sweep = in.flags.x > 0.5;
    let is_color = in.flags.z > 0.5;
    let is_mask = in.flags.w > 0.5;

    var lit = 0.0;
    if (use_sweep) {
        let span = max(in.sweep.y - in.sweep.x, 0.0001);
        lit = clamp(1.0 - (in.word_x - in.sweep.x) / span, 0.0, 1.0);
    }

    if (is_mask) {
        // Glow source: white coverage of the lit part of the overlay.
        let cover = select(1.0, lit, use_sweep);
        let a = texel.a * in.color_sweep.a * cover;
        return vec4<f32>(a, a, a, a);
    }
    if (is_color) {
        let a = texel.a * select(in.color_plain.a, in.color_sweep.a * lit, use_sweep);
        return vec4<f32>(texel.rgb * a, a);
    }
    if (use_sweep) {
        // Highlight overlay: sung colour, alpha masked by the sweep.
        let a = texel.a * in.color_sweep.a * lit;
        return vec4<f32>(in.color_sweep.rgb * a, a);
    }
    let a = texel.a * in.color_plain.a;
    return vec4<f32>(in.color_plain.rgb * a, a);
}

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

struct ShapeIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    // x: radius, y: border, z: mode (0 solid, 1 texture, 2 ring), w: unused
    @location(3) params: vec4<f32>,
    @location(4) local: vec2<f32>,
    @location(5) half: vec2<f32>,
};

struct ShapeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) params: vec4<f32>,
    @location(3) local: vec2<f32>,
    @location(4) half: vec2<f32>,
};

@vertex
fn vs_shape(input: ShapeIn) -> ShapeOut {
    var out: ShapeOut;
    out.clip = to_clip(input.pos);
    out.uv = input.uv;
    out.color = input.color;
    out.params = input.params;
    out.local = input.local;
    out.half = input.half;
    return out;
}

@group(1) @binding(0) var shape_tex: texture_2d<f32>;
@group(1) @binding(1) var shape_samp: sampler;

fn sd_round_box(p: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let r = min(radius, min(half.x, half.y));
    let q = abs(p) - (half - vec2<f32>(r, r));
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_shape(in: ShapeOut) -> @location(0) vec4<f32> {
    let d = sd_round_box(in.local, in.half, in.params.x);
    let inside = clamp(-d + 0.5, 0.0, 1.0);
    let mode = in.params.z;
    var color = in.color;
    if (mode > 0.5 && mode < 1.5) {
        let tex = textureSample(shape_tex, shape_samp, in.uv);
        color = vec4<f32>(tex.rgb * in.color.rgb, tex.a * in.color.a);
    }
    var a: f32;
    if (mode > 1.5) {
        // Ring of `border` pixels inside the rounded box.
        let ring_inner = clamp(in.params.y + d + 0.5, 0.0, 1.0);
        a = color.a * inside * ring_inner;
    } else {
        a = color.a * inside;
    }
    return vec4<f32>(color.rgb * a, a);
}

// ---------------------------------------------------------------------------
// Full-screen effects: focus blur, glow blur and composites
// ---------------------------------------------------------------------------

struct FxParams {
    // Direction step in UV units for one pixel along the blur axis.
    texel: vec2<f32>,
    sigma: f32,
    _pad: f32,
};

@group(0) @binding(0) var<uniform> blur_params: FxParams;
@group(1) @binding(0) var fx_tex: texture_2d<f32>;
@group(1) @binding(1) var fx_samp: sampler;

struct FsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> FsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vi];
    var out: FsOut;
    out.clip = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

// One direction of a separable Gaussian blur. `sigma` is in pixels and the
// kernel is sampled at integer pixel offsets, so the result is the same for
// any blur radius (continuous sigma).
@fragment
fn fs_blur(in: FsOut) -> @location(0) vec4<f32> {
    let sigma = max(blur_params.sigma, 0.05);
    let radius = min(32, i32(ceil(3.0 * sigma)));
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var i = -radius; i <= radius; i = i + 1) {
        let fi = f32(i);
        let w = exp(-0.5 * fi * fi / (sigma * sigma));
        acc = acc + textureSample(fx_tex, fx_samp, in.uv + blur_params.texel * fi) * w;
        wsum = wsum + w;
    }
    return acc / max(wsum, 0.0001);
}

// Draw a blurred focus layer as-is (colours already carry their alpha).
@fragment
fn fs_composite(in: FsOut) -> @location(0) vec4<f32> {
    return textureSample(fx_tex, fx_samp, in.uv);
}

// Draw a blurred glow layer: white at 50 % alpha
// (`--blyrics-glow-color: rgb(255 255 255 / 0.5)`).
@fragment
fn fs_glow(in: FsOut) -> @location(0) vec4<f32> {
    let a = textureSample(fx_tex, fx_samp, in.uv).a * 0.5;
    return vec4<f32>(a, a, a, a);
}
