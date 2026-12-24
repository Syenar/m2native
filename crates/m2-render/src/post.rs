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

/// `r_glowScale`: the glow blur works at 1/8 of the viewport [unconfirmed].
pub const GLOW_SCALE: u32 = 8;
/// The video options' glow amount (default_options.set: 0.5; PS c1 of the
/// add, render.dll 0x100a654c).
pub const GLOW_AMOUNT: f32 = 0.5;

/// The glow post-process (render.dll 0x1004c4f0 draws, 0x1004c140 passes):
/// the `luminosity_glow` draws go again into a target cleared to black,
/// which is scaled down with glow.hlsl's DownscalePS (max of five taps),
/// thickened (ThickenPS, max over 4x4), blurred horizontally and
/// vertically (gauss_blur) and added ONE/ONE times the glow amount.
pub struct Glow {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub amount: f32,
    scene: wgpu::TextureView,
    low: [wgpu::TextureView; 2],
    down: wgpu::RenderPipeline,
    thicken: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    add: wgpu::RenderPipeline,
    /// scene -> low0 (down), low0 -> low1 (thicken), low1 -> low0 (H),
    /// low0 -> low1 (V), low1 added to the target.
    binds: [wgpu::BindGroup; 5],
}

impl Glow {
    pub fn new(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, amount: f32) -> Glow {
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
        let (lw, lh) = ((width / GLOW_SCALE).max(1), (height / GLOW_SCALE).max(1));
        let scene = tex(width, height, "glow");
        let low = [tex(lw, lh, "glow 0"), tex(lw, lh, "glow 1")];
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glow"),
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("glow"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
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
        let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let down = pipe("fs_glow_down", None);
        let thicken = pipe("fs_glow_thicken", None);
        let blur = pipe("fs_blur", None);
        let add = pipe("fs_glow_add", Some(wgpu::BlendState { color: one, alpha: one }));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = |src: &wgpu::TextureView, u: PostU| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glow"),
                size: std::mem::size_of::<PostU>() as u64,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: true,
            });
            buf.slice(..).get_mapped_range_mut().expect("mapped at creation").copy_from_slice(bytemuck::bytes_of(&u));
            buf.unmap();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glow"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: buf.as_entire_binding() },
                ],
            })
        };
        // halfPixelPS of each source; the blur steps whole low texels.
        let half_full = [0.5 / width.max(1) as f32, 0.5 / height.max(1) as f32];
        let half_low = [0.5 / lw as f32, 0.5 / lh as f32];
        let low_texel = [1.0 / lw as f32, 1.0 / lh as f32];
        let u = |texel: [f32; 2], dir: [f32; 2]| PostU { texel, dir, amount: [amount, 0.0, 0.0, 0.0] };
        let binds = [
            bind(&scene, u(half_full, [0.0; 2])),
            bind(&low[0], u(half_low, [0.0; 2])),
            bind(&low[1], u(low_texel, [1.0, 0.0])),
            bind(&low[0], u(low_texel, [0.0, 1.0])),
            bind(&low[1], u(low_texel, [0.0; 2])),
        ];
        Glow { width, height, format, amount, scene, low, down, thicken, blur, add, binds }
    }

    /// The target the glow draws go into (cleared to black).
    pub fn target(&self) -> &wgpu::TextureView {
        &self.scene
    }

    /// Record the glow passes, adding the result to `target`.
    pub fn encode(&self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let steps: [(&wgpu::TextureView, &wgpu::RenderPipeline, usize, bool); 5] = [
            (&self.low[0], &self.down, 0, true),
            (&self.low[1], &self.thicken, 1, true),
            (&self.low[0], &self.blur, 2, true),
            (&self.low[1], &self.blur, 3, true),
            (target, &self.add, 4, false),
        ];
        for (dst, pipe, b, clear) in steps {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glow"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: if clear { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load }, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &self.binds[b], &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// `refractionScale` (PS c1 of the refraction pass, render.dll 0x100a6660):
/// 0.05, read from the running game (the file holds 0; a cvar sets it).
pub const REFRACTION_SCALE: f32 = 0.05;
/// The refraction target's clear colour (0x1004da00): D3DCOLOR 0x008080ff,
/// a flat normal with alpha 0.
pub const REFRACTION_CLEAR: wgpu::Color = wgpu::Color { r: 128.0 / 255.0, g: 128.0 / 255.0, b: 1.0, a: 0.0 };

/// The refraction layer (render.dll: target texture and shaders 0x1004dac0,
/// RenderBefore 0x1004da00, RenderAfter 0x1004d800): the frame is copied
/// out, the layer's sprites draw normals into `normals` (cleared to
/// [`REFRACTION_CLEAR`], with the scene's depth), then [`Refraction::encode`]
/// writes the bent copy over the frame where the normals' alpha is above 0.
pub struct Refraction {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub samples: u32,
    normals: wgpu::TextureView,
    normals_ms: Option<wgpu::TextureView>,
    copy_tex: wgpu::TextureView,
    copy: wgpu::RenderPipeline,
    refract: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
}

impl Refraction {
    pub fn new(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, samples: u32) -> Refraction {
        let tex = |label: &str, samples: u32| {
            let usage = if samples > 1 { wgpu::TextureUsages::RENDER_ATTACHMENT } else { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING };
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("refraction"),
            source: wgpu::ShaderSource::Wgsl(include_str!("refraction.wgsl").into()),
        });
        let t = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("refraction"),
            entries: &[
                t(0),
                t(1),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("refraction"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::COLOR })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // Clamped (sampler states 1 and 2 = 3, 0x1004d800), linear.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("refraction"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("refraction"), size: 16, usage: wgpu::BufferUsages::UNIFORM, mapped_at_creation: true });
        uniform.slice(..).get_mapped_range_mut().expect("mapped at creation").copy_from_slice(bytemuck::bytes_of(&[REFRACTION_SCALE, 0.0, 0.0, 0.0]));
        uniform.unmap();
        Refraction {
            width,
            height,
            format,
            samples,
            normals: tex("refraction normals", 1),
            normals_ms: (samples > 1).then(|| tex("refraction normals ms", samples)),
            copy_tex: tex("refraction scene", 1),
            copy: pipe("fs_copy"),
            refract: pipe("fs_refract"),
            layout,
            sampler,
            uniform,
        }
    }

    /// The target the layer's sprites draw into, and the resolve target
    /// when it is multisampled.
    pub fn target(&self) -> (&wgpu::TextureView, Option<&wgpu::TextureView>) {
        match &self.normals_ms {
            Some(ms) => (ms, Some(&self.normals)),
            None => (&self.normals, None),
        }
    }

    fn bind(&self, device: &wgpu::Device, scene: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("refraction"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.normals) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(scene) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: self.uniform.as_entire_binding() },
            ],
        })
    }

    fn pass(enc: &mut wgpu::CommandEncoder, dst: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>, pipe: &wgpu::RenderPipeline, bind: &wgpu::BindGroup) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("refraction"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: dst, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Copy the frame out before the layer's sprites draw (RenderBefore's
    /// xPostProcess::Copy).
    pub fn copy_frame(&self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, frame: &wgpu::TextureView) {
        let b = self.bind(device, frame);
        Self::pass(enc, &self.copy_tex, wgpu::LoadOp::Clear(wgpu::Color::BLACK), &self.copy, &b);
    }

    /// Write the bent copy over `frame` (RenderAfter: Z off, alpha test
    /// greater than 0, no blending).
    pub fn encode(&self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, frame: &wgpu::TextureView) {
        let b = self.bind(device, &self.copy_tex);
        Self::pass(enc, frame, wgpu::LoadOp::Load, &self.refract, &b);
    }
}
