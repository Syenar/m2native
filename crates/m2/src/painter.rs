//! The interface on the GPU: an [`m2_ui::Painter`] that turns a draw list
//! into textured quads and draws them over the frame with one small wgpu
//! pass. It matches `m2_ui::Canvas` (the CPU reference): straight-alpha
//! source-over blending, the ARGB tint multiplied into the texels, bilinear
//! filtering of premultiplied texels and the clip rectangle as a scissor.
//!
//! [`Painter::paint`] only prepares the frame (uploads new textures and
//! builds the vertices); [`UiPainter::render`] records the pass.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use m2_ui::{DrawCmd, DrawList, Image, Painter, TextureStore};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct UiVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

struct Tex {
    texture: wgpu::Texture,
    size: (u32, u32),
    linear: wgpu::BindGroup,
    nearest: wgpu::BindGroup,
}

#[derive(Clone, PartialEq)]
struct Batch {
    tex: String,
    filter: bool,
    scissor: [u32; 4],
    first: u32,
    count: u32,
}

/// Key of the 1x1 white texture that fills use.
const WHITE: &str = "\u{0}white";

const SHADER: &str = r#"
struct U { screen: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
struct VO {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) c: vec4<f32>) -> VO {
    var o: VO;
    o.pos = vec4<f32>(p.x / u.screen.x * 2.0 - 1.0, 1.0 - p.y / u.screen.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = c;
    return o;
}
// Texels are premultiplied; the straight tint multiplies colour and alpha.
@fragment fn fs(i: VO) -> @location(0) vec4<f32> {
    let t = textureSample(tex, samp, i.uv);
    return vec4<f32>(t.rgb * i.color.rgb * i.color.a, t.a * i.color.a);
}
"#;

pub struct UiPainter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    tex_layout: wgpu::BindGroupLayout,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    uniform: wgpu::Buffer,
    uniform_bind: wgpu::BindGroup,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    textures: HashMap<String, Tex>,
    vbuf: wgpu::Buffer,
    vcap: u64,
    vertices: Vec<UiVertex>,
    batches: Vec<Batch>,
    /// Screen size the list was laid out for.
    pub size: (u32, u32),
}

fn premultiplied(img: &Image) -> Vec<u8> {
    let mut out = img.rgba.clone();
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    out
}

