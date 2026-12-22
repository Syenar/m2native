//! Bloom, the post-process the shipped video options turn on
//! (`interface/cs/default_options.set`: bloom 0.14; render.dll 0x1004bbb0,
//! `r_bloomScale` 4; docs/render/materials.md). The main pass draws into an
//! off-screen frame; it is scaled to a quarter, blurred horizontally and
//! vertically with the 7-tap kernel of `gauss_blur`, then the frame is
//! copied to the target and the blur blended over it with alpha = amount.
//! Everything stays in gamma space, as on the original.

use bytemuck::{Pod, Zeroable};

/// `r_bloomScale`: the blur works at 1/4 of the viewport.
pub const BLOOM_SCALE: u32 = 4;
/// The video options' bloom amount (default and high presets).
pub const BLOOM_AMOUNT: f32 = 0.14;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostU {
    texel: [f32; 2],
    dir: [f32; 2],
    amount: [f32; 4],
}

/// Targets and pipelines for one frame size and format.
pub struct Bloom {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub amount: f32,
    scene: wgpu::TextureView,
    low: [wgpu::TextureView; 2],
    copy: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    over: wgpu::RenderPipeline,
    /// scene -> low0, low0 -> low1 (H), low1 -> low0 (V), scene -> target, low0 over target.
    binds: [wgpu::BindGroup; 5],
}

impl Bloom {
    pub fn new(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, amount: f32) -> Bloom {
        let tex = |w: u32, h: u32, label: &str| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let (lw, lh) = ((width / BLOOM_SCALE).max(1), (height / BLOOM_SCALE).max(1));
        let scene = tex(width, height, "frame");
        let low = [tex(lw, lh, "bloom 0"), tex(lw, lh, "bloom 1")];
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipe = |fs: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::COLOR })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let copy = pipe("fs_copy", None);
        let blur = pipe("fs_blur", None);
        let over = pipe("fs_bloom", Some(wgpu::BlendState::ALPHA_BLENDING));
        // Linear and clamped, as StretchRect and the blur's sampler.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let low_texel = [1.0 / lw as f32, 1.0 / lh as f32];
        let bind = |src: &wgpu::TextureView, u: PostU| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("post"),
                size: std::mem::size_of::<PostU>() as u64,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: true,
            });
            buf.slice(..).get_mapped_range_mut().expect("mapped at creation").copy_from_slice(bytemuck::bytes_of(&u));
            buf.unmap();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: buf.as_entire_binding() },
                ],
            })
        };
        let plain = PostU { texel: low_texel, dir: [0.0; 2], amount: [amount, 0.0, 0.0, 0.0] };
        let binds = [
            bind(&scene, plain),
            bind(&low[0], PostU { dir: [1.0, 0.0], ..plain }),
            bind(&low[1], PostU { dir: [0.0, 1.0], ..plain }),
            bind(&scene, plain),
            bind(&low[0], plain),
        ];
        Bloom { width, height, format, amount, scene, low, copy, blur, over, binds }
    }

    /// The off-screen frame the main pass draws into.
    pub fn frame(&self) -> &wgpu::TextureView {
        &self.scene
    }

    /// Record the bloom passes, writing the result to `target`.
    pub fn encode(&self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let steps: [(&wgpu::TextureView, &[(&wgpu::RenderPipeline, usize)]); 4] = [
            (&self.low[0], &[(&self.copy, 0)]),
            (&self.low[1], &[(&self.blur, 1)]),
            (&self.low[0], &[(&self.blur, 2)]),
            (target, &[(&self.copy, 3), (&self.over, 4)]),
        ];
        for (dst, draws) in steps {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            for &(pipe, b) in draws {
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, &self.binds[b], &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}
