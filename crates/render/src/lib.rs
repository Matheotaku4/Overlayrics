//! GPU renderer for Overlayrics.
//!
//! `wgpu` draws rounded shapes and instanced glyph quads (shaped and
//! rasterised with `cosmic-text`) into an offscreen RGBA texture, which is
//! read back and presented by the Wayland layer-shell through a `wl_shm`
//! buffer. Keeping the presentation on `wl_shm` avoids any dependency on a
//! Vulkan WSI swapchain and works on every KWin/Wayland setup; all drawing
//! still happens on the GPU.
//!
//! Text effects that cannot live in the glyph shader use extra render passes
//! on two full-size scratch textures:
//!
//! * the word glow renders the lit part of a timed word into a scratch
//!   texture, blurs it with a separable Gaussian (continuous sigma from the
//!   `0.8rem -> 0` radius of the reference) and composites white at 50 %;
//! * the focus blur renders a line into a scratch texture, blurs it with a
//!   separable Gaussian at the line's focus sigma and composites it.
//!
//! Vertex and instance buffers, the uniform buffers and the scratch textures
//! are kept and grown as needed; a frame does not allocate a GPU buffer.

pub mod bl;
pub mod scene;

use std::ops::Range;

use anyhow::{anyhow, Result};
use bytemuck::{Pod, Zeroable};
use overlayrics_core::config::Style;
use overlayrics_core::model::SourceCredit;
use overlayrics_core::palette::Palette;
use overlayrics_core::{LyricsDoc, TrackInfo};

pub use crate::scene::Zone;
use crate::scene::{GlyphEffect, Scene, SceneBuilder};

/// Logical pixels per glyph atlas side.
pub const ATLAS_SIZE: u32 = 2048;

#[derive(Debug, Clone)]
pub struct FrameRequest<'a> {
    /// Physical size of the overlay in pixels.
    pub width: u32,
    pub height: u32,
    /// Output scale factor (logical -> physical).
    pub scale: f32,
    pub style: Style,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub background: bool,
    pub background_opacity: f32,
    pub radius: f32,
    pub outline: bool,
    pub outline_width: f32,
    pub opacity: f32,
    pub show_cover: bool,
    pub show_credit: bool,
    pub show_instrumental: bool,
    pub show_track_info: bool,
    pub instrumental_gap_ms: u64,
    pub palette: Palette,
    pub track: Option<&'a TrackInfo>,
    pub lyrics: Option<&'a LyricsDoc>,
    /// Lyric time in milliseconds (media position + offsets).
    pub time_ms: u64,
    pub track_duration_ms: Option<u64>,
    pub playing: bool,
    pub fetching: bool,
    pub lyrics_error: Option<&'a str>,
    pub no_lyrics: bool,
    pub has_cover: bool,
    pub credit: Option<&'a SourceCredit>,
    pub edit_mode: bool,
    pub paused: bool,
    /// Reduced-motion preference: no line scale, no word wobble or letter
    /// wave, static instrumental dots, no line-scroll differential effects.
    pub reduced_motion: bool,
}

impl<'a> FrameRequest<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(width: u32, height: u32, scale: f32, style: Style, palette: Palette) -> Self {
        Self {
            width,
            height,
            scale,
            style,
            font_family: String::new(),
            font_size: 44.0,
            line_height: 1.25,
            background: true,
            background_opacity: 0.42,
            radius: 22.0,
            outline: true,
            outline_width: 1.5,
            opacity: 0.97,
            show_cover: true,
            show_credit: true,
            show_instrumental: true,
            show_track_info: true,
            instrumental_gap_ms: 6000,
            palette,
            track: None,
            lyrics: None,
            time_ms: 0,
            track_duration_ms: None,
            playing: false,
            fetching: false,
            lyrics_error: None,
            no_lyrics: false,
            has_cover: false,
            credit: None,
            edit_mode: false,
            paused: false,
            reduced_motion: false,
        }
    }
}