impl UiPainter {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> UiPainter {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ui"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let ulayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui uniform"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui texture"),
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&ulayout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &ulayout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let sampler = |f: wgpu::FilterMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: f,
                min_filter: f,
                ..Default::default()
            })
        };
        let (linear, nearest) = (sampler(wgpu::FilterMode::Linear), sampler(wgpu::FilterMode::Nearest));
        let vcap = 64 * 1024;
        let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui vertices"),
            size: vcap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut p = UiPainter {
            device,
            queue,
            shader,
            layout,
            tex_layout,
            pipelines: HashMap::new(),
            uniform,
            uniform_bind,
            linear,
            nearest,
            textures: HashMap::new(),
            vbuf,
            vcap,
            vertices: Vec::new(),
            batches: Vec::new(),
            size: (1, 1),
        };
        p.update_image(WHITE, &Image { width: 1, height: 1, rgba: vec![255; 4] });
        p
    }

    fn pipeline(&mut self, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        let (device, shader, layout) = (&self.device, &self.shader, &self.layout);
        self.pipelines.entry(format).or_insert_with(|| {
            let premul = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ui"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<UiVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState { color: premul, alpha: premul }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }

    /// Upload (or replace) the image under `key`: movie frames change every
    /// frame, interface textures are uploaded once on first use.
    pub fn update_image(&mut self, key: &str, img: &Image) {
        if img.width == 0 || img.height == 0 {
            return;
        }
        let data = premultiplied(img);
        let fresh = self.textures.get(key).is_none_or(|t| t.size != (img.width, img.height));
        if fresh {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(key),
                size: wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&Default::default());
            let bind = |s: &wgpu::Sampler| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.tex_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(s) },
                    ],
                })
            };
            let (linear, nearest) = (bind(&self.linear), bind(&self.nearest));
            self.textures.insert(key.to_owned(), Tex { texture, size: (img.width, img.height), linear, nearest });
        }
        let t = &self.textures[key];
        self.queue.write_texture(
            t.texture.as_image_copy(),
            &data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(img.width * 4), rows_per_image: Some(img.height) },
            wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
        );
    }

    fn quad(&mut self, tex: &str, filter: bool, dst: [f32; 4], uv: [f32; 4], color: [f32; 4], clip: &m2_ui::Rect) {
        let (sw, sh) = (self.size.0 as i32, self.size.1 as i32);
        let x0 = clip.x.max(0);
        let y0 = clip.y.max(0);
        let x1 = (clip.x + clip.w).min(sw);
        let y1 = (clip.y + clip.h).min(sh);
        if x0 >= x1 || y0 >= y1 || dst[0] == dst[2] || dst[1] == dst[3] {
            return;
        }
        let scissor = [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32];
        let first = self.vertices.len() as u32;
        let v = |x: f32, y: f32, u: f32, w: f32| UiVertex { pos: [x, y], uv: [u, w], color };
        let (a, b, c, d) = (v(dst[0], dst[1], uv[0], uv[1]), v(dst[2], dst[1], uv[2], uv[1]), v(dst[2], dst[3], uv[2], uv[3]), v(dst[0], dst[3], uv[0], uv[3]));
        self.vertices.extend_from_slice(&[a, b, c, a, c, d]);
        match self.batches.last_mut() {
            Some(l) if l.tex == tex && l.filter == filter && l.scissor == scissor && l.first + l.count == first => l.count += 6,
            _ => self.batches.push(Batch { tex: tex.to_owned(), filter, scissor, first, count: 6 }),
        }
    }

    /// Record the interface pass over `target` (loads what is there unless
    /// `clear` is given).
    pub fn render(&mut self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, format: wgpu::TextureFormat, clear: Option<wgpu::Color>) {
        let bytes = std::mem::size_of_val(self.vertices.as_slice()) as u64;
        if bytes > self.vcap {
            self.vcap = bytes.next_power_of_two();
            self.vbuf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui vertices"),
                size: self.vcap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if bytes > 0 {
            self.queue.write_buffer(&self.vbuf, 0, bytemuck::cast_slice(&self.vertices));
        }
        self.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&[self.size.0 as f32, self.size.1 as f32, 0.0, 0.0]));
        self.pipeline(format);
        let pipeline = &self.pipelines[&format];
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if self.batches.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.uniform_bind, &[]);
        pass.set_vertex_buffer(0, self.vbuf.slice(..bytes));
        for b in &self.batches {
            let Some(t) = self.textures.get(&b.tex) else { continue };
            pass.set_bind_group(1, if b.filter { &t.linear } else { &t.nearest }, &[]);
            pass.set_scissor_rect(b.scissor[0], b.scissor[1], b.scissor[2], b.scissor[3]);
            pass.draw(b.first..b.first + b.count, 0..1);
        }
    }
}

impl Painter for UiPainter {
    fn paint(&mut self, list: &DrawList, textures: &TextureStore) {
        self.vertices.clear();
        self.batches.clear();
        for c in &list.cmds {
            match c {
                DrawCmd::Quad(q) => {
                    if !self.textures.contains_key(&q.texture) {
                        match textures.get(&q.texture) {
                            Some(img) => self.update_image(&q.texture, img),
                            None => continue,
                        }
                    }
                    self.quad(&q.texture, q.filtering, q.dst, q.uv, m2_ui::draw::argb_f(q.color), &q.clip);
                }
                DrawCmd::Fill { dst, color, clip } => self.quad(WHITE, false, *dst, [0.0, 0.0, 1.0, 1.0], m2_ui::draw::argb_f(*color), clip),
                DrawCmd::Image { key, dst, clip } => {
                    if !self.textures.contains_key(key) {
                        match textures.get(key) {
                            Some(img) => self.update_image(key, img),
                            None => continue,
                        }
                    }
                    self.quad(key, true, *dst, [0.0, 0.0, 1.0, 1.0], [1.0; 4], clip);
                }
            }
        }
    }
}
