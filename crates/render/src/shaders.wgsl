// Overlayrics GPU shaders: textured glyphs with sweep highlight, blur and tint,
// plus rounded shapes (panels, cover art, rings, dots).
// All colours are straight RGBA on input; outputs are premultiplied alpha.

struct Screen {
    size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

fn to_clip(pos: vec2<f32>) -> vec4<f32> {
    let x = pos.x / screen.size.x * 2.0 - 1.0;
    let y = 1.0 - pos.y / screen.size.y * 2.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

// ---------------------------------------------------------------------------
// Glyphs
// ---------------------------------------------------------------------------

struct GlyphIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color_a: vec4<f32>,
    @location(3) color_b: vec4<f32>,
    @location(4) sweep: vec2<f32>,
    // x: use_sweep, y: blur_px, z: is_color, w: unused
    @location(5) flags: vec4<f32>,
};

struct GlyphOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_a: vec4<f32>,
    @location(2) color_b: vec4<f32>,
    @location(3) sweep: vec2<f32>,
    @location(4) flags: vec4<f32>,
    @location(5) screen_x: f32,
};

@vertex
fn vs_glyph(input: GlyphIn) -> GlyphOut {
    var out: GlyphOut;
    out.clip = to_clip(input.pos);
    out.uv = input.uv;
    out.color_a = input.color_a;
    out.color_b = input.color_b;
    out.sweep = input.sweep;
    out.flags = input.flags;
    out.screen_x = input.pos.x;
    return out;
}

@group(1) @binding(0) var atlas_tex: texture_2d<f32>;
@group(1) @binding(1) var atlas_samp: sampler;

@fragment
fn fs_glyph(in: GlyphOut) -> @location(0) vec4<f32> {
    var texel: vec4<f32>;
    let blur = in.flags.y;
    if (blur > 0.05) {
        let dims = vec2<f32>(textureDimensions(atlas_tex));
        let st = vec2<f32>(blur / dims.x, blur / dims.y);
        var acc = textureSample(atlas_tex, atlas_samp, in.uv) * 0.28;
        acc += textureSample(atlas_tex, atlas_samp, in.uv + vec2<f32>(st.x, 0.0)) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv - vec2<f32>(st.x, 0.0)) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv + vec2<f32>(0.0, st.y)) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv - vec2<f32>(0.0, st.y)) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv + st * 0.7) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv - st * 0.7) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv + vec2<f32>(st.x, -st.y) * 0.7) * 0.09;
        acc += textureSample(atlas_tex, atlas_samp, in.uv + vec2<f32>(-st.x, st.y) * 0.7) * 0.09;
        texel = min(acc * 1.18, vec4<f32>(1.0));
    } else {
        texel = textureSample(atlas_tex, atlas_samp, in.uv);
    }

    let is_color = in.flags.z > 0.5;
    let sweep_t = select(0.0, smoothstep(in.sweep.x, in.sweep.y, in.screen_x), in.flags.x > 0.5);
    let tint = mix(in.color_a, in.color_b, sweep_t);
    if (is_color) {
        let a = texel.a * select(1.0, tint.a, in.flags.w > 0.5);
        return vec4<f32>(texel.rgb * a, a);
    }
    let a = texel.a * tint.a;
    return vec4<f32>(tint.rgb * a, a);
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
