//! m2view: look at Majesty 2 models and maps from the player's own install.
//!
//!   m2view [--game DIR] [--expansion N] NAME [--at X Y Z DIST] [--fullscreen | --windowed] [--shot OUT.png]
//!
//! NAME is a `.mesh` file, a folder that holds one (`entity/units/citizens/caravan`),
//! or a map folder (`map/multiplayer_missions/mp_01`). With `--shot` the view is
//! rendered once off screen and written to a PNG instead of opening a window.
//!
//! Controls: left drag orbits, right drag pans, wheel zooms, R resets the view.

mod scene;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use glam::{Mat4, Vec3};
use m2_vfs::{Edition, Vfs};
use scene::{SceneData, TexFormat, Vertex};
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

const SHADER: &str = r#"
struct Globals { view_proj: mat4x4<f32>, light: vec4<f32> };
struct DrawParams { flags: vec4<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;
@group(1) @binding(3) var<uniform> d: DrawParams;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>) -> VOut {
    var o: VOut;
    o.pos = g.view_proj * vec4<f32>(pos, 1.0);
    o.normal = normal;
    o.uv = uv;
    o.color = color;
    return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    var c = textureSample(t0, samp, i.uv);
    let c1 = textureSample(t1, samp, i.uv);
    if (d.flags.y > 0.5) {
        // blend material: second layer weighted by vertex alpha
        c = vec4<f32>(mix(c.rgb, c1.rgb, i.color.a), 1.0);
        c = vec4<f32>(c.rgb * i.color.rgb, 1.0);
    } else {
        c = c * i.color;
    }
    if (d.flags.x > 0.5 && c.a < 0.5) {
        discard;
    }
    let n = normalize(i.normal);
    let light = 0.35 + 0.65 * max(dot(n, normalize(g.light.xyz)), 0.0);
    return vec4<f32>(c.rgb * light, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light: [f32; 4],
}

struct GpuDraw {
    first_index: u32,
    index_count: u32,
    bind: wgpu::BindGroup,
}

struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    globals_bind: wgpu::BindGroup,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    draws: Vec<GpuDraw>,
    depth: Option<(wgpu::TextureView, u32, u32)>,
}

struct Camera {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    dist: f32,
    home: (Vec3, f32),
}

impl Camera {
    fn new(s: &SceneData) -> Self {
        let center = (s.min + s.max) * 0.5;
        let radius = ((s.max - s.min).length() * 0.5).max(0.1);
        Camera { target: center, yaw: -0.8, pitch: 0.6, dist: radius * 2.2, home: (center, radius * 2.2) }
    }
    fn eye(&self) -> Vec3 {
        let dir = Vec3::new(self.pitch.cos() * self.yaw.cos(), self.pitch.cos() * self.yaw.sin(), self.pitch.sin());
        self.target + dir * self.dist
    }
    fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Z);
        let proj = Mat4::perspective_rh(45f32.to_radians(), aspect, self.dist * 0.01, self.dist * 10.0);
        proj * view
    }
}

impl Renderer {
    fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, s: &SceneData) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("m2view"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                tex_entry(0),
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&globals_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("m2view"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&s.vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&s.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let views: Vec<wgpu::TextureView> = s.textures.iter().map(|t| upload(&device, &queue, t)).collect();
        let draws = s
            .draws
            .iter()
            .map(|d| {
                let params = [d.alpha_test as u32 as f32, d.texture1.is_some() as u32 as f32, 0.0, 0.0];
                let pbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&params),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &draw_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[d.texture]) },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&views[d.texture1.unwrap_or(d.texture)]),
                        },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                        wgpu::BindGroupEntry { binding: 3, resource: pbuf.as_entire_binding() },
                    ],
                });
                GpuDraw { first_index: d.first_index, index_count: d.index_count, bind }
            })
            .collect();
        Renderer { device, queue, pipeline, globals, globals_bind, vbuf, ibuf, draws, depth: None }
    }

    fn render(&mut self, target: &wgpu::TextureView, w: u32, h: u32, cam: &Camera) {
        if self.depth.as_ref().is_none_or(|d| d.1 != w || d.2 != h) {
            let t = self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((t.create_view(&Default::default()), w, h));
        }
        let g = Globals {
            view_proj: cam.view_proj(w as f32 / h.max(1) as f32).to_cols_array_2d(),
            light: [0.4, 0.3, 0.85, 0.0],
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.16, g: 0.18, b: 0.22, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().unwrap().0,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals_bind, &[]);
            pass.set_vertex_buffer(0, self.vbuf.slice(..));
            pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            for d in &self.draws {
                pass.set_bind_group(1, &d.bind, &[]);
                pass.draw_indexed(d.first_index..d.first_index + d.index_count, 0, 0..1);
            }
        }
        self.queue.submit([enc.finish()]);
    }
}