/// Paramètres de la couche Braccato pour une requête et sa zone : taille de
/// police `font_size × échelle`, racine CSS `10 × échelle`, disposition `Stage`
/// pour le style Karaoké et `Scroll` sinon, silences instrumentaux quand
/// `show_instrumental` est actif, interligne et contour des glyphes.
pub fn layer_spec(req: &FrameRequest<'_>, zone: Zone) -> bl::LayerSpec {
    let s = req.scale.max(0.5);
    bl::LayerSpec {
        size: (zone.w, zone.h),
        font_px: req.font_size * s,
        root: 10.0 * s,
        stage: req.style == Style::Karaoke,
        reduced_motion: req.reduced_motion,
        instrumental: req.show_instrumental,
        gap_ms: req.instrumental_gap_ms,
        duration_ms: req
            .track_duration_ms
            .or_else(|| req.lyrics.and_then(|d| d.duration_ms)),
        line_height: req.line_height,
        outline: crate::scene::outline_style(req)
            .map(|(color, width_px)| bl::OutlineStyle { color, width_px }),
    }
}

/// Compose la couche de paroles Braccato sur une image Overlayrics.
pub fn compose_lyrics(
    frame: &mut [u8],
    req: &FrameRequest<'_>,
    zone: Zone,
    layer: &bl::Layer,
) -> Result<(), String> {
    let size = (req.width.max(1), req.height.max(1));
    if layer.width != zone.w || layer.height != zone.h {
        return Err("la couche ne correspond pas à la zone des paroles".into());
    }
    bl::compose(frame, size, &zone, layer, req.opacity.clamp(0.05, 1.0))
}

/// One instanced glyph quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct GlyphInstance {
    rect: [f32; 4],
    uv_rect: [f32; 4],
    color_plain: [f32; 4],
    color_sweep: [f32; 4],
    sweep: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ShapeVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    params: [f32; 4],
    local: [f32; 2],
    half: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct FxParams {
    texel: [f32; 2],
    sigma: f32,
    _pad: f32,
}

/// GPU buffer that keeps its allocation between frames and grows when a
/// frame needs more room.
struct GrowBuffer {
    label: &'static str,
    usage: wgpu::BufferUsages,
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
}

impl GrowBuffer {
    fn new(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            label,
            usage,
            buffer: None,
            capacity: 0,
        }
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let needed = (bytes.len() as u64).next_multiple_of(16);
        if self.capacity < needed {
            let size = (self.capacity * 2).max(needed).max(4096);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size,
                usage: self.usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity = size;
        }
        if let Some(buffer) = &self.buffer {
            queue.write_buffer(buffer, 0, bytes);
        }
    }

    fn buffer(&self) -> Option<&wgpu::Buffer> {
        self.buffer.as_ref()
    }
}

/// Uniform slots for the blur passes, bound with a dynamic offset.
struct FxSlots {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    stride: u64,
    capacity: usize,
}

impl FxSlots {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let stride = device
            .limits()
            .min_uniform_buffer_offset_alignment
            .max(std::mem::size_of::<FxParams>() as u32) as u64;
        let capacity = 32;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fx params"),
            size: stride * capacity as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = Self::bind_group(device, layout, &buffer);
        Self {
            buffer,
            bind_group,
            stride,
            capacity,
        }
    }

    fn bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fx params bind group"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<FxParams>() as u64),
                }),
            }],
        })
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        params: &[[f32; 4]],
    ) {
        if params.is_empty() {
            return;
        }
        if params.len() > self.capacity {
            let capacity = params.len().next_power_of_two();
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fx params"),
                size: self.stride * capacity as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind_group = Self::bind_group(device, layout, &self.buffer);
            self.capacity = capacity;
        }
        let mut bytes = vec![0u8; (self.stride as usize) * params.len()];
        for (i, p) in params.iter().enumerate() {
            let start = i * self.stride as usize;
            bytes[start..start + 16].copy_from_slice(bytemuck::bytes_of(&FxParams {
                texel: [p[0], p[1]],
                sigma: p[2],
                _pad: 0.0,
            }));
        }
        queue.write_buffer(&self.buffer, 0, &bytes);
    }
}

