//! The wgpu side: uploads a [`Scene`], keeps one pipeline per state set and
//! draws a frame in the original's order: the sun shadow casters into the
//! shadow map, the water reflection into its own target, then the layers
//! from background to alpha.

use crate::material::{rgba, Blend};
use crate::scene::{flags, Cull, Draw, Layer, Scene};
use crate::shadow::{self, ShadowFrame, ShadowScene, ShadowSettings, ShadowView};
use crate::texture::{TexFormat, TexKind, TextureData};
use crate::vertex::Vertex;
use anyhow::{bail, Context, Result};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

/// Off-screen frames and the water reflection use this UNORM format (the
/// original shades in gamma space, see `texture.rs`).
pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// eWaterReflection's render target edge (scene.dll, r_waterReflectionSize).
pub const REFLECTION_SIZE: u32 = 512;
const DRAW_STRIDE: u64 = 256;
/// The global wind sway direction (render.dll SetupWind: (0.4, 0.91, 0)).
const WIND_DIR: [f32; 2] = [0.4, 0.91];

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// An adapter and device with BC texture support, able to present to
    /// `surface` when one is given.
    pub async fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu> {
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
        // The adapter's own format features: more sample counts than the
        // WebGPU minimum (1 and 4) when the hardware has them.
        let specific = adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: wgpu::Features::TEXTURE_COMPRESSION_BC | specific,
                // Maps with grass need vertex buffers past the 256 MiB default.
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await?;
        let _ = SAMPLE_COUNTS.set(sample_counts_of(&adapter, &device));
        Ok(Gpu { instance, adapter, device, queue })
    }

    /// A device for off-screen rendering only.
    pub fn headless() -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        pollster::block_on(Gpu::new(instance, None))
    }
}

/// The colour formats a frame may be drawn in (surfaces and shots).
const COLOR_FORMATS: [wgpu::TextureFormat; 4] =
    [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb, wgpu::TextureFormat::Bgra8UnormSrgb];

static SAMPLE_COUNTS: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();

/// The multisample counts above 1 that the device can draw and resolve in
/// every frame format and the depth format. The game lists each
/// D3DMULTISAMPLE_TYPE from 2 to 16 the device supports (0x660550,
/// `MultiSampleSupported`); wgpu knows 2, 4, 8 and 16.
fn sample_counts_of(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Vec<u32> {
    let specific = device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    let flags = |f: wgpu::TextureFormat| if specific { adapter.get_texture_format_features(f).flags } else { f.guaranteed_format_features(device.features()).flags };
    [2, 4, 8, 16]
        .into_iter()
        .filter(|&n| {
            flags(DEPTH_FORMAT).sample_count_supported(n)
                && COLOR_FORMATS.iter().all(|&f| {
                    let fl = flags(f);
                    fl.sample_count_supported(n) && fl.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
                })
        })
        .collect()
}

/// The multisample counts the first device made supports (empty before
/// one is made).
pub fn sample_counts() -> &'static [u32] {
    SAMPLE_COUNTS.get().map_or(&[], |v| v.as_slice())
}

/// The sample count to draw with for a wanted one: it if supported, else
/// the largest supported count below it, else 1.
pub fn supported_samples(wanted: u32, counts: &[u32]) -> u32 {
    counts.iter().copied().filter(|&n| n <= wanted).max().unwrap_or(1)
}

/// Where a frame is seen from.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// World to view (left-handed, z up).
    pub view: Mat4,
    /// View to clip, D3D depth 0..1.
    pub proj: Mat4,
    pub eye: Vec3,
    /// The camera's orbit distance; haze moves out past 100.
    pub distance: f32,
    /// Seconds since the scene started.
    pub time: f32,
    /// The water reflection camera (view, projection), as
    /// `GameCamera::reflected_view` and `reflection_projection` give it;
    /// None derives it from the main camera.
    pub reflection: Option<(Mat4, Mat4)>,
    /// The point the camera orbits; the shadow light camera centres on it.
    pub target: Vec3,
    /// eCamera MinHeight and MaxHeight (`camera::ZRange`): the height slab
    /// the shadow map covers.
    pub heights: [f32; 2],
}

/// Replace a left-handed perspective's depth range (glam `perspective_lh`
/// layout), keeping its field of view.
pub fn with_depth_range(proj: Mat4, near: f32, far: f32) -> Mat4 {
    let mut m = proj;
    let r = far / (far - near);
    m.z_axis.z = r;
    m.w_axis.z = -r * near;
    m
}

/// Mirror through the plane z = h.
pub fn mirror_z(h: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0 * h)) * Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0))
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameU {
    view_proj: [[f32; 4]; 4],
    main_view_proj: [[f32; 4]; 4],
    sky_world: [[f32; 4]; 4],
    eye: [f32; 4],
    sun_dir: [f32; 4],
    sun_diffuse: [f32; 4],
    ambient: [f32; 4],
    specular: [f32; 4],
    haze: [f32; 4],
    haze_color: [f32; 4],
    haze_bound: [f32; 4],
    fog: [f32; 4],
    fog_xform: [f32; 4],
    wind: [f32; 4],
    clip: [f32; 4],
    sky: [f32; 4],
    light_vp: [[f32; 4]; 4],
    shadow_tm: [[f32; 4]; 4],
    texel_tm: [[f32; 4]; 4],
    light: [f32; 4],
    shadow: [f32; 4],
    local_n: [f32; 4],
    locals: [[[f32; 4]; 4]; MAX_LOCAL_LIGHTS],
}

/// Local lights in one frame (the shader's array).
pub const MAX_LOCAL_LIGHTS: usize = 8;

/// A point or spot light of the fx system (scene.dll's light view) as the
/// shader takes it (render.dll SetupShaderLights 0x10059e70: PS c14..29).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalLight {
    pub color: [f32; 3],
    pub intensity: f32,
    pub position: [f32; 3],
    pub radius: f32,
    pub radius0: f32,
    /// Spot: direction and inner and outer cone angles (radians).
    pub spot: Option<([f32; 3], f32, f32)>,
}