fn upload(device: &wgpu::Device, queue: &wgpu::Queue, t: &scene::TextureData) -> wgpu::TextureView {
    let (format, block, bytes) = match t.format {
        TexFormat::Rgba8 => (wgpu::TextureFormat::Rgba8UnormSrgb, 1, 4),
        TexFormat::Bc1 => (wgpu::TextureFormat::Bc1RgbaUnormSrgb, 4, 8),
        TexFormat::Bc2 => (wgpu::TextureFormat::Bc2RgbaUnormSrgb, 4, 16),
        TexFormat::Bc3 => (wgpu::TextureFormat::Bc3RgbaUnormSrgb, 4, 16),
    };
    if t.width % block != 0 || t.height % block != 0 {
        eprintln!("texture {}: {}x{} is not whole blocks, shown white", t.name, t.width, t.height);
        return upload(device, queue, &scene::TextureData {
            name: "white".into(),
            width: 1,
            height: 1,
            format: TexFormat::Rgba8,
            mips: vec![vec![255; 4]],
        });
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&t.name),
        size: wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        mip_level_count: t.mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (level, data) in t.mips.iter().enumerate() {
        let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
        let row = w.div_ceil(block) * bytes;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: level as u32, origin: Default::default(), aspect: Default::default() },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h.div_ceil(block)) },
            wgpu::Extent3d { width: w.div_ceil(block) * block, height: h.div_ceil(block) * block, depth_or_array_layers: 1 },
        );
    }
    tex.create_view(&Default::default())
}

async fn gpu(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .context("no graphics adapter")?;
    if !adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
        bail!("the graphics adapter has no BC (DXT) texture support");
    }
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TEXTURE_COMPRESSION_BC,
            ..Default::default()
        })
        .await?;
    Ok((adapter, device, queue))
}

/// Render one frame off screen and save it as a PNG.
fn screenshot(scene: &SceneData, cam: &Camera, out: &str) -> Result<()> {
    let (w, h) = (1280u32, 720u32);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let (_, device, queue) = pollster::block_on(gpu(&instance, None))?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut r = Renderer::new(device, queue, format, scene);
    let target = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    r.render(&target.create_view(&Default::default()), w, h, cam);
    let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (w * h * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = r.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    r.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    r.device.poll(wgpu::PollType::wait_indefinitely())?;
    let pixels = buf.slice(..).get_mapped_range()?.to_vec();
    let file = std::fs::File::create(out)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&pixels)?;
    println!("wrote {out}");
    Ok(())
}