struct RenderTarget {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_bytes_per_row: u32,
    fx_a: wgpu::TextureView,
    fx_b: wgpu::TextureView,
    _fx_a_texture: wgpu::Texture,
    _fx_b_texture: wgpu::Texture,
    fx_a_bg: wgpu::BindGroup,
    fx_b_bg: wgpu::BindGroup,
}

struct CoverTexture {
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Offscreen GPU renderer. Create it once, keep it on the UI thread.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    glyph_pipeline: wgpu::RenderPipeline,
    shape_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    fx_uniform_layout: wgpu::BindGroupLayout,
    fx_slots: FxSlots,
    atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    fx_sampler: wgpu::Sampler,
    white_bind_group: wgpu::BindGroup,
    cover: Option<CoverTexture>,
    target: Option<RenderTarget>,
    shape_buffer: GrowBuffer,
    glyph_buffer: GrowBuffer,
    shape_staging: Vec<ShapeVertex>,
    glyph_staging: Vec<GlyphInstance>,
    fx_params: Vec<[f32; 4]>,
    builder: SceneBuilder,
    frames: u64,
}

impl Renderer {
    /// Create the renderer. Fails cleanly when no GPU adapter is available.
    pub fn new() -> Result<Self> {
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(instance_desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            }))
        })
        .map_err(|e| anyhow!("aucun adaptateur graphique disponible ({e})"))?;
        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("overlayrics"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            default_queue: Default::default(),
            experimental_features: Default::default(),
            memory_hints: Default::default(),
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| anyhow!("création du périphérique GPU impossible ({e})"))?;
        tracing::info!("GPU : {adapter_name}");
        Self::with_device(device, queue, adapter_name)
    }

    /// Build pipelines on an existing device (also used by tests when a device is injected).
    fn with_device(device: wgpu::Device, queue: wgpu::Queue, adapter_name: String) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlayrics shaders"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let screen_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen bind group"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buffer.as_entire_binding(),
            }],
        });

        let fx_uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fx uniform layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(
                        std::mem::size_of::<FxParams>() as u64
                    ),
                },
                count: None,
            }],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let glyph_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glyph pipeline layout"),
                bind_group_layouts: &[Some(&screen_layout), Some(&texture_layout)],
                immediate_size: 0,
            });
        let shape_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shape pipeline layout"),
                bind_group_layouts: &[Some(&screen_layout), Some(&texture_layout)],
                immediate_size: 0,
            });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur pipeline layout"),
            bind_group_layouts: &[Some(&fx_uniform_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let premul_blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let alpha_target = Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: premul_blend,
            write_mask: wgpu::ColorWrites::ALL,
        });
        // Effect layers are blended onto the target with premultiplied alpha;
        // the blur passes replace the layer contents.
        let replace_target = Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        });

        let glyph_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 48,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 64,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 80,
                shader_location: 5,
            },
        ];
        let glyph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glyph pipeline"),
            layout: Some(&glyph_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_glyph"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &glyph_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_glyph"),
                compilation_options: Default::default(),
                targets: std::slice::from_ref(&alpha_target),
            }),
            multiview_mask: None,
            cache: None,
        });

        let shape_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 48,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 56,
                shader_location: 5,
            },
        ];
        let shape_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shape pipeline"),
            layout: Some(&shape_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shape"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ShapeVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &shape_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shape"),
                compilation_options: Default::default(),
                targets: std::slice::from_ref(&alpha_target),
            }),
            multiview_mask: None,
            cache: None,
        });

        let fullscreen_pipeline =
            |label: &str, entry: &str, target: Option<wgpu::ColorTargetState>| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&blur_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_fullscreen"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[target],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let blur_pipeline = fullscreen_pipeline("blur pipeline", "fs_blur", replace_target);
        let fx_composite_pipeline = |label: &str, entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&blur_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: std::slice::from_ref(&alpha_target),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let composite_pipeline = fx_composite_pipeline("focus composite pipeline", "fs_composite");
        let glow_pipeline = fx_composite_pipeline("glow composite pipeline", "fs_glow");

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let fx_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fx linear clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let fx_slots = FxSlots::new(&device, &fx_uniform_layout);

        let (atlas_texture, atlas_view, atlas_bind_group) =
            make_atlas(&device, &texture_layout, &sampler);
        let (white_bind_group, _white_texture) =
            make_white(&device, &queue, &texture_layout, &sampler);

        Ok(Self {
            device,
            queue,
            adapter_name,
            screen_buffer,
            screen_bind_group,
            glyph_pipeline,
            shape_pipeline,
            blur_pipeline,
            composite_pipeline,
            glow_pipeline,
            fx_uniform_layout,
            fx_slots,
            atlas_texture,
            atlas_view,
            atlas_bind_group,
            texture_layout,
            sampler,
            fx_sampler,
            white_bind_group,
            cover: None,
            target: None,
            shape_buffer: GrowBuffer::new("shape vertices", wgpu::BufferUsages::VERTEX),
            glyph_buffer: GrowBuffer::new("glyph instances", wgpu::BufferUsages::VERTEX),
            shape_staging: Vec::new(),
            glyph_staging: Vec::new(),
            fx_params: Vec::new(),
            builder: SceneBuilder::new(ATLAS_SIZE),
            frames: 0,
        })
    }

    /// Name and backend of the GPU adapter in use.
    pub fn gpu_name(&self) -> &str {
        &self.adapter_name
    }

    /// Number of rendered frames since creation.
    pub fn frame_count(&self) -> u64 {
        self.frames
    }

    /// Set or clear the cover texture used by the side panel.
    pub fn set_cover(&mut self, image: Option<&image::RgbaImage>) {
        match image {
            Some(img) if img.width() > 0 && img.height() > 0 => {
                let (w, h) = img.dimensions();
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("cover"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    img.as_raw(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 4),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("cover bind group"),
                    layout: &self.texture_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                });
                self.cover = Some(CoverTexture {
                    _texture: texture,
                    bind_group,
                });
            }
            _ => self.cover = None,
        }
    }

    fn ensure_target(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if let Some(t) = &self.target {
            if t.width == width && t.height == height {
                return;
            }
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("overlay target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let (fx_a, fx_b, fx_a_tex, fx_b_tex, fx_a_bg, fx_b_bg) = self.make_fx_layers(width, height);
        self.target = Some(RenderTarget {
            width,
            height,
            texture,
            view,
            readback,
            padded_bytes_per_row: padded,
            fx_a,
            fx_b,
            _fx_a_texture: fx_a_tex,
            _fx_b_texture: fx_b_tex,
            fx_a_bg,
            fx_b_bg,
        });
    }

    #[allow(clippy::type_complexity)]
    fn make_fx_layers(
        &self,
        width: u32,
        height: u32,
    ) -> (
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::Texture,
        wgpu::Texture,
        wgpu::BindGroup,
        wgpu::BindGroup,
    ) {
        let make = |label: &str| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.fx_sampler),
                    },
                ],
            });
            (texture, view, bind_group)
        };
        let (a_tex, a_view, a_bg) = make("fx layer A");
        let (b_tex, b_view, b_bg) = make("fx layer B");
        (a_view, b_view, a_tex, b_tex, a_bg, b_bg)
    }

    fn reset_atlas(&mut self) {
        let (tex, view, bg) = make_atlas(&self.device, &self.texture_layout, &self.sampler);
        self.atlas_texture = tex;
        self.atlas_view = view;
        self.atlas_bind_group = bg;
    }

    /// Build and draw one frame. Returns premultiplied RGBA pixels, row-major,
    /// Zone (pixels physiques) où le moteur Braccato dessine les paroles de
    /// cette requête ; `None` quand Overlayrics dessine lui-même l'état vide
    /// ou instrumental.
    pub fn lyrics_zone(&mut self, req: &FrameRequest<'_>) -> Option<Zone> {
        let width = req.width.max(1);
        let height = req.height.max(1);
        self.builder.lyrics_zone(req, width, height)
    }

    /// top-left origin, `width * height * 4` bytes.
    pub fn render(&mut self, req: &FrameRequest<'_>) -> Result<Vec<u8>> {
        let width = req.width.max(1);
        let height = req.height.max(1);
        self.ensure_target(width, height);
        let scene = self.builder.build(req, width, height)?;
        if scene.atlas_reset {
            self.reset_atlas();
        }
        for up in &scene.glyph_uploads {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: up.x,
                        y: up.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &up.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(up.w * 4),
                    rows_per_image: Some(up.h),
                },
                wgpu::Extent3d {
                    width: up.w,
                    height: up.h,
                    depth_or_array_layers: 1,
                },
            );
        }

        self.queue.write_buffer(
            &self.screen_buffer,
            0,
            bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]),
        );

        scene.expand_shapes(&mut self.shape_staging);
        scene.expand_glyphs(&mut self.glyph_staging);
        self.shape_buffer.upload(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&self.shape_staging),
        );
        self.glyph_buffer.upload(
            &self.device,
            &self.queue,
            bytemuck::cast_slice(&self.glyph_staging),
        );

        // Two blur passes (horizontal, vertical) per blurred or glowing batch.
        self.fx_params.clear();
        for batch in &scene.batches {
            match batch.effect {
                GlyphEffect::Direct => {}
                GlyphEffect::FocusBlur { sigma_px } | GlyphEffect::Glow { sigma_px } => {
                    let sigma = sigma_px.max(0.05);
                    self.fx_params.push([1.0 / width as f32, 0.0, sigma, 0.0]);
                    self.fx_params.push([0.0, 1.0 / height as f32, sigma, 0.0]);
                }
            }
        }
        self.fx_slots.upload(
            &self.device,
            &self.queue,
            &self.fx_uniform_layout,
            &self.fx_params,
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlayrics frame"),
            });
        {
            let target = self.target.as_ref().expect("target created above");
            // First pass: clear the target and draw every rounded shape.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shapes pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(buf) = self.shape_buffer.buffer() {
                if !self.shape_staging.is_empty() {
                    pass.set_pipeline(&self.shape_pipeline);
                    pass.set_bind_group(0, &self.screen_bind_group, &[]);
                    let cover_bg = self
                        .cover
                        .as_ref()
                        .map(|c| &c.bind_group)
                        .unwrap_or(&self.white_bind_group);
                    pass.set_bind_group(1, cover_bg, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..self.shape_staging.len() as u32, 0..1);
                }
            }
        }

        let glyph_count = self.glyph_staging.len() as u32;
        let slot_stride = self.fx_slots.stride;
        let mut fx_slot = 0usize;
        for batch in &scene.batches {
            if batch.start >= batch.end || batch.end > glyph_count {
                continue;
            }
            let target = self.target.as_ref().expect("target created above");
            match batch.effect {
                GlyphEffect::Direct => {
                    draw_glyphs_pass(
                        &mut encoder,
                        &target.view,
                        false,
                        &self.glyph_pipeline,
                        &self.screen_bind_group,
                        &self.atlas_bind_group,
                        self.glyph_buffer.buffer().expect("glyph buffer uploaded"),
                        batch.start..batch.end,
                    );
                }
                GlyphEffect::FocusBlur { .. } | GlyphEffect::Glow { .. } => {
                    // Render the batch into layer A (transparent background).
                    draw_glyphs_pass(
                        &mut encoder,
                        &target.fx_a,
                        true,
                        &self.glyph_pipeline,
                        &self.screen_bind_group,
                        &self.atlas_bind_group,
                        self.glyph_buffer.buffer().expect("glyph buffer uploaded"),
                        batch.start..batch.end,
                    );
                    // Horizontal blur: A -> B.
                    blur_pass(
                        &mut encoder,
                        &target.fx_b,
                        &self.blur_pipeline,
                        &self.fx_slots.bind_group,
                        (fx_slot as u32) * (slot_stride as u32),
                        &target.fx_a_bg,
                    );
                    fx_slot += 1;
                    // Vertical blur: B -> A.
                    blur_pass(
                        &mut encoder,
                        &target.fx_a,
                        &self.blur_pipeline,
                        &self.fx_slots.bind_group,
                        (fx_slot as u32) * (slot_stride as u32),
                        &target.fx_b_bg,
                    );
                    fx_slot += 1;
                    // Composite the blurred layer onto the target.
                    let pipeline = match batch.effect {
                        GlyphEffect::Glow { .. } => &self.glow_pipeline,
                        _ => &self.composite_pipeline,
                    };
                    composite_pass(
                        &mut encoder,
                        &target.view,
                        pipeline,
                        &self.fx_slots.bind_group,
                        &target.fx_a_bg,
                    );
                }
            }
        }
        {
            let target = self.target.as_ref().expect("target created above");
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &target.readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(target.padded_bytes_per_row),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.queue.submit(Some(encoder.finish()));

        let pixels = {
            let target = self.target.as_ref().expect("target created above");
            let slice = target.readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            match rx.recv() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Err(anyhow!("lecture du tampon GPU impossible ({e})")),
                Err(e) => return Err(anyhow!("synchronisation GPU perdue ({e})")),
            }
            let view = slice
                .get_mapped_range()
                .map_err(|e| anyhow!("tampon GPU non mappé ({e})"))?;
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            let row_bytes = (width * 4) as usize;
            for row in 0..height as usize {
                let start = row * target.padded_bytes_per_row as usize;
                out.extend_from_slice(&view[start..start + row_bytes]);
            }
            drop(view);
            target.readback.unmap();
            out
        };
        self.frames += 1;
        Ok(pixels)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyphs_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    clear: bool,
    pipeline: &wgpu::RenderPipeline,
    screen_bg: &wgpu::BindGroup,
    atlas_bg: &wgpu::BindGroup,
    glyph_buffer: &wgpu::Buffer,
    instances: Range<u32>,
) {
    let load = if clear {
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
    } else {
        wgpu::LoadOp::Load
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glyph pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, screen_bg, &[]);
    pass.set_bind_group(1, atlas_bg, &[]);
    pass.set_vertex_buffer(0, glyph_buffer.slice(..));
    pass.draw(0..6, instances);
}