impl LocalLight {
    fn rows(&self) -> [[f32; 4]; 4] {
        let span = (self.radius - self.radius0).max(1e-4);
        let (dir, cone) = match self.spot {
            Some((d, a0, a)) => {
                let (c0, c) = ((a0 * 0.5).cos(), (a * 0.5).cos());
                let k = 1.0 / (c0 - c).max(1e-4);
                ([d[0], d[1], d[2], 1.0], [k, -c * k])
            }
            None => ([0.0; 4], [0.0, 0.0]),
        };
        [
            [self.color[0], self.color[1], self.color[2], self.intensity],
            [self.position[0], self.position[1], self.position[2], 1.0],
            [-1.0 / span, self.radius / span, cone[0], cone[1]],
            dir,
        ]
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawU {
    mode: [u32; 4],
    luminosity: [f32; 4],
    tfactor: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
    uv_x: [f32; 4],
    uv_y: [f32; 4],
    misc: [f32; 4],
    pad: [f32; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipeKey {
    blend: Blend,
    z: u8,
    cull: Cull,
    mirrored: bool,
    sky: bool,
    format: wgpu::TextureFormat,
    /// Samples per pixel of the target (screen/antialiasing/mode).
    samples: u32,
    /// Writes alpha too (the refraction layer's normals, whose alpha is the
    /// coverage the composite tests).
    alpha: bool,
}

/// Texture sampling of the video options, as xRender::SetFiltering
/// (render.dll 0x10059bd0, values from 0x1005b170) sets it: magnification
/// linear; minification anisotropic when `anisotropy` is on, else linear;
/// mip filter linear only for `trilinear` ("none" and "bilinear" both point);
/// max anisotropy max(1, anisotropy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filtering {
    pub trilinear: bool,
    /// 0 (off), 2, 4, 8 or 16.
    pub anisotropy: u16,
}

impl Default for Filtering {
    fn default() -> Self {
        Filtering { trilinear: true, anisotropy: 4 }
    }
}

impl Filtering {
    fn samplers(&self, device: &wgpu::Device) -> (wgpu::Sampler, wgpu::Sampler) {
        let aniso = self.anisotropy.clamp(1, 16);
        // wgpu takes anisotropy only with every filter linear: a point mip
        // filter with anisotropy becomes linear [deviation].
        let mip = if self.trilinear || aniso > 1 { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest };
        let sampler = |mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: mip,
                anisotropy_clamp: aniso,
                ..Default::default()
            })
        };
        (sampler(wgpu::AddressMode::Repeat), sampler(wgpu::AddressMode::ClampToEdge))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MatKey {
    t: [usize; 3],
    cube: usize,
    volume: usize,
    clamp: bool,
}

/// How far (m) outside the view frustum a dynamic caster's centre may be
/// and still cast: a unit just off screen throws its shadow into view [I].
const DYNAMIC_CASTER_MARGIN: f32 = 4.0;

/// A shadow caster pipeline: the draw's cull mode, and whether the caster
/// is alpha tested (`shadow::caster_opaque` false).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CasterKey {
    cull: Cull,
    alpha: bool,
}

/// A draw ready to record: its source (static or dynamic buffers), range,
/// material bind group and uniform slot.
struct GpuDraw {
    draw: Draw,
    bind: MatKey,
}

struct Geometry {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    vcap: u64,
    icap: u64,
    draws: Vec<GpuDraw>,
}

/// Effects and other geometry rebuilt every frame, drawn with the scene.
#[derive(Clone, Debug, Default)]
pub struct Dynamic {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
}

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    material_layout: wgpu::BindGroupLayout,
    draw_layout: wgpu::BindGroupLayout,
    world_layout: wgpu::PipelineLayout,
    sky_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipeKey, wgpu::RenderPipeline>,
    frame_main: wgpu::Buffer,
    frame_refl: wgpu::Buffer,
    bind_main: wgpu::BindGroup,
    bind_refl: wgpu::BindGroup,
    views: Vec<wgpu::TextureView>,
    kinds: Vec<TexKind>,
    flat_volume: usize,
    wrap: wgpu::Sampler,
    clamp: wgpu::Sampler,
    materials: HashMap<MatKey, wgpu::BindGroup>,
    filtering: Filtering,
    stat: Geometry,
    dynamic: Geometry,
    draw_buf: wgpu::Buffer,
    draw_bind: wgpu::BindGroup,
    draw_cap: u64,
    sky: Option<(wgpu::Buffer, wgpu::Buffer, u32, f32)>,
    reflection: Option<(wgpu::TextureView, wgpu::TextureView)>,
    fogmap: wgpu::Texture,
    fog: Option<[f32; 4]>,
    /// The sun shadow map (Depth32Float, `shadow_settings.map_size`²).
    shadow_view: wgpu::TextureView,
    caster_layout: wgpu::PipelineLayout,
    caster_pipelines: HashMap<CasterKey, wgpu::RenderPipeline>,
    bind_caster: wgpu::BindGroup,
    /// World box of each static draw, for the caster selection.
    stat_bounds: Vec<(Vec3, Vec3)>,
    /// Static draws not drawn this frame (entities the fog of war hides).
    stat_hidden: Vec<bool>,
    /// Highest point of the scene (the shadow slab top, OnSceneInit 0x100434b0).
    scene_top: f32,
    /// The shadow type and map size: `cross_filter_shadowmap` at 2048², the
    /// shipped "high" option. Type none turns shadows off.
    pub shadow_settings: ShadowSettings,
    depth: Option<(wgpu::TextureView, u32, u32, u32)>,
    /// Antialiasing (screen/antialiasing/mode): samples per pixel, 1 or one
    /// of [`sample_counts`] (the device's multisampled back buffer).
    pub msaa: u32,
    /// The multisampled colour targets of the main and glow passes, resolved
    /// into the frame and the glow target: (main, glow, w, h, format, samples).
    ms_targets: Option<(wgpu::TextureView, wgpu::TextureView, u32, u32, wgpu::TextureFormat, u32)>,
    bloom: Option<crate::post::Bloom>,
    /// The video options' bloom amount (0.14); 0 turns bloom off.
    pub bloom_amount: f32,
    glow: Option<crate::post::Glow>,
    /// The video option `glow` (0 turns the pass off).
    pub glow_amount: f32,
    /// The video option `refraction`: the refraction layer
    /// (`post::Refraction`); it needs the off-screen frame of the bloom.
    pub refraction: bool,
    refr: Option<crate::post::Refraction>,
    /// This frame's local lights, most effective first; at most
    /// `max_local_lights` are used (`lights_quality`: off 0, medium 3,
    /// full all, MostEffective 0x10040980).
    pub local_lights: Vec<LocalLight>,
    pub max_local_lights: usize,
    frame_glow: wgpu::Buffer,
    bind_glow: wgpu::BindGroup,
    /// Frame constants that come from the scene.
    pub env: crate::env::Environment,
    pub haze_rect: Option<[f32; 4]>,
    pub water_altitude: f32,
    global_env: usize,
    /// Fog of war darkening (PS c12): amount and brightness under fog.
    pub fog_amount: f32,
    pub fog_brightness: f32,
}

fn tex_format(f: TexFormat) -> wgpu::TextureFormat {
    match f {
        TexFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        TexFormat::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
        TexFormat::Bc2 => wgpu::TextureFormat::Bc2RgbaUnorm,
        TexFormat::Bc3 => wgpu::TextureFormat::Bc3RgbaUnorm,
    }
}

/// Upload a texture of any kind with all its stored levels.
pub fn upload(device: &wgpu::Device, queue: &wgpu::Queue, t: &TextureData) -> wgpu::TextureView {
    let reduced = crate::texture::apply_quality(t);
    let t = reduced.as_ref().unwrap_or(t);
    let (bytes, edge) = t.format.block();
    let (dimension, layers, view_dim) = match t.kind {
        TexKind::D2 => (wgpu::TextureDimension::D2, 1, wgpu::TextureViewDimension::D2),
        TexKind::Cube => (wgpu::TextureDimension::D2, 6, wgpu::TextureViewDimension::Cube),
        TexKind::Volume { depth } => (wgpu::TextureDimension::D3, depth.max(1), wgpu::TextureViewDimension::D3),
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&t.name),
        size: wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: layers },
        mip_level_count: t.levels.max(1),
        sample_count: 1,
        dimension,
        format: tex_format(t.format),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let faces = if t.kind == TexKind::Cube { 6 } else { 1 };
    for face in 0..faces {
        for level in 0..t.levels {
            let Some(data) = t.mips.get((face * t.levels + level) as usize) else { continue };
            let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
            let d = match t.kind {
                TexKind::Volume { depth } => (depth >> level).max(1),
                _ => 1,
            };
            let rows = h.div_ceil(edge);
            let row = w.div_ceil(edge) * bytes as u32;
            if (data.len() as u64) < row as u64 * rows as u64 * d as u64 {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: face },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) },
                wgpu::Extent3d { width: w.div_ceil(edge) * edge, height: rows * edge, depth_or_array_layers: d },
            );
        }
    }
    tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(view_dim), ..Default::default() })
}