struct App {
    scene: SceneData,
    instance: wgpu::Instance,
    state: Option<(Arc<Window>, wgpu::Surface<'static>, wgpu::SurfaceConfiguration, Renderer)>,
    cam: Camera,
    drag: Option<MouseButton>,
    last: Option<(f64, f64)>,
    start: std::time::Instant,
    /// Fullscreen is borderless windowed: a window covering the monitor, so
    /// switching away (Alt+Tab) is instant. Alt+Enter toggles it.
    fullscreen: bool,
    modifiers: ModifiersState,
}

fn display_mode(fullscreen: bool) -> Option<Fullscreen> {
    fullscreen.then_some(Fullscreen::Borderless(None))
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(Window::default_attributes()
                .with_title(format!("m2view - {}", self.scene.title))
                .with_fullscreen(display_mode(self.fullscreen)))
                .expect("window"),
        );
        let surface = self.instance.create_surface(window.clone()).expect("surface");
        let (adapter, device, queue) = match pollster::block_on(gpu(&self.instance, Some(&surface))) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("{e:#}");
                el.exit();
                return;
            }
        };
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        let caps = surface.get_capabilities(&adapter);
        if let Some(f) = caps.formats.iter().find(|f| f.remove_srgb_suffix() != **f) {
            config.format = *f;
        }
        surface.configure(&device, &config);
        let r = Renderer::new(device, queue, config.format, &self.scene);
        self.state = Some((window, surface, config, r));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, surface, config, r)) = self.state.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                config.width = s.width.max(1);
                config.height = s.height.max(1);
                surface.configure(&r.device, config);
                window.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.drag = (state == ElementState::Pressed).then_some(button);
                self.last = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (Some(b), Some((lx, ly))) = (self.drag, self.last) {
                    let (dx, dy) = ((position.x - lx) as f32, (position.y - ly) as f32);
                    match b {
                        MouseButton::Left => {
                            self.cam.yaw -= dx * 0.008;
                            self.cam.pitch = (self.cam.pitch + dy * 0.008).clamp(-1.5, 1.5);
                        }
                        _ => {
                            let fwd = (self.cam.target - self.cam.eye()).normalize();
                            let right = fwd.cross(Vec3::Z).normalize_or_zero();
                            let up = right.cross(fwd);
                            let k = self.cam.dist * 0.0015;
                            self.cam.target += (-right * dx + up * dy) * k;
                        }
                    }
                    window.request_redraw();
                }
                self.last = Some((position.x, position.y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.cam.dist *= 0.9f32.powf(y);
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::Enter) if self.modifiers.alt_key() && !event.repeat => {
                    self.fullscreen = !self.fullscreen;
                    window.set_fullscreen(display_mode(self.fullscreen));
                }
                Key::Named(NamedKey::Escape) => el.exit(),
                Key::Character(c) if c.eq_ignore_ascii_case("r") => {
                    (self.cam.target, self.cam.dist) = self.cam.home;
                    window.request_redraw();
                }
                _ => {}
            },
            WindowEvent::RedrawRequested => {
                let frame = match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        surface.configure(&r.device, config);
                        window.request_redraw();
                        return;
                    }
                    _ => return,
                };
                if let Some(skin) = self.scene.skin.as_ref().filter(|s| s.frame_count() > 1) {
                    let t = self.start.elapsed().as_secs_f32() * skin.fps;
                    skin.pose(t % (skin.frame_count() - 1) as f32, &mut self.scene.vertices);
                    r.queue.write_buffer(&r.vbuf, 0, bytemuck::cast_slice(&self.scene.vertices));
                    window.request_redraw();
                }
                let view = frame.texture.create_view(&Default::default());
                r.render(&view, config.width, config.height, &self.cam);
                r.queue.present(frame);
            }
            _ => {}
        }
    }
}

fn default_install() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    if let Ok(p) = Vfs::find_install(&cwd) {
        return Some(p);
    }
    [
        r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
        r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
        r"C:\GOG Games\Majesty 2 Collection",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.join("Majesty2.exe").is_file())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut game, mut edition, mut name, mut shot) = (None, Edition::Base, None, None);
    let (mut anim, mut frame) = (None, 0f32);
    let mut at: Option<[f32; 4]> = None;
    let mut fullscreen = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--game" => game = args.next().map(PathBuf::from),
            "--expansion" => edition = Edition::Expansion(args.next().context("--expansion N")?.parse()?),
            "--shot" => shot = args.next(),
            "--fullscreen" => fullscreen = true,
            "--windowed" => fullscreen = false,
            "--anim" => anim = args.next(),
            "--frame" => frame = args.next().context("--frame N")?.parse()?,
            "--at" => {
                let mut v = [0f32; 4];
                for x in &mut v {
                    *x = args.next().context("--at X Y Z DIST")?.parse()?;
                }
                at = Some(v);
            }
            _ => name = Some(a),
        }
    }
    let name = name.context("usage: m2view [--game DIR] [--expansion N] NAME [--anim CLIP] [--frame N] [--at X Y Z DIST] [--fullscreen | --windowed] [--shot OUT.png]")?;
    let game = game.or_else(default_install).context("Majesty 2 install not found; pass --game DIR")?;
    let vfs = Vfs::mount_install(&game, edition)?;
    let mut scene = scene::load(&vfs, &name, anim.as_deref())?;
    if let Some(skin) = &scene.skin {
        let mut v = std::mem::take(&mut scene.vertices);
        skin.pose(frame, &mut v);
        scene.vertices = v;
    }
    println!(
        "{}: {} vertices, {} triangles, {} draws, {} textures",
        scene.title,
        scene.vertices.len(),
        scene.indices.len() / 3,
        scene.draws.len(),
        scene.textures.len() - 1
    );
    let mut cam = Camera::new(&scene);
    if let Some([x, y, z, d]) = at {
        cam.target = Vec3::new(x, y, z);
        cam.dist = d;
        cam.home = (cam.target, d);
    }
    if let Some(out) = shot {
        return screenshot(&scene, &cam, &out);
    }
    let el = EventLoop::new()?;
    let mut app = App {
        scene,
        instance: wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()),
        state: None,
        cam,
        drag: None,
        last: None,
        start: std::time::Instant::now(),
        fullscreen,
        modifiers: ModifiersState::empty(),
    };
    el.run_app(&mut app)?;
    Ok(())
}