fn blur_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    fx_uniform_bg: &wgpu::BindGroup,
    dynamic_offset: u32,
    src_bg: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("blur pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, fx_uniform_bg, &[dynamic_offset]);
    pass.set_bind_group(1, src_bg, &[]);
    pass.draw(0..3, 0..1);
}

fn composite_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    fx_uniform_bg: &wgpu::BindGroup,
    src_bg: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("fx composite pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, fx_uniform_bg, &[0]);
    pass.set_bind_group(1, src_bg, &[]);
    pass.draw(0..3, 0..1);
}

fn make_atlas(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glyph atlas"),
        size: wgpu::Extent3d {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("atlas bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (texture, view, bind_group)
}

fn make_white(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> (wgpu::BindGroup, wgpu::Texture) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("white"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &[255u8, 255, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("white bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (bind_group, texture)
}

impl Scene {
    /// Expand shapes into triangle-list vertices (two triangles per shape).
    pub(crate) fn expand_shapes(&self, out: &mut Vec<ShapeVertex>) {
        out.clear();
        out.reserve(self.shapes.len() * 6);
        for s in &self.shapes {
            let hw = s.w * 0.5;
            let hh = s.h * 0.5;
            let params = [s.radius, s.border, s.mode as f32, 0.0];
            let v = |px: f32, py: f32, u: f32, v: f32, lx: f32, ly: f32| ShapeVertex {
                pos: [px, py],
                uv: [u, v],
                color: s.color,
                params,
                local: [lx, ly],
                half: [hw, hh],
            };
            let lt = v(s.x, s.y, 0.0, 0.0, -hw, -hh);
            let rt = v(s.x + s.w, s.y, 1.0, 0.0, hw, -hh);
            let lb = v(s.x, s.y + s.h, 0.0, 1.0, -hw, hh);
            let rb = v(s.x + s.w, s.y + s.h, 1.0, 1.0, hw, hh);
            out.extend_from_slice(&[lt, rt, lb, lb, rt, rb]);
        }
    }

    /// Convert glyph draws into GPU instances.
    pub(crate) fn expand_glyphs(&self, out: &mut Vec<GlyphInstance>) {
        out.clear();
        out.reserve(self.glyphs.len());
        for g in &self.glyphs {
            out.push(GlyphInstance {
                rect: [g.x, g.y, g.w, g.h],
                uv_rect: g.uv,
                color_plain: g.color_a,
                color_sweep: g.color_b,
                sweep: [g.sweep[0], g.sweep[1], g.word[0], g.word[1]],
                flags: [
                    if g.use_sweep { 1.0 } else { 0.0 },
                    if g.rtl { 1.0 } else { 0.0 },
                    if g.is_color { 1.0 } else { 0.0 },
                    if g.mask { 1.0 } else { 0.0 },
                ],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overlayrics_core::model::{LyricLine, LyricsDoc, SyncLevel};

    #[test]
    fn layer_spec_follows_style_scale_and_instrumental_settings() {
        let doc = LyricsDoc {
            sync: SyncLevel::Line,
            lines: vec![LyricLine {
                start_ms: 0,
                end_ms: 1000,
                agent: None,
                singer: None,
                kind: Default::default(),
                words: Vec::new(),
                background: Vec::new(),
                text: "a".into(),
                bg_text: String::new(),
            }],
            duration_ms: Some(180_000),
            ..LyricsDoc::default()
        };
        let zone = Zone {
            x: 26,
            y: 26,
            w: 708,
            h: 370,
        };
        let mut req = FrameRequest::new(760, 440, 2.0, Style::Scroll, Palette::better_lyrics());
        req.lyrics = Some(&doc);
        req.instrumental_gap_ms = 7000;
        let s = layer_spec(&req, zone);
        assert_eq!((s.size, s.font_px, s.root), ((708, 370), 88.0, 20.0));
        assert!(!s.stage);
        assert!(s.instrumental, "show_instrumental est actif par défaut");
        assert_eq!(s.gap_ms, 7000);
        assert_eq!(s.duration_ms, Some(180_000));

        // Interligne et contour sont transmis au moteur Braccato.
        assert_eq!(s.line_height, 1.25);
        let outline = s.outline.expect("contour actif par défaut");
        assert_eq!(
            outline.color,
            overlayrics_core::color::Rgba::opaque(0, 0, 0)
        );
        assert_eq!(outline.width_px, 1.5 * 2.0 * 1.25);
        req.line_height = 1.9;
        req.outline_width = 3.0;
        let styled = layer_spec(&req, zone);
        assert_eq!(styled.line_height, 1.9);
        assert_eq!(styled.outline.unwrap().width_px, 3.0 * 2.0 * 1.25);
        req.outline = false;
        assert!(layer_spec(&req, zone).outline.is_none());
        req.outline = true;
        req.outline_width = 0.0;
        assert!(
            layer_spec(&req, zone).outline.is_none(),
            "épaisseur nulle : pas de contour"
        );

        // Le style ne change pas la taille de police ; Karaoké passe en Stage.
        req.style = Style::Karaoke;
        assert!(layer_spec(&req, zone).stage);
        req.style = Style::Panel;
        let panel = layer_spec(&req, zone);
        assert!(!panel.stage);
        assert_eq!(panel.font_px, 88.0);

        // Durée explicite du lecteur prioritaire, silences désactivés.
        req.show_instrumental = false;
        req.track_duration_ms = Some(200_000);
        let off = layer_spec(&req, zone);
        assert!(!off.instrumental);
        assert_eq!(off.duration_ms, Some(200_000));
    }
}