/// The blend states of SetupBlend (render.dll 0x10019e10). Destination alpha
/// is left alone, so frames stay opaque.
fn blend_state(b: Blend) -> Option<wgpu::BlendState> {
    use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as O};
    let color = match b {
        Blend::Blend => C { src_factor: F::SrcAlpha, dst_factor: F::OneMinusSrcAlpha, operation: O::Add },
        Blend::Add => C { src_factor: F::One, dst_factor: F::OneMinusSrc, operation: O::Add },
        Blend::Sub => C { src_factor: F::One, dst_factor: F::One, operation: O::ReverseSubtract },
        Blend::Mod2x => C { src_factor: F::Dst, dst_factor: F::Src, operation: O::Add },
        _ => return None,
    };
    Some(wgpu::BlendState { color, alpha: C { src_factor: F::Zero, dst_factor: F::One, operation: O::Add } })
}

/// SetupBlend's states with the alpha channel blended by the same factors
/// (D3D9 without separate alpha blending): for the refraction target,
/// where the written alpha marks the bent pixels.
fn blend_state_alpha(b: Blend) -> Option<wgpu::BlendState> {
    use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as O};
    let state = blend_state(b)?;
    let alpha = match b {
        Blend::Blend => C { src_factor: F::SrcAlpha, dst_factor: F::OneMinusSrcAlpha, operation: O::Add },
        Blend::Add => C { src_factor: F::One, dst_factor: F::OneMinusSrcAlpha, operation: O::Add },
        Blend::Sub => C { src_factor: F::One, dst_factor: F::One, operation: O::ReverseSubtract },
        Blend::Mod2x => C { src_factor: F::DstAlpha, dst_factor: F::SrcAlpha, operation: O::Add },
        _ => return None,
    };
    Some(wgpu::BlendState { alpha, ..state })
}

fn entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None }
}

fn tex_entry(binding: u32, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    entry(
        binding,
        wgpu::ShaderStages::FRAGMENT,
        wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
    )
}

fn uniform_entry(binding: u32, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    entry(
        binding,
        wgpu::ShaderStages::VERTEX_FRAGMENT,
        wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: None },
    )
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    entry(binding, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: None, size: size.max(16), usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
    target_ms(device, w, h, format, usage, 1)
}

