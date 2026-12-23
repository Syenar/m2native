//! Textures as the renderer uploads them: DDS files decoded into plain mip
//! chains (2D, cube or volume), kept in their stored form when they are DXT
//! block compressed.
//!
//! The original never converts colour spaces: no sRGB sampler or render state
//! is set anywhere in render.dll, so all shading happens on the stored
//! (gamma-encoded) values. Textures are therefore uploaded as UNORM, not
//! UNORM_SRGB, and the frame is rendered into a UNORM target.

use anyhow::{bail, Context, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexFormat {
    Rgba8,
    Bc1,
    Bc2,
    Bc3,
}

impl TexFormat {
    /// Bytes per 4x4 block (block formats) or per pixel (`Rgba8`), and the
    /// block edge in pixels.
    pub fn block(self) -> (usize, u32) {
        match self {
            TexFormat::Rgba8 => (4, 1),
            TexFormat::Bc1 => (8, 4),
            TexFormat::Bc2 | TexFormat::Bc3 => (16, 4),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexKind {
    D2,
    /// Six faces in D3D order +X, -X, +Y, -Y, +Z, -Z (the same as wgpu's
    /// cube layers).
    Cube,
    /// A volume of `depth` slices at level 0, halving per level.
    Volume { depth: u32 },
}

#[derive(Clone, Debug)]
pub struct TextureData {
    pub name: String,
    pub kind: TexKind,
    pub width: u32,
    pub height: u32,
    pub format: TexFormat,
    /// Per level (2D, volume: all slices of the level) or, for cubes,
    /// `mips[face * levels + level]`.
    pub mips: Vec<Vec<u8>>,
    pub levels: u32,
}

impl TextureData {
    /// A 1x1 RGBA texture.
    pub fn solid(name: &str, rgba: [u8; 4]) -> Self {
        TextureData { name: name.into(), kind: TexKind::D2, width: 1, height: 1, format: TexFormat::Rgba8, mips: vec![rgba.to_vec()], levels: 1 }
    }

    /// A 1x1 cube with every face one colour.
    pub fn solid_cube(name: &str, rgba: [u8; 4]) -> Self {
        TextureData {
            name: name.into(),
            kind: TexKind::Cube,
            width: 1,
            height: 1,
            format: TexFormat::Rgba8,
            mips: vec![rgba.to_vec(); 6],
            levels: 1,
        }
    }

    /// Extend the mip chain down to 1x1 and make every level from `first`
    /// on fully transparent. The grass atlas does this to every level at or
    /// past `r_grassTransparentMIP` (scene.dll xGrass Initialize 0x100a9a60),
    /// which is what fades grass out with distance.
    pub fn transparent_from(&mut self, first: u32) {
        if self.kind != TexKind::D2 {
            return;
        }
        let full = 32 - self.width.max(self.height).leading_zeros();
        while self.levels < full {
            self.mips.push(Vec::new());
            self.levels += 1;
        }
        let (bytes, edge) = self.format.block();
        for level in first.min(self.levels)..self.levels {
            let (w, h) = ((self.width >> level).max(1), (self.height >> level).max(1));
            let blocks = (w.div_ceil(edge) * h.div_ceil(edge)) as usize;
            let block: &[u8] = match self.format {
                TexFormat::Rgba8 => &[0, 0, 0, 0],
                // Colour 0 <= colour 1 selects the 3-colour mode, where index 3 is transparent.
                TexFormat::Bc1 => &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff],
                // Explicit alpha 0, black.
                TexFormat::Bc2 => &[0; 16],
                // Alpha endpoints 0, 0: every alpha index decodes to 0.
                TexFormat::Bc3 => &[0; 16],
            };
            debug_assert_eq!(block.len(), bytes);
            self.mips[level as usize] = block.repeat(blocks);
        }
    }
}

/// DDS header flags this decoder looks at.
const DDSCAPS2_CUBEMAP: u32 = 0x200;
const DDSCAPS2_VOLUME: u32 = 0x20_0000;

/// Decode a DDS file. Every stored mip level is kept: land textures ship with
/// only 4 levels (512 down to 64), and sampling must stop at the last one as
/// it does in D3D, so no levels are generated.
pub fn decode_dds(name: &str, data: &[u8]) -> Result<TextureData> {
    use ddsfile::{D3DFormat, Dds};
    let dds = Dds::read(data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let (w, h) = (dds.get_width(), dds.get_height());
    let levels = dds.get_num_mipmap_levels().max(1);
    let caps2 = dds.header.caps2.bits();
    let kind = if caps2 & DDSCAPS2_CUBEMAP != 0 {
        TexKind::Cube
    } else if caps2 & DDSCAPS2_VOLUME != 0 || dds.get_depth() > 1 {
        TexKind::Volume { depth: dds.get_depth().max(1) }
    } else {
        TexKind::D2
    };
    let (format, block) = match dds.get_d3d_format() {
        Some(D3DFormat::DXT1) => (TexFormat::Bc1, 8),
        Some(D3DFormat::DXT3) => (TexFormat::Bc2, 16),
        Some(D3DFormat::DXT5) => (TexFormat::Bc3, 16),
        _ => (TexFormat::Rgba8, 0),
    };
    let bpp = if block == 0 { dds.get_bits_per_pixel().context("pixel size")? as usize / 8 } else { 0 };
    if block == 0 && bpp == 0 {
        bail!("unsupported pixel format");
    }
    // The pixel data follows the header; ddsfile keeps it whole in `data`.
    let raw = &dds.data;
    let level_size = |level: u32, depth: u32| -> usize {
        let (lw, lh) = ((w >> level).max(1) as usize, (h >> level).max(1) as usize);
        let d = (depth >> level).max(1) as usize;
        if block > 0 {
            lw.div_ceil(4) * lh.div_ceil(4) * block * d
        } else {
            lw * lh * bpp * d
        }
    };
    let (faces, depth) = match kind {
        TexKind::Cube => (6, 1),
        TexKind::Volume { depth } => (1, depth),
        TexKind::D2 => (1, 1),
    };
    let mut mips = Vec::new();
    let mut off = 0usize;
    let mut kept = levels;
    for _face in 0..faces {
        let mut face_levels = 0;
        for level in 0..levels {
            let size = level_size(level, depth);
            let Some(b) = raw.get(off..off + size) else { break };
            off += size;
            face_levels += 1;
            if level >= kept {
                continue;
            }
            mips.push(if block > 0 { b.to_vec() } else { to_rgba(&dds, b, bpp) });
        }
        if face_levels == 0 {
            bail!("no texture data");
        }
        kept = kept.min(face_levels);
    }
    if kind == TexKind::Cube {
        // Keep the same number of levels on every face.
        let mut out = Vec::new();
        let per_face = mips.len() / 6;
        for f in 0..6 {
            out.extend(mips[f * per_face..f * per_face + kept as usize].iter().cloned());
        }
        mips = out;
    } else {
        mips.truncate(kept as usize);
    }
    let mut t = TextureData { name: name.to_owned(), kind, width: w, height: h, format, mips, levels: kept };
    if block > 0 && (w % 4 != 0 || h % 4 != 0) {
        // D3D pads such surfaces to whole blocks; GPUs without that need
        // whole blocks, so these few (three fx sprites) become RGBA.
        t = t.decompressed();
    }
    Ok(t)
}

impl TextureData {
    /// The texture with every block-compressed level decoded to RGBA8.
    pub fn decompressed(&self) -> TextureData {
        if self.format == TexFormat::Rgba8 {
            return self.clone();
        }
        let faces = if self.kind == TexKind::Cube { 6 } else { 1 };
        let mut mips = Vec::with_capacity(self.mips.len());
        for face in 0..faces {
            for level in 0..self.levels {
                let data = &self.mips[(face * self.levels + level) as usize];
                let (w, h) = ((self.width >> level).max(1) as usize, (self.height >> level).max(1) as usize);
                let d = match self.kind {
                    TexKind::Volume { depth } => (depth >> level).max(1) as usize,
                    _ => 1,
                };
                let (bytes, _) = self.format.block();
                let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
                let mut out = vec![0u8; w * h * 4 * d];
                for slice in 0..d {
                    for by in 0..bh {
                        for bx in 0..bw {
                            let at = ((slice * bh + by) * bw + bx) * bytes;
                            let Some(b) = data.get(at..at + bytes) else { continue };
                            let px = decode_block(self.format, b);
                            for (i, p) in px.iter().enumerate() {
                                let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                                if x < w && y < h {
                                    let o = ((slice * h + y) * w + x) * 4;
                                    out[o..o + 4].copy_from_slice(p);
                                }
                            }
                        }
                    }
                }
                mips.push(out);
            }
        }
        TextureData { name: self.name.clone(), kind: self.kind, width: self.width, height: self.height, format: TexFormat::Rgba8, mips, levels: self.levels }
    }
}

/// One 4x4 block of DXT1/3/5 to RGBA, row by row (the D3D decoding: DXT1
/// switches to 3 colours plus transparent black when colour 0 <= colour 1,
/// DXT3/5 colour blocks always use 4 colours).
fn decode_block(f: TexFormat, b: &[u8]) -> [[u8; 4]; 16] {
    let (alpha, color) = match f {
        TexFormat::Bc1 => (None, b),
        _ => (Some(&b[..8]), &b[8..16]),
    };
    let c0 = u16::from_le_bytes([color[0], color[1]]);
    let c1 = u16::from_le_bytes([color[2], color[3]]);
    let rgb = |c: u16| [((c >> 11) & 31) as u32 * 255 / 31, ((c >> 5) & 63) as u32 * 255 / 63, (c & 31) as u32 * 255 / 31];
    let (a, z) = (rgb(c0), rgb(c1));
    let mix = |p: u32, q: u32, k: u32| -> [u8; 4] {
        let c = |i: usize| ((a[i] * p + z[i] * q) / k) as u8;
        [c(0), c(1), c(2), 255]
    };
    let mut pal = [mix(1, 0, 1), mix(0, 1, 1), mix(2, 1, 3), mix(1, 2, 3)];
    if f == TexFormat::Bc1 && c0 <= c1 {
        pal[2] = mix(1, 1, 2);
        pal[3] = [0, 0, 0, 0];
    }
    let idx = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);
    let mut out = [[0u8; 4]; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((idx >> (2 * i)) & 3) as usize];
    }
    match (f, alpha) {
        (TexFormat::Bc2, Some(a)) => {
            for (i, o) in out.iter_mut().enumerate() {
                o[3] = ((a[i / 2] >> (4 * (i % 2))) & 15) * 17;
            }
        }
        (TexFormat::Bc3, Some(a)) => {
            let (a0, a1) = (a[0] as u32, a[1] as u32);
            let mut ap = [a0, a1, 0, 0, 0, 0, 0, 0];
            if a0 > a1 {
                for k in 1..7 {
                    ap[k + 1] = (a0 * (7 - k as u32) + a1 * k as u32) / 7;
                }
            } else {
                for k in 1..5 {
                    ap[k + 1] = (a0 * (5 - k as u32) + a1 * k as u32) / 5;
                }
                ap[6] = 0;
                ap[7] = 255;
            }
            let bits = a[2..8].iter().enumerate().fold(0u64, |v, (k, &x)| v | (x as u64) << (8 * k));
            for (i, o) in out.iter_mut().enumerate() {
                o[3] = ap[((bits >> (3 * i)) & 7) as usize] as u8;
            }
        }
        _ => {}
    }
    out
}

/// Uncompressed pixels to RGBA8 through the header's channel masks
/// (A8R8G8B8 is BGRA in memory, X8R8G8B8 gets alpha 255, and so on).
fn to_rgba(dds: &ddsfile::Dds, b: &[u8], bpp: usize) -> Vec<u8> {
    let pf = &dds.header.spf;
    let masks = (pf.r_bit_mask.unwrap_or(0), pf.g_bit_mask.unwrap_or(0), pf.b_bit_mask.unwrap_or(0), pf.a_bit_mask.unwrap_or(0));
    // Luminance formats only fill the red mask.
    let luminance = masks.1 == 0 && masks.2 == 0 && masks.0 != 0;
    let chan = |v: u32, mask: u32, absent: u8| -> u8 {
        if mask == 0 {
            return absent;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        (((v & mask) >> shift) * 255 / max) as u8
    };
    let mut out = Vec::with_capacity(b.len() / bpp * 4);
    for px in b.chunks_exact(bpp) {
        let mut v = 0u32;
        for (k, &byte) in px.iter().enumerate().take(4) {
            v |= (byte as u32) << (8 * k);
        }
        let r = chan(v, masks.0, 255);
        let (g, bl) = if luminance { (r, r) } else { (chan(v, masks.1, 255), chan(v, masks.2, 255)) };
        out.extend_from_slice(&[r, g, bl, chan(v, masks.3, 255)]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_levels_extend_the_chain() {
        let mut t = TextureData {
            name: "g".into(),
            kind: TexKind::D2,
            width: 64,
            height: 64,
            format: TexFormat::Bc3,
            mips: vec![vec![1; 4096], vec![1; 1024], vec![1; 256], vec![1; 64]],
            levels: 4,
        };
        t.transparent_from(4);
        assert_eq!(t.levels, 7);
        assert_eq!(t.mips[3], vec![1; 64]);
        assert_eq!(t.mips[4].len(), 16);
        assert!(t.mips[6].iter().all(|&b| b == 0));
    }

    #[test]
    fn decodes_dxt_blocks() {
        // Colour 0 white, colour 1 black, indices 0,1,2,3 in the first row.
        let bc1 = [0xff, 0xff, 0, 0, 0b1110_0100, 0, 0, 0];
        let px = decode_block(TexFormat::Bc1, &bc1);
        assert_eq!(&px[..4], &[[255, 255, 255, 255], [0, 0, 0, 255], [170, 170, 170, 255], [85, 85, 85, 255]]);
        // Colour 0 < colour 1: index 3 is transparent.
        let px = decode_block(TexFormat::Bc1, &[0, 0, 0xff, 0xff, 0xff, 0, 0, 0]);
        assert_eq!(px[0], [0, 0, 0, 0]);
        // DXT5 alpha 255..0 with index 1 (a1 = 0) for the first texel, 0 (a0) for the rest.
        let mut bc3 = [0u8; 16];
        bc3[0] = 255;
        bc3[2] = 1;
        let px = decode_block(TexFormat::Bc3, &bc3);
        assert_eq!((px[0][3], px[1][3]), (0, 255));
        let t = TextureData { name: "s".into(), kind: TexKind::D2, width: 5, height: 3, format: TexFormat::Bc1, mips: vec![vec![0; 16]], levels: 1 };
        assert_eq!(t.decompressed().mips[0].len(), 5 * 3 * 4);
    }
}

/// `/texture/quality.set` presets (xBitmap::eQualityPresets::GM_Create,
/// render.dll 0x1000d220): per preset a `default` count of top mip levels
/// to drop and path prefixes with their own count (first match wins,
/// compared case-insensitively over the prefix's length, 0x1000d060).
/// `memory` (the video memory a preset needs, RequirenmentsOk 0x1000d020)
/// is not used: the options offer only detail_low, _medium and _high.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextureQuality {
    pub default: u32,
    pub prefixes: Vec<(String, u32)>,
}

impl TextureQuality {
    /// The preset `name` (SetQuality 0x1000d100: an unknown name takes the
    /// last preset, the top quality).
    pub fn load(vfs: &m2_vfs::Vfs, name: &str) -> Option<TextureQuality> {
        let doc = m2_sdl::parse(&vfs.read("texture/quality.set").ok()?).ok()?;
        let presets: Vec<&m2_sdl::Node> = doc.nodes().collect();
        let n = presets.iter().find(|n| n.name.eq_ignore_ascii_case(name)).or(presets.last())?;
        let mut q = TextureQuality::default();
        for c in n.children() {
            let v = c.value(0).and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as u32;
            if c.name.eq_ignore_ascii_case("default") {
                q.default = v;
            } else if c.name.eq_ignore_ascii_case("memory") {
            } else {
                q.prefixes.push((c.name.clone(), v));
            }
        }
        Some(q)
    }

    /// Mip levels to drop from the texture at vfs path `path`.
    pub fn skip(&self, path: &str) -> u32 {
        let p = format!("/{}", path.trim_start_matches('/'));
        let pb = p.as_bytes();
        for (pre, v) in &self.prefixes {
            let b = pre.as_bytes();
            if pb.len() >= b.len() && pb[..b.len()].eq_ignore_ascii_case(b) {
                return *v;
            }
        }
        self.default
    }
}

static QUALITY: std::sync::RwLock<Option<TextureQuality>> = std::sync::RwLock::new(None);

/// Set the texture quality for textures uploaded from now on (the original
/// reloads every bitmap; here it applies from the next map load).
pub fn set_quality(q: Option<TextureQuality>) {
    *QUALITY.write().unwrap_or_else(|e| e.into_inner()) = q;
}

/// Drop `n` top levels (eSurface::ApplyQuality 0x10031850: at most
/// levels − 1, only 2D textures at least 4 << n texels each way).
pub fn apply_quality(t: &TextureData) -> Option<TextureData> {
    let q = QUALITY.read().unwrap_or_else(|e| e.into_inner());
    let n = q.as_ref()?.skip(&t.name).min(t.levels.saturating_sub(1));
    if n == 0 || t.kind != TexKind::D2 || t.width < 4 << n || t.height < 4 << n || t.mips.len() < t.levels as usize {
        return None;
    }
    Some(TextureData {
        name: t.name.clone(),
        kind: t.kind,
        width: t.width >> n,
        height: t.height >> n,
        format: t.format,
        mips: t.mips[n as usize..].to_vec(),
        levels: t.levels - n,
    })
}

#[cfg(test)]
mod quality_tests {
    use super::*;

    #[test]
    fn prefixes_win_over_default() {
        let q = TextureQuality { default: 2, prefixes: vec![("/texture/land".into(), 1), ("/interface".into(), 0)] };
        assert_eq!(q.skip("texture/land/grass.dds"), 1);
        assert_eq!(q.skip("Interface/x.dds"), 0);
        assert_eq!(q.skip("entity/a/b.dds"), 2);
    }
}
