//! The display gamma ramp of the video options (render.dll): the `gamma`
//! (+0x610 in the gamma object, clamped to 1..2), `brightness` (+0x614,
//! 1..3) and `contrast` (+0x618, 0.6..1.4) variables rebuild the ramp
//! (0x1005b570 -> 0x1005b440) from the desktop's saved one and hand it to
//! `SetDeviceGammaRamp`. Each of the 256 entries per channel (0x1005b3a0):
//!
//! ```text
//! x = i / 255;  f = orig / 65535 * (i == 0 ? 1 : x^(1/gamma) / x)
//! out = ftol(((f - 0.5) * contrast + 0.5 + (brightness - 1) * 0.1) * 65535), clamped 0..65535
//! ```
//!
//! The ramp acts on what the display shows, after the whole frame (scene and
//! interface); frame grabs through GetRenderTargetData do not see it. The
//! port applies the same table to the finished frame ([`GammaPass`]).
//!
//! REA evidence: render.dll `rea function` 0x1005b3a0
//! ev_83f880d5e1db609f234380e0f5c3730f60ea6371678cdde620cf29804e0ed4f6
//! (assembly); read-bytes 0x10066338 = 1/65535
//! (ev_6ee11fa019c6c6180a2c1ee9d65df63f3014de99b1a5a3c37b4d0c4dbb3e687f),
//! 0x10065370 = 0.5 (ev_f227d0d2227176237a2055f5a6a8f1781fd857e9e6953263fd1b69301cf80561),
//! 0x100652b4 = 1.0 (ev_1b93dbe0a79063b85eba2ca896a0af769b4bf5bc2ad075ce67bbd97b3a404e63),
//! 0x10066354 = 0.1 (ev_0602873eb4f7a92e67676d4f9e951f21ecf43b85f4ab4642e378ee8f3e50d48e),
//! 0x10066674 = 65535 (ev_075a8982f43a5c977ee46042d56c7de834149106dd68af6674157fb52b1a7b68);
//! render-decomp 0x1005b570.c (variables and ranges), 0x1005b440.c.
//! Which of the last two stack arguments is brightness and which contrast
//! is read from the ranges and the identity at 1 [I].

/// The video option `gamma` (`SLIDER_Gamma1`: 1 + 0.1 × the slider, exe
/// 0x60f3c0) and the two console variables, at their defaults 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gamma {
    pub gamma: f32,
    pub brightness: f32,
    pub contrast: f32,
}

impl Default for Gamma {
    fn default() -> Gamma {
        Gamma { gamma: 1.0, brightness: 1.0, contrast: 1.0 }
    }
}

impl Gamma {
    /// The option values clamped to the variables' ranges (0x1005b570).
    pub fn new(gamma: f32, brightness: f32, contrast: f32) -> Gamma {
        Gamma { gamma: gamma.clamp(1.0, 2.0), brightness: brightness.clamp(1.0, 3.0), contrast: contrast.clamp(0.6, 1.4) }
    }

    /// One ramp entry (0x1005b3a0), from the desktop ramp's `orig`, in x87
    /// order (f32 stores where the original stores floats).
    pub fn entry(&self, i: u32, orig: u16) -> u16 {
        let local = (orig as f32 * (1.0f32 / 65535.0)) as f64;
        let x = (i as f32 * 0.003_921_569f32) as f64;
        let k = if i != 0 { x.powf(1.0 / self.gamma as f64) / x } else { 1.0 };
        let f = k * local;
        let v = ((f - 0.5) * self.contrast as f64 + 0.5 + (self.brightness as f64 - 1.0) * 0.1) * 65535.0;
        // ftol truncates toward zero (0x1005c4e0); then 0..0xffff.
        let t = v.trunc();
        if t < 0.0 {
            0
        } else if t > 65535.0 {
            0xffff
        } else {
            t as u16
        }
    }

    /// The 256-entry table over the identity desktop ramp (i × 257), as
    /// 8-bit output levels.
    pub fn table(&self) -> [u8; 256] {
        std::array::from_fn(|i| ((self.entry(i as u32, (i * 257) as u16) as u32 + 128) / 257).min(255) as u8)
    }

    pub fn is_identity(&self) -> bool {
        self.table().iter().enumerate().all(|(i, &v)| v as usize == i)
    }
}

/// Applies a [`Gamma`] table to a finished frame: `src` (a copy of the
/// frame) is looked up per channel and written to the target.
pub struct GammaPass {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    lut: wgpu::Texture,
    table: Option<[u8; 256]>,
    copy: Option<(wgpu::Texture, u32, u32)>,
}

impl GammaPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> GammaPass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gamma"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("gamma"), entries: &[tex_entry(0), tex_entry(1)] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("gamma"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gamma"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gamma table"),
            size: wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        GammaPass { format, pipeline, layout, lut, table: None, copy: None }
    }

    /// Apply `g` to `target` (`w` x `h`, which must allow COPY_SRC). Does
    /// nothing for an identity table.
    pub fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, target: &wgpu::Texture, g: &Gamma) {
        let table = g.table();
        if table.iter().enumerate().all(|(i, &v)| v as usize == i) {
            return;
        }
        if self.table != Some(table) {
            queue.write_texture(
                self.lut.as_image_copy(),
                &table,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 },
            );
            self.table = Some(table);
        }
        let (w, h) = (target.width(), target.height());
        if self.copy.as_ref().is_none_or(|c| c.1 != w || c.2 != h) {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("gamma source"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.copy = Some((t, w, h));
        }
        let src = &self.copy.as_ref().unwrap().0;
        enc.copy_texture_to_texture(target.as_image_copy(), src.as_image_copy(), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        let src_view = src.create_view(&Default::default());
        let lut_view = self.lut.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gamma"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lut_view) },
            ],
        });
        let view = target.create_view(&Default::default());
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gamma"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

const SHADER: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var lut: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn level(v: f32) -> f32 {
    let i = i32(clamp(round(v * 255.0), 0.0, 255.0));
    return textureLoad(lut, vec2<i32>(i, 0), 0).r;
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(src, vec2<i32>(pos.xy), 0);
    return vec4<f32>(level(c.r), level(c.g), level(c.b), c.a);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_the_desktop_ramp() {
        let g = Gamma::default();
        for i in 0..256u32 {
            let o = (i * 257) as u16;
            // (x - 0.5) + 0.5 in f64 may lose the last unit; never more.
            assert!((g.entry(i, o) as i32 - o as i32).abs() <= 1, "{i}");
        }
        assert!(g.is_identity());
    }

    #[test]
    fn gamma_lifts_the_mid_tones() {
        let g = Gamma::new(1.5, 1.0, 1.0);
        let t = g.table();
        assert_eq!((t[0], t[255]), (0, 255));
        // (128/255)^(1/1.5) = 0.6315 -> 161.
        assert_eq!(t[128], 161);
        assert!(t.windows(2).all(|w| w[0] <= w[1]));
        // Brightness adds 0.1 per unit over 1; contrast scales round 0.5.
        let b = Gamma::new(1.0, 2.0, 1.0).table();
        assert_eq!(b[0], 25);
        let c = Gamma::new(1.0, 1.0, 0.6).table();
        assert_eq!((c[0], c[255]), (51, 204));
        assert_eq!(Gamma::new(5.0, 0.0, 9.0), Gamma { gamma: 2.0, brightness: 1.0, contrast: 1.4 });
    }
}