fn target_ms(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, samples: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, scene: &Scene) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("m2-render"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        use wgpu::TextureViewDimension as Dim;
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[
                uniform_entry(0, false),
                tex_entry(1, Dim::D2),
                tex_entry(2, Dim::D2),
                tex_entry(3, Dim::Cube),
                sampler_entry(4),
                // The shadow map and its LessEqual comparison sampler (s11).
                entry(
                    5,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: Dim::D2, multisampled: false },
                ),
                entry(6, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            ],
        });
        // The caster pass: frame constants and the point sampler of the caster alpha test.
        let caster_frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("caster frame"),
            entries: &[uniform_entry(0, false), sampler_entry(7)],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                tex_entry(0, Dim::D2),
                tex_entry(1, Dim::D2),
                tex_entry(2, Dim::D2),
                tex_entry(3, Dim::Cube),
                tex_entry(4, Dim::D3),
                sampler_entry(5),
                sampler_entry(6),
            ],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("draw"), entries: &[uniform_entry(0, true)] });
        let world_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&frame_layout), Some(&material_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        let sky_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&frame_layout)], immediate_size: 0 });
        let caster_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow caster"),
            bind_group_layouts: &[Some(&caster_frame_layout), Some(&material_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        // Video options: trilinear with 4x anisotropy (default_options.set).
        let filtering = Filtering::default();
        let (wrap, clamp) = filtering.samplers(&device);
        let mut views: Vec<wgpu::TextureView> = Vec::with_capacity(scene.textures.len() + 3);
        let mut kinds = Vec::new();
        for t in &scene.textures {
            let ok = match t.kind {
                TexKind::Volume { .. } => t.format == TexFormat::Rgba8,
                TexKind::Cube => t.width == t.height,
                TexKind::D2 => true,
            };
            let t = if ok {
                t.clone()
            } else {
                eprintln!("texture {}: unsupported layout, shown white", t.name);
                match t.kind {
                    TexKind::Cube => TextureData::solid_cube("white cube", [255; 4]),
                    _ => TextureData::solid("white", [255; 4]),
                }
            };
            views.push(upload(&device, &queue, &t));
            kinds.push(t.kind);
        }
        let white_cube = views.len();
        views.push(upload(&device, &queue, &TextureData::solid_cube("white cube", [255; 4])));
        kinds.push(TexKind::Cube);
        let flat_volume = views.len();
        let mut flat = TextureData::solid("flat volume", [128, 128, 255, 255]);
        flat.kind = TexKind::Volume { depth: 1 };
        views.push(upload(&device, &queue, &flat));
        kinds.push(flat.kind);
        let black_view = upload(&device, &queue, &TextureData::solid("black", [0, 0, 0, 255]));
        let fogmap = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fogmap"),
            size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // eLayerFogmap keeps A8R8G8B8 targets and the scene reads alpha;
            // one channel holds the same bytes.
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let fogmap_view = fogmap.create_view(&Default::default());
        let frame_size = std::mem::size_of::<FrameU>() as u64;
        let frame_main = buffer(&device, frame_size, wgpu::BufferUsages::UNIFORM);
        let frame_refl = buffer(&device, frame_size, wgpu::BufferUsages::UNIFORM);
        let frame_glow = buffer(&device, frame_size, wgpu::BufferUsages::UNIFORM);
        let global_env = scene.global_env.unwrap_or(white_cube);
        let has_water_refl = scene.draws.iter().any(|d| d.material.flags & flags::REAL_REFL != 0);
        let reflection = has_water_refl.then(|| {
            let c = target(&device, REFLECTION_SIZE, REFLECTION_SIZE, TARGET_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
            let d = target(&device, REFLECTION_SIZE, REFLECTION_SIZE, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
            (c.create_view(&Default::default()), d.create_view(&Default::default()))
        });
        let shadow_settings = ShadowSettings::default();
        let shadow_size = shadow_settings.map_size.clamp(16, device.limits().max_texture_dimension_2d);
        let shadow_view = target(&device, shadow_size, shadow_size, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING)
            .create_view(&Default::default());
        // Receive: LessEqual against the stored depth, bilinear (the D24X8
        // hardware PCF; R32F FILTER blends the same four taps), clamped, no mips.
        let shadow_cmp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        // Caster textures: WRAP, point filtered, point mips with r_shadowMIP 1 (0x100436f0).
        let point = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("caster alpha"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let frame_bind = |buf: &wgpu::Buffer, refl: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &frame_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&fogmap_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(refl) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&views[global_env]) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&clamp) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&shadow_cmp) },
                ],
            })
        };
        let bind_caster = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("caster frame"),
            layout: &caster_frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_main.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&point) },
            ],
        });
        // Boxes of the static draws and the scene top.
        let stat_bounds: Vec<(Vec3, Vec3)> = scene
            .draws
            .iter()
            .map(|d| {
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for &i in &scene.indices[d.first_index as usize..(d.first_index + d.index_count) as usize] {
                    let p = Vec3::from(scene.vertices[i as usize].pos);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                (lo, hi)
            })
            .collect();
        let scene_top = stat_bounds.iter().map(|b| b.1.z).fold(f32::MIN, f32::max);
        let bind_main = frame_bind(&frame_main, reflection.as_ref().map_or(&black_view, |r| &r.0));
        let bind_refl = frame_bind(&frame_refl, &black_view);
        let bind_glow = frame_bind(&frame_glow, &black_view);
        let geometry = |v: &[Vertex], i: &[u32]| {
            let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: if v.is_empty() { &[0u8; 72] } else { bytemuck::cast_slice(v) },
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: if i.is_empty() { &[0u8; 12] } else { bytemuck::cast_slice(i) },
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            Geometry { vcap: vbuf.size(), icap: ibuf.size(), vbuf, ibuf, draws: Vec::new() }
        };
        let stat = geometry(&scene.vertices, &scene.indices);
        let dynamic = geometry(&[], &[]);
        let draw_cap = (scene.draws.len() as u64 + 64).max(256);
        let draw_buf = buffer(&device, draw_cap * DRAW_STRIDE, wgpu::BufferUsages::UNIFORM);
        let draw_bind = Self::draw_bind_group(&device, &draw_layout, &draw_buf);
        let sky = scene.sky.as_ref().map(|s| {
            let v = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("sky"),
                contents: bytemuck::cast_slice(&s.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let i = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("sky"),
                contents: bytemuck::cast_slice(&s.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            (v, i, s.indices.len() as u32, s.scale)
        });
        let mut r = Renderer {
            device,
            queue,
            shader,
            material_layout,
            draw_layout,
            world_layout,
            sky_layout,
            pipelines: HashMap::new(),
            frame_main,
            frame_refl,
            bind_main,
            bind_refl,
            views,
            kinds,
            flat_volume,
            wrap,
            clamp,
            materials: HashMap::new(),
            filtering,
            stat,
            dynamic,
            draw_buf,
            draw_bind,
            draw_cap,
            sky,
            reflection,
            fogmap,
            fog: None,
            shadow_view,
            caster_layout,
            caster_pipelines: HashMap::new(),
            bind_caster,
            stat_bounds,
            stat_hidden: initial_hidden(scene),
            scene_top,
            shadow_settings,
            depth: None,
            bloom: None,
            refraction: true,
            refr: None,
            bloom_amount: crate::post::BLOOM_AMOUNT,
            glow: None,
            glow_amount: crate::post::GLOW_AMOUNT,
            local_lights: Vec::new(),
            max_local_lights: MAX_LOCAL_LIGHTS,
            msaa: 1,
            ms_targets: None,
            frame_glow,
            bind_glow,
            env: scene.env.clone(),
            haze_rect: scene.haze_rect,
            water_altitude: scene.water_altitude,
            global_env,
            fog_amount: 0.7,
            fog_brightness: 0.0,
        };
        r.stat.draws = scene.draws.iter().map(|d| r.gpu_draw(d)).collect();
        if let Some(f) = &scene.fog {
            r.set_fog(Some((&f.pixels, f.uv)));
        }
        r
    }

    fn draw_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, buf: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<DrawU>() as u64),
                }),
            }],
        })
    }

    /// Add a texture after creation (effects load theirs lazily); returns
    /// its index for [`Draw`] materials.
    pub fn add_texture(&mut self, t: &TextureData) -> usize {
        self.views.push(upload(&self.device, &self.queue, t));
        self.kinds.push(t.kind);
        self.views.len() - 1
    }

    fn view_of(&self, i: Option<usize>, kind: TexKind) -> usize {
        match i {
            Some(i) if i < self.views.len() && std::mem::discriminant(&self.kinds[i]) == std::mem::discriminant(&kind) => i,
            _ => match kind {
                TexKind::D2 => 0,
                TexKind::Cube => self.global_env,
                TexKind::Volume { .. } => self.flat_volume,
            },
        }
    }

    fn gpu_draw(&mut self, d: &Draw) -> GpuDraw {
        let m = &d.material;
        let key = MatKey {
            t: [
                self.view_of(m.textures[0], TexKind::D2),
                self.view_of(m.textures[1].or(m.textures[0]), TexKind::D2),
                self.view_of(m.textures[2], TexKind::D2),
            ],
            cube: self.view_of(m.cube, TexKind::Cube),
            volume: self.view_of(m.volume, TexKind::Volume { depth: 0 }),
            clamp: m.clamp,
        };
        if !self.materials.contains_key(&key) {
            let bind = self.material_bind(&key);
            self.materials.insert(key, bind);
        }
        GpuDraw { draw: d.clone(), bind: key }
    }

    fn material_bind(&self, key: &MatKey) -> wgpu::BindGroup {
        let v = &self.views;
        let s0 = if key.clamp { &self.clamp } else { &self.wrap };
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&v[key.t[0]]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&v[key.t[1]]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&v[key.t[2]]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&v[key.cube]) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&v[key.volume]) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(s0) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.wrap) },
            ],
        })
    }

    /// The video options' texture filtering and anisotropy: new samplers and
    /// every material bind group made again with them.
    pub fn set_filtering(&mut self, f: Filtering) {
        if f == self.filtering {
            return;
        }
        self.filtering = f;
        (self.wrap, self.clamp) = f.samplers(&self.device);
        let keys: Vec<MatKey> = self.materials.keys().cloned().collect();
        for k in keys {
            let b = self.material_bind(&k);
            self.materials.insert(k, b);
        }
    }

    /// Replace the per-frame geometry.
    pub fn set_dynamic(&mut self, d: &Dynamic) {
        let vbytes = std::mem::size_of_val(d.vertices.as_slice()) as u64;
        let ibytes = std::mem::size_of_val(d.indices.as_slice()) as u64;
        if vbytes > self.dynamic.vcap {
            self.dynamic.vcap = vbytes.next_power_of_two();
            self.dynamic.vbuf = buffer(&self.device, self.dynamic.vcap, wgpu::BufferUsages::VERTEX);
        }
        if ibytes > self.dynamic.icap {
            self.dynamic.icap = ibytes.next_power_of_two();
            self.dynamic.ibuf = buffer(&self.device, self.dynamic.icap, wgpu::BufferUsages::INDEX);
        }
        if vbytes > 0 {
            self.queue.write_buffer(&self.dynamic.vbuf, 0, bytemuck::cast_slice(&d.vertices));
        }
        if ibytes > 0 {
            self.queue.write_buffer(&self.dynamic.ibuf, 0, bytemuck::cast_slice(&d.indices));
        }
        let draws: Vec<GpuDraw> = d.draws.iter().map(|x| self.gpu_draw(x)).collect();
        self.dynamic.draws = draws;
    }

    /// Rewrite the scene's vertices (a posed skin).
    pub fn update_vertices(&self, v: &[Vertex]) {
        self.queue.write_buffer(&self.stat.vbuf, 0, bytemuck::cast_slice(v));
    }

    /// Which static draws (`Scene::draws` order) to leave out, such as the
    /// entities the fog of war hides; missing entries are drawn.
    /// The scene's damage-only building pieces start hidden.
    pub fn set_hidden(&mut self, hidden: &[bool]) {
        self.stat_hidden.clear();
        self.stat_hidden.extend_from_slice(hidden);
    }

    fn hidden(&self, i: usize) -> bool {
        self.stat_hidden.get(i).copied().unwrap_or(false)
    }

    /// The fog of war map (256x256 bytes, 255 = seen, rows from min y; see
    /// `fog::FogOfWar::texture`) and its placement: uv = (xy - xform.xy) *
    /// xform.zw. None turns fog off.
    pub fn set_fog(&mut self, map: Option<(&[u8], [f32; 4])>) {
        self.fog = map.map(|(bytes, xform)| {
            self.queue.write_texture(
                self.fogmap.as_image_copy(),
                bytes,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(256) },
                wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            );
            xform
        });
    }

    fn pipeline(&mut self, key: PipeKey) {
        if self.pipelines.contains_key(&key) {
            return;
        }
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4, 5 => Float32x4];
        let (vs, fs, layout) = if key.sky { ("vs_sky", "fs_sky", &self.sky_layout) } else { ("vs_main", "fs_main", &self.world_layout) };
        let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if key.sky { "sky" } else { "world" }),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                // D3D's front faces are clockwise; a mirrored view flips them.
                front_face: if key.mirrored { wgpu::FrontFace::Ccw } else { wgpu::FrontFace::Cw },
                cull_mode: match key.cull {
                    Cull::None => None,
                    Cull::Back => Some(wgpu::Face::Back),
                },
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(key.z == 2),
                depth_compare: Some(if key.z == 0 { wgpu::CompareFunction::Always } else { wgpu::CompareFunction::LessEqual }),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: key.samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(if key.alpha {
                    wgpu::ColorTargetState { format: key.format, blend: blend_state_alpha(key.blend), write_mask: wgpu::ColorWrites::ALL }
                } else {
                    wgpu::ColorTargetState { format: key.format, blend: blend_state(key.blend), write_mask: wgpu::ColorWrites::COLOR }
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert(key, p);
    }

    fn key(d: &Draw, mirrored: bool, format: wgpu::TextureFormat) -> PipeKey {
        let blend = match d.material.blend {
            Blend::Invalid | Blend::Test | Blend::TestEqual => Blend::None,
            b => b,
        };
        PipeKey { blend, z: d.layer.z_mode(), cull: d.cull, mirrored, sky: false, format, samples: 1, alpha: d.material.refraction_only }
    }

    /// The pipeline key of a draw in this frame's passes: the main and glow
    /// passes multisample at `msaa`, the water reflection never.
    fn key_ms(&self, d: &Draw, mirrored: bool, format: wgpu::TextureFormat) -> PipeKey {
        PipeKey { samples: if mirrored { 1 } else { self.samples() }, ..Self::key(d, mirrored, format) }
    }

    fn frame_constants(&self, view_proj: Mat4, main_view_proj: Mat4, v: &View, clip: Option<f32>, shadow: Option<&ShadowFrame>) -> FrameU {
        let sun = self.env.sun();
        let haze = self.env.haze_range(v.distance);
        let (light_vp, shadow_tm, texel_tm, light) = match shadow {
            Some(f) => {
                let k = if self.shadow_settings.low_resolution() { 2.0 } else { 1.0 };
                (f.light_view_proj, f.texture_matrix, f.texel_length_tm, [f.light_dir.x, f.light_dir.y, f.light_dir.z, k])
            }
            None => (Mat4::IDENTITY, Mat4::IDENTITY, Mat4::IDENTITY, [0.0, 0.0, -1.0, 1.0]),
        };
        // receive.inc _FalloffByHaze: 1 - saturate((0.75 end - d) * 2 / (end - start)).
        let falloff = match haze {
            Some((s, e)) if e > s => [shadow::HAZE_FADE * e, 2.0 / (e - s), 1.0],
            _ => [0.0, 0.0, 0.0],
        };
        let h = self.water_altitude;
        let theta = sun.direction[1].atan2(sun.direction[0]);
        let sky_scale = self.sky.as_ref().map_or(1.0, |s| s.3);
        let sky_world = Mat4::from_translation(Vec3::new(v.eye.x, v.eye.y, h))
            * Mat4::from_rotation_z(theta + std::f32::consts::PI)
            * Mat4::from_scale(Vec3::splat(sky_scale))
            * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0));
        let bound = self.haze_rect.unwrap_or([-1e9, -1e9, 1e9, 1e9]);
        let wind = self.env.wind.amplitude * 0.05;
        FrameU {
            view_proj: view_proj.to_cols_array_2d(),
            main_view_proj: main_view_proj.to_cols_array_2d(),
            sky_world: sky_world.to_cols_array_2d(),
            eye: [v.eye.x, v.eye.y, v.eye.z, v.time],
            sun_dir: [sun.direction[0], sun.direction[1], sun.direction[2], 0.0],
            sun_diffuse: sun.diffuse_intensity,
            ambient: sun.ambient,
            specular: sun.specular,
            haze: match haze {
                Some((s, e)) => [1.0 / (e - s), e, 25.0, 1.0],
                None => [0.0, 1e9, 25.0, 0.0],
            },
            haze_color: rgba(self.env.haze.color),
            haze_bound: bound,
            fog: [self.fog_amount, self.fog_brightness, self.fog.is_some() as u32 as f32, 0.0],
            fog_xform: self.fog.unwrap_or([0.0, 0.0, 1.0, 1.0]),
            wind: [WIND_DIR[0] * wind, WIND_DIR[1] * wind, std::f32::consts::TAU * (v.time * 0.25).fract(), 0.0],
            // The reflection pass draws with bias 0 (render.dll 0x100477d0).
            clip: match clip {
                Some(z) => [1.0, z, 0.0, 0.0],
                None => [0.0, 0.0, 1.0, 0.0],
            },
            sky: [theta.cos(), theta.sin(), h, 0.0],
            light_vp: light_vp.to_cols_array_2d(),
            shadow_tm: shadow_tm.to_cols_array_2d(),
            texel_tm: texel_tm.to_cols_array_2d(),
            light,
            shadow: [shadow.is_some() as u32 as f32, falloff[0], falloff[1], falloff[2]],
            local_n: [self.local_lights.len().min(self.max_local_lights).min(MAX_LOCAL_LIGHTS) as f32, 0.0, 0.0, 0.0],
            locals: {
                let mut a = [[[0.0; 4]; 4]; MAX_LOCAL_LIGHTS];
                for (o, l) in a.iter_mut().zip(self.local_lights.iter().take(self.max_local_lights)) {
                    *o = l.rows();
                }
                a
            },
        }
    }

    /// This frame's light camera (`shadow::fit`): None when shadows are
    /// off, nothing casts or the fit gives no usable matrix (a camera
    /// looking above the horizon).
    fn shadow_frame(&self, v: &View) -> Option<ShadowFrame> {
        if self.shadow_settings.kind == shadow::ShadowType::None || !self.stat.draws.iter().chain(&self.dynamic.draws).any(|d| d.draw.material.flags & flags::CAST != 0) {
            return None;
        }
        let view = ShadowView { view: v.view, proj: v.proj, eye: v.eye, target: v.target, min_height: v.heights[0], max_height: v.heights[1] };
        let scene = ShadowScene {
            sun_dir: Vec3::from(self.env.sun().direction),
            haze_end: self.env.haze_range(v.distance).map(|h| h.1),
            scene_top: self.scene_top,
            casting_volumes: &[],
        };
        let f = shadow::fit(&self.shadow_settings, &view, &scene);
        (f.light_view_proj.is_finite() && f.texture_matrix.is_finite() && f.texel_length_tm.is_finite()).then_some(f)
    }

    /// The static draws that cast this frame (selection scene.dll
    /// 0x1009fdf0): CAST draws whose box meets the main view frustum and,
    /// with haze, the sphere of 0.75 haze end around the eye; the ground
    /// layer (the land) always. Opaque casters skip the alpha test
    /// (`shadow::caster_opaque`).
    ///
    /// Dynamic draws (units, missiles, buildings raised in play) cast too:
    /// ePyramid::FindShadow walks every entity of the spatial index
    /// (0x1009fdf0), so a unit whose primitives keep the caster flag casts
    /// like a map entity. Their boxes are not kept; the centre must be
    /// inside the view frustum grown by `DYNAMIC_CASTER_MARGIN` and within
    /// the haze radius.
    fn casters(&self, v: &View) -> Vec<(bool, usize, CasterKey)> {
        let vp = v.proj * v.view;
        let r = [vp.row(0), vp.row(1), vp.row(2), vp.row(3)];
        // D3D clip planes, depth 0..1.
        let planes = [r[3] + r[0], r[3] - r[0], r[3] + r[1], r[3] - r[1], r[2], r[3] - r[2]];
        let radius = self.shadow_settings.caster_radius(self.env.haze_range(v.distance).map(|h| h.1));
        let mut out = Vec::new();
        for (i, gd) in self.stat.draws.iter().enumerate() {
            let d = &gd.draw;
            if d.material.flags & flags::CAST == 0 || d.index_count == 0 || self.hidden(i) {
                continue;
            }
            if d.layer != Layer::Ground {
                let (lo, hi) = self.stat_bounds[i];
                let outside = planes.iter().any(|p| {
                    let q = Vec3::new(if p.x >= 0.0 { hi.x } else { lo.x }, if p.y >= 0.0 { hi.y } else { lo.y }, if p.z >= 0.0 { hi.z } else { lo.z });
                    p.x * q.x + p.y * q.y + p.z * q.z + p.w < 0.0
                });
                if outside || radius.is_some_and(|r| v.eye.clamp(lo, hi).distance_squared(v.eye) > r * r) {
                    continue;
                }
            }
            let m = &d.material;
            let opaque = shadow::caster_opaque(
                matches!(d.layer, Layer::Ground | Layer::EntityOpaqueBiased),
                m.textures[0].is_some(),
                matches!(m.blend, Blend::None | Blend::Invalid),
            );
            out.push((false, i, CasterKey { cull: d.cull, alpha: !opaque }));
        }
        for (i, gd) in self.dynamic.draws.iter().enumerate() {
            let d = &gd.draw;
            if d.material.flags & flags::CAST == 0 || d.index_count == 0 {
                continue;
            }
            let c = Vec3::from(d.center);
            if planes.iter().any(|p| p.x * c.x + p.y * c.y + p.z * c.z + p.w < -DYNAMIC_CASTER_MARGIN * p.truncate().length())
                || radius.is_some_and(|r| v.eye.distance_squared(c) > r * r)
            {
                continue;
            }
            let m = &d.material;
            let opaque = shadow::caster_opaque(
                matches!(d.layer, Layer::Ground | Layer::EntityOpaqueBiased),
                m.textures[0].is_some(),
                matches!(m.blend, Blend::None | Blend::Invalid),
            );
            out.push((true, i, CasterKey { cull: d.cull, alpha: !opaque }));
        }
        out
    }

    /// Depth-only pipeline of the caster pass (states 0x100436f0): Z LESS
    /// with writes, no bias, no blending, the draw's cull; alpha-tested
    /// casters discard below alpha 0.5.
    fn caster_pipeline(&mut self, key: CasterKey) {
        if self.caster_pipelines.contains_key(&key) {
            return;
        }
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4, 5 => Float32x4];
        let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow caster"),
            layout: Some(&self.caster_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_caster"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                front_face: wgpu::FrontFace::Cw,
                cull_mode: match key.cull {
                    Cull::None => None,
                    Cull::Back => Some(wgpu::Face::Back),
                },
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: key.alpha.then(|| wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_caster"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.caster_pipelines.insert(key, p);
    }

    fn draw_uniform(&self, d: &Draw, time: f32) -> DrawU {
        let m = &d.material;
        let mut f = m.flags;
        // FOGMAP comes from the scene: the land, decals, grass and effects
        // always, entities only where UsingFog holds.
        if d.layer != Layer::Background && self.env.haze.enable {
            f |= flags::HAZE;
        }
        let phase = if m.period > 0.0 { (time / m.period).fract() } else { 0.0 };
        // ePolyMesh::UVTransform with the UV animation's offsets: the
        // translation of the texture transform (column 2, or 3 for
        // position-generated coordinates).
        let mut uv = m.uv;
        if let Some(a) = &m.uv_anim {
            let o = a.offset(time);
            let c = if m.flags & flags::UV_POS != 0 { 3 } else { 2 };
            uv[0][c] += o[0];
            uv[1][c] += o[1];
        }
        DrawU {
            // w: SMOOTH caster bias (ground and opaque-biased layers, sm.hlsl).
            mode: [m.kind as u32, f, m.alpharef as u32, matches!(d.layer, Layer::Ground | Layer::EntityOpaqueBiased) as u32],
            luminosity: m.luminosity,
            tfactor: m.tfactor,
            color: m.color,
            params: m.params,
            uv_x: uv[0],
            uv_y: uv[1],
            misc: [-d.layer.bias() / 65535.0, phase, m.opacity, 0.0],
            pad: [0.0; 32],
        }
    }

    /// The samples per pixel drawn: `msaa` brought down to what the device
    /// supports (4, which WebGPU guarantees, for a device not made by
    /// [`Gpu::new`]).
    pub fn samples(&self) -> u32 {
        let counts = sample_counts();
        supported_samples(self.msaa.max(1), if counts.is_empty() { &[4] } else { counts })
    }

    /// Draw a frame into `target` (`w` x `h`, `format`).
    pub fn render(&mut self, target_view: &wgpu::TextureView, format: wgpu::TextureFormat, w: u32, h: u32, v: &View) {
        let ms = self.samples();
        if self.depth.as_ref().is_none_or(|d| d.1 != w || d.2 != h || d.3 != ms) {
            let t = target_ms(&self.device, w, h, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT, ms);
            self.depth = Some((t.create_view(&Default::default()), w, h, ms));
        }
        if ms > 1 && self.ms_targets.as_ref().is_none_or(|t| t.2 != w || t.3 != h || t.4 != format || t.5 != ms) {
            let c = target_ms(&self.device, w, h, format, wgpu::TextureUsages::RENDER_ATTACHMENT, ms).create_view(&Default::default());
            let g = target_ms(&self.device, w, h, format, wgpu::TextureUsages::RENDER_ATTACHMENT, ms).create_view(&Default::default());
            self.ms_targets = Some((c, g, w, h, format, ms));
        }
        if ms == 1 {
            self.ms_targets = None;
        }
        let vp = v.proj * v.view;
        // The mirrored camera: same projection with near 0.5 and the haze end
        // as far plane (eWaterReflection), mirrored through the water plane.
        let refl_vp = match v.reflection {
            Some((view, proj)) => proj * view,
            None => {
                let far = self.env.haze_range(v.distance).map_or(4200.0, |r| r.1);
                with_depth_range(v.proj, 0.5, far.max(1.0)) * v.view * mirror_z(self.water_altitude)
            }
        };
        let shadow = self.shadow_frame(v);
        let main_u = self.frame_constants(vp, vp, v, None, shadow.as_ref());
        let refl_u = self.frame_constants(refl_vp, vp, v, Some(self.water_altitude), shadow.as_ref());
        self.queue.write_buffer(&self.frame_main, 0, bytemuck::bytes_of(&main_u));
        self.queue.write_buffer(&self.frame_refl, 0, bytemuck::bytes_of(&refl_u));
        // The glow pass (0x1004c4f0): no haze, the sun's intensity zeroed.
        let mut glow_u = main_u;
        glow_u.clip[3] = 1.0;
        self.queue.write_buffer(&self.frame_glow, 0, bytemuck::bytes_of(&glow_u));

        // Uniform slots: static draws first, then dynamic ones.
        let n = (self.stat.draws.len() + self.dynamic.draws.len()) as u64;
        if n > self.draw_cap {
            self.draw_cap = n.next_power_of_two();
            self.draw_buf = buffer(&self.device, self.draw_cap * DRAW_STRIDE, wgpu::BufferUsages::UNIFORM);
            self.draw_bind = Self::draw_bind_group(&self.device, &self.draw_layout, &self.draw_buf);
        }
        let mut bytes: Vec<u8> = Vec::with_capacity((n * DRAW_STRIDE) as usize);
        for d in self.stat.draws.iter().chain(&self.dynamic.draws) {
            bytes.extend_from_slice(bytemuck::bytes_of(&self.draw_uniform(&d.draw, v.time)));
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&self.draw_buf, 0, &bytes);
        }

        // Draw order: layers in turn; alpha back to front by distance.
        let ns = self.stat.draws.len();
        let mut order: Vec<(Layer, f32, bool, usize)> = Vec::with_capacity(n as usize);
        for (k, d) in self.stat.draws.iter().map(|d| (false, d)).chain(self.dynamic.draws.iter().map(|d| (true, d))).enumerate() {
            let (dynamic, d) = d;
            let dist = (Vec3::from(d.draw.center) - v.eye).length();
            let i = if dynamic { k - ns } else { k };
            if !dynamic && self.hidden(i) {
                continue;
            }
            order.push((d.draw.layer, if d.draw.layer.sorted() { -dist } else { 0.0 }, dynamic, i));
        }
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));

        let water_refl = self.reflection.is_some();
        for &(layer, _, dynamic, i) in &order {
            let d = if dynamic { &self.dynamic.draws[i].draw } else { &self.stat.draws[i].draw };
            let k = self.key_ms(d, false, format);
            let r = water_refl && layer.reflected();
            let kr = self.key_ms(d, true, TARGET_FORMAT);
            self.pipeline(k);
            if r {
                self.pipeline(kr);
            }
        }
        // The dome is an ePolyMesh culled like the rest; its inner faces are front faces.
        let sky_key = |mirrored, format| PipeKey { blend: Blend::Blend, z: 0, cull: Cull::Back, mirrored, sky: true, format, samples: if mirrored { 1 } else { ms }, alpha: false };
        if self.sky.is_some() {
            self.pipeline(sky_key(false, format));
        }
        let casters = if shadow.is_some() { self.casters(v) } else { Vec::new() };
        for &(_, _, k) in &casters {
            self.caster_pipeline(k);
        }

        let clear = {
            let c = rgba(self.env.haze.color);
            wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: 1.0 }
        };
        let mut enc = self.device.create_command_encoder(&Default::default());
        // The shadowcaster op runs before water_reflection and the main layers.
        if shadow.is_some() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow casters"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_caster, &[]);
            let ns = self.stat.draws.len();
            let mut bound = None;
            for &(dynamic, i, key) in &casters {
                let g = if dynamic { &self.dynamic } else { &self.stat };
                if bound != Some(dynamic) {
                    pass.set_vertex_buffer(0, g.vbuf.slice(..));
                    pass.set_index_buffer(g.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    bound = Some(dynamic);
                }
                let gd = &g.draws[i];
                let slot = if dynamic { ns + i } else { i } as u64;
                pass.set_pipeline(&self.caster_pipelines[&key]);
                pass.set_bind_group(1, &self.materials[&gd.bind], &[]);
                pass.set_bind_group(2, &self.draw_bind, &[(slot * DRAW_STRIDE) as u32]);
                pass.draw_indexed(gd.draw.first_index..gd.draw.first_index + gd.draw.index_count, 0, 0..1);
            }
        }
        if self.bloom_amount > 0.0
            && self.bloom.as_ref().is_none_or(|b| b.width != w || b.height != h || b.format != format || b.amount != self.bloom_amount)
        {
            self.bloom = Some(crate::post::Bloom::new(&self.device, w, h, format, self.bloom_amount));
        }
        let bloom = self.bloom.as_ref().filter(|_| self.bloom_amount > 0.0);
        let passes: Vec<(bool, &wgpu::TextureView, &wgpu::TextureView)> = {
            let mut p = Vec::new();
            if let Some((c, d)) = &self.reflection {
                p.push((true, c, d));
            }
            p.push((false, bloom.map_or(target_view, |b| b.frame()), &self.depth.as_ref().unwrap().0));
            p
        };
        for (mirrored, color, depth) in passes {
            // Multisampled: draw into the 4x target and resolve into the frame.
            let (view, resolve) = match self.ms_targets.as_ref().filter(|_| !mirrored) {
                Some(t) => (&t.0, Some(color)),
                None => (color, None),
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if mirrored { "water reflection" } else { "main" }),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let fmt = if mirrored { TARGET_FORMAT } else { format };
            let frame_bind = if mirrored { &self.bind_refl } else { &self.bind_main };
            pass.set_bind_group(0, frame_bind, &[]);
            if let Some((vb, ib, count, _)) = self.sky.as_ref().filter(|_| !mirrored) {
                pass.set_pipeline(&self.pipelines[&sky_key(mirrored, fmt)]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, 0..1);
            }
            let mut bound: Option<bool> = None;
            for &(layer, _, dynamic, i) in &order {
                if mirrored && !layer.reflected() {
                    continue;
                }
                let g = if dynamic { &self.dynamic } else { &self.stat };
                let gd = &g.draws[i];
                if gd.draw.material.glow_only || gd.draw.material.refraction_only {
                    continue;
                }
                if bound != Some(dynamic) {
                    pass.set_vertex_buffer(0, g.vbuf.slice(..));
                    pass.set_index_buffer(g.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    bound = Some(dynamic);
                }
                let slot = if dynamic { ns + i } else { i } as u64;
                pass.set_pipeline(&self.pipelines[&self.key_ms(&gd.draw, mirrored, fmt)]);
                pass.set_bind_group(1, &self.materials[&gd.bind], &[]);
                pass.set_bind_group(2, &self.draw_bind, &[(slot * DRAW_STRIDE) as u32]);
                pass.draw_indexed(gd.draw.first_index..gd.draw.first_index + gd.draw.index_count, 0, 0..1);
            }
        }
        // Glow: the luminosity_glow draws again into a black target with
        // the scene's depth, then the glow passes add them to the frame.
        let glows: Vec<(bool, usize)> = order.iter().filter(|o| { let g = if o.2 { &self.dynamic } else { &self.stat }; g.draws[o.3].draw.material.glow }).map(|o| (o.2, o.3)).collect();
        if self.glow_amount > 0.0 && !glows.is_empty() {
            if self.glow.as_ref().is_none_or(|g| g.width != w || g.height != h || g.format != format || g.amount != self.glow_amount) {
                self.glow = Some(crate::post::Glow::new(&self.device, w, h, format, self.glow_amount));
            }
            let glow = self.glow.as_ref().unwrap();
            {
                let (view, resolve) = match self.ms_targets.as_ref() {
                    Some(t) => (&t.1, Some(glow.target())),
                    None => (glow.target(), None),
                };
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("glow draws"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: resolve,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth.as_ref().unwrap().0,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.bind_glow, &[]);
                let mut bound: Option<bool> = None;
                for &(dynamic, i) in &glows {
                    let g = if dynamic { &self.dynamic } else { &self.stat };
                    let gd = &g.draws[i];
                    if bound != Some(dynamic) {
                        pass.set_vertex_buffer(0, g.vbuf.slice(..));
                        pass.set_index_buffer(g.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        bound = Some(dynamic);
                    }
                    let slot = if dynamic { ns + i } else { i } as u64;
                    pass.set_pipeline(&self.pipelines[&self.key_ms(&gd.draw, false, format)]);
                    pass.set_bind_group(1, &self.materials[&gd.bind], &[]);
                    pass.set_bind_group(2, &self.draw_bind, &[(slot * DRAW_STRIDE) as u32]);
                    pass.draw_indexed(gd.draw.first_index..gd.draw.first_index + gd.draw.index_count, 0, 0..1);
                }
            }
            glow.encode(&mut enc, bloom.map_or(target_view, |b| b.frame()));
        }
        // Refraction (after glow, before pp_bloom in the layer list): the
        // frame copied out, the layer's sprites as normals with the scene's
        // depth, the bent copy written back where their alpha is above 0.
        let refrs: Vec<(bool, usize)> = order
            .iter()
            .filter(|o| {
                let g = if o.2 { &self.dynamic } else { &self.stat };
                g.draws[o.3].draw.material.refraction_only
            })
            .map(|o| (o.2, o.3))
            .collect();
        if let (true, Some(b), false) = (self.refraction, bloom, refrs.is_empty()) {
            let samples = self.depth.as_ref().map_or(1, |d| d.3);
            if self.refr.as_ref().is_none_or(|r| r.width != w || r.height != h || r.format != format || r.samples != samples) {
                self.refr = Some(crate::post::Refraction::new(&self.device, w, h, format, samples));
            }
            let refr = self.refr.as_ref().unwrap();
            refr.copy_frame(&self.device, &mut enc, b.frame());
            {
                let (view, resolve) = refr.target();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("refraction draws"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: resolve,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(crate::post::REFRACTION_CLEAR), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth.as_ref().unwrap().0,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.bind_main, &[]);
                let mut bound: Option<bool> = None;
                for &(dynamic, i) in &refrs {
                    let g = if dynamic { &self.dynamic } else { &self.stat };
                    let gd = &g.draws[i];
                    if bound != Some(dynamic) {
                        pass.set_vertex_buffer(0, g.vbuf.slice(..));
                        pass.set_index_buffer(g.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        bound = Some(dynamic);
                    }
                    let slot = if dynamic { ns + i } else { i } as u64;
                    pass.set_pipeline(&self.pipelines[&self.key_ms(&gd.draw, false, format)]);
                    pass.set_bind_group(1, &self.materials[&gd.bind], &[]);
                    pass.set_bind_group(2, &self.draw_bind, &[(slot * DRAW_STRIDE) as u32]);
                    pass.draw_indexed(gd.draw.first_index..gd.draw.first_index + gd.draw.index_count, 0, 0..1);
                }
            }
            refr.encode(&self.device, &mut enc, b.frame());
        }
        if let Some(b) = bloom {
            b.encode(&mut enc, target_view);
        }
        self.queue.submit([enc.finish()]);
    }

    /// Render one frame off screen and read it back as RGBA rows.
    pub fn capture(&mut self, w: u32, h: u32, v: &View) -> Result<Vec<u8>> {
        let tex = target(&self.device, w, h, TARGET_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        self.render(&tex.create_view(&Default::default()), TARGET_FORMAT, w, h, v);
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        let data = buf.slice(..).get_mapped_range()?.to_vec();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
        }
        Ok(out)
    }
}

/// Write RGBA rows as a PNG.
pub fn save_png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let file = std::fs::File::create(path).with_context(|| path.to_owned())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The device's sample counts: a subset of 2, 4, 8, 16 with 4 (WebGPU
    /// guarantees it for these formats), and a renderer drawing at a
    /// count the device lacks drops to one it has.
    #[test]
    fn sample_counts_of_the_device() {
        let Ok(_gpu) = Gpu::headless() else { return };
        let c = sample_counts();
        assert!(c.iter().all(|n| [2, 4, 8, 16].contains(n)), "{c:?}");
        assert!(c.contains(&4), "{c:?}");
        assert_eq!(supported_samples(32, c), *c.last().unwrap());
        assert_eq!(supported_samples(1, c), 1);
    }

    #[test]
    fn depth_range_keeps_the_field_of_view() {
        let p = Mat4::perspective_lh(1.0, 1.5, 1.0, 100.0);
        let q = with_depth_range(p, 0.5, 50.0);
        assert_eq!(q, Mat4::perspective_lh(1.0, 1.5, 0.5, 50.0));
        let m = mirror_z(2.0);
        assert!((m.transform_point3(Vec3::new(1.0, 2.0, 5.0)) - Vec3::new(1.0, 2.0, -1.0)).length() < 1e-6);
    }
}

/// Static draws hidden from the start: building pieces drawn only for
/// damage (Scene::damage_pieces).
pub fn initial_hidden(scene: &Scene) -> Vec<bool> {
    let mut h = vec![false; scene.draws.len()];
    for (id, r) in &scene.entity_draws {
        if scene.damage_pieces.contains(id) {
            for x in &mut h[r.clone()] {
                *x = true;
            }
        }
    }
    h
}
