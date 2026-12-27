//! GPU renderer for Overlayrics.
//!
//! `wgpu` draws rounded shapes and glyphs (shaped and rasterised with
//! `cosmic-text`) into an offscreen RGBA texture, which is read back and
//! presented by the Wayland layer-shell through a `wl_shm` buffer. Keeping the
//! presentation on `wl_shm` avoids any dependency on a Vulkan WSI swapchain and
//! works on every KWin/Wayland setup; all drawing still happens on the GPU.

pub mod scene;

use anyhow::{anyhow, Result};
use bytemuck::{Pod, Zeroable};
use overlayrics_core::config::{AnimationStyle, Style};
use overlayrics_core::model::SourceCredit;
use overlayrics_core::palette::Palette;
use overlayrics_core::{LyricsDoc, TrackInfo};

use crate::scene::{Scene, SceneBuilder};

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
    /// Animation engine (Better Lyrics by default, Apple Music optional).
    pub animation: AnimationStyle,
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
}

impl<'a> FrameRequest<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(width: u32, height: u32, scale: f32, style: Style, palette: Palette) -> Self {
        Self {
            width,
            height,
            scale,
            style,
            animation: AnimationStyle::BetterLyrics,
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
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GlyphVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color_a: [f32; 4],
    color_b: [f32; 4],
    sweep: [f32; 2],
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

struct RenderTarget {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_bytes_per_row: u32,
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
    atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white_bind_group: wgpu::BindGroup,
    cover: Option<CoverTexture>,
    target: Option<RenderTarget>,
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

        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let color_target = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let glyph_attrs = [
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
                format: wgpu::VertexFormat::Float32x4,
                offset: 56,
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
                    array_stride: std::mem::size_of::<GlyphVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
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
                targets: &color_target,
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
                targets: &color_target,
            }),
            multiview_mask: None,
            cache: None,
        });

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
            atlas_texture,
            atlas_view,
            atlas_bind_group,
            texture_layout,
            sampler,
            white_bind_group,
            cover: None,
            target: None,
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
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
        self.target = Some(RenderTarget {
            width,
            height,
            texture,
            view,
            readback,
            padded_bytes_per_row: padded,
        });
    }

    fn reset_atlas(&mut self) {
        let (tex, view, bg) = make_atlas(&self.device, &self.texture_layout, &self.sampler);
        self.atlas_texture = tex;
        self.atlas_view = view;
        self.atlas_bind_group = bg;
    }

    /// Build and draw one frame. Returns premultiplied RGBA pixels, row-major,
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

        let shape_vertices = scene.shape_vertices();
        let glyph_vertices = scene.glyph_vertices();

        let shape_buffer = if shape_vertices.is_empty() {
            None
        } else {
            Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shape vertices"),
                size: (shape_vertices.len() * std::mem::size_of::<ShapeVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }))
        };
        if let Some(buf) = &shape_buffer {
            self.queue
                .write_buffer(buf, 0, bytemuck::cast_slice(&shape_vertices));
        }
        let glyph_buffer = if glyph_vertices.is_empty() {
            None
        } else {
            Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glyph vertices"),
                size: (glyph_vertices.len() * std::mem::size_of::<GlyphVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }))
        };
        if let Some(buf) = &glyph_buffer {
            self.queue
                .write_buffer(buf, 0, bytemuck::cast_slice(&glyph_vertices));
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlayrics frame"),
            });
        {
            let target = self.target.as_ref().expect("target created above");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlayrics pass"),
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
            if let Some(buf) = &shape_buffer {
                pass.set_pipeline(&self.shape_pipeline);
                pass.set_bind_group(0, &self.screen_bind_group, &[]);
                let cover_bg = self
                    .cover
                    .as_ref()
                    .map(|c| &c.bind_group)
                    .unwrap_or(&self.white_bind_group);
                pass.set_bind_group(1, cover_bg, &[]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..(shape_vertices.len() as u32), 0..1);
            }
            if let Some(buf) = &glyph_buffer {
                pass.set_pipeline(&self.glyph_pipeline);
                pass.set_bind_group(0, &self.screen_bind_group, &[]);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..(glyph_vertices.len() as u32), 0..1);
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
    pub(crate) fn shape_vertices(&self) -> Vec<ShapeVertex> {
        let mut out = Vec::with_capacity(self.shapes.len() * 6);
        for s in &self.shapes {
            let hw = s.w * 0.5;
            let hh = s.h * 0.5;
            let cx = s.x + hw;
            let cy = s.y + hh;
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
            let _ = (cx, cy);
        }
        out
    }

    /// Expand glyph quads into triangle-list vertices.
    pub(crate) fn glyph_vertices(&self) -> Vec<GlyphVertex> {
        let mut out = Vec::with_capacity(self.glyphs.len() * 6);
        for g in &self.glyphs {
            let u0 = g.uv[0];
            let v0 = g.uv[1];
            let u1 = g.uv[2];
            let v1 = g.uv[3];
            let flags = [
                if g.use_sweep { 1.0 } else { 0.0 },
                g.blur,
                if g.is_color { 1.0 } else { 0.0 },
                0.0,
            ];
            let v = |x: f32, y: f32, u: f32, vv: f32| GlyphVertex {
                pos: [x, y],
                uv: [u, vv],
                color_a: g.color_a,
                color_b: g.color_b,
                sweep: g.sweep,
                flags,
            };
            let lt = v(g.x, g.y, u0, v0);
            let rt = v(g.x + g.w, g.y, u1, v0);
            let lb = v(g.x, g.y + g.h, u0, v1);
            let rb = v(g.x + g.w, g.y + g.h, u1, v1);
            out.extend_from_slice(&[lt, rt, lb, lb, rt, rb]);
        }
        out
    }
}
