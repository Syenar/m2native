//! Turn game resources into plain geometry and textures for the renderer.

use anyhow::{bail, Context, Result};
use glam::Vec3;
use m2_mesh::{Mesh, VertexLayout};
use m2_vfs::Vfs;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub enum TexFormat {
    Rgba8,
    Bc1,
    Bc2,
    Bc3,
}

pub struct TextureData {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: TexFormat,
    pub mips: Vec<Vec<u8>>,
}

pub struct Draw {
    pub first_index: u32,
    pub index_count: u32,
    pub texture: usize,
    /// Second layer of a `blend` material, mixed in by vertex alpha
    /// (provisional: the blend shader is not traced yet).
    pub texture1: Option<usize>,
    pub alpha_test: bool,
}

#[derive(Default)]
pub struct SceneData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
    /// Index 0 is a 1x1 white texture.
    pub textures: Vec<TextureData>,
    pub min: Vec3,
    pub max: Vec3,
    pub title: String,
}

impl SceneData {
    fn new(title: String) -> Self {
        SceneData {
            textures: vec![TextureData {
                name: "white".into(),
                width: 1,
                height: 1,
                format: TexFormat::Rgba8,
                mips: vec![vec![255; 4]],
            }],
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
            title,
            ..Default::default()
        }
    }

    fn grow(&mut self, p: [f32; 3]) {
        self.min = self.min.min(p.into());
        self.max = self.max.max(p.into());
    }
}

/// Load what `name` points at: a `.mesh` file, a folder holding one, or a map
/// folder (with `.heightmap`).
pub fn load(vfs: &Vfs, name: &str) -> Result<SceneData> {
    let n = m2_vfs::normalize(name);
    let n = n.trim_end_matches('/');
    let dir = if n.ends_with(".mesh") { n.rsplit_once('/').map_or("", |p| p.0).to_owned() } else { n.to_owned() };
    let hm = format!("{dir}/.heightmap");
    if vfs.exists(&hm) {
        return load_map(vfs, &dir);
    }
    let mesh = if n.ends_with(".mesh") { n.to_owned() } else { format!("{dir}/.mesh") };
    if !vfs.exists(&mesh) {
        bail!("no .mesh or .heightmap at {name}");
    }
    let mut s = SceneData::new(mesh.clone());
    let file = m2_mesh::parse(&vfs.read(&mesh)?).with_context(|| mesh.clone())?;
    let m = file.meshes.first().context("empty mesh file")?;
    let mats = Materials::load(vfs, &dir);
    add_mesh(vfs, &mut s, m, &mats, &dir);
    Ok(s)
}

fn load_map(vfs: &Vfs, dir: &str) -> Result<SceneData> {
    let mut s = SceneData::new(dir.to_owned());
    let mesh = format!("{dir}/.mesh");
    if !vfs.exists(&mesh) {
        // No baked land mesh: show the heightmap grid instead.
        let h = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap"))?)?;
        add_terrain(&mut s, &h);
    } else {
        let file = m2_mesh::parse(&vfs.read(&mesh)?)?;
        let mats = Materials::load(vfs, dir);
        for m in &file.meshes {
            add_mesh(vfs, &mut s, m, &mats, dir);
        }
    }
    Ok(s)
}

/// Terrain as a grid, coloured by passability class. One vertex per sample;
/// x grows with the column, y with the row, z is height.
fn add_terrain(s: &mut SceneData, h: &m2_terrain::Heightmap) {
    let (w, ht) = (h.width as usize, h.height as usize);
    let sp = h.spacing();
    let color_of = |pass: u8| -> [f32; 4] {
        let name = h.passability.iter().find(|(id, _)| *id == pass).map_or("", |(_, n)| n.as_str());
        match name {
            "ground" => [0.42, 0.55, 0.30, 1.0],
            "no_pass" => [0.45, 0.40, 0.36, 1.0],
            "shallow_water" => [0.35, 0.55, 0.65, 1.0],
            "water" => [0.20, 0.38, 0.62, 1.0],
            "deep_water" => [0.10, 0.22, 0.50, 1.0],
            "fly_over" => [0.30, 0.28, 0.26, 1.0],
            _ => [0.6, 0.6, 0.6, 1.0],
        }
    };
    let base = s.vertices.len() as u32;
    for y in 0..ht {
        for x in 0..w {
            let z = h.height_m(x, y);
            let zx = h.height_m((x + 1).min(w - 1), y) - h.height_m(x.saturating_sub(1), y);
            let zy = h.height_m(x, (y + 1).min(ht - 1)) - h.height_m(x, y.saturating_sub(1));
            let n = Vec3::new(-zx, -zy, 2.0 * sp).normalize();
            let p = [x as f32 * sp, y as f32 * sp, z];
            s.grow(p);
            s.vertices.push(Vertex {
                pos: p,
                normal: n.into(),
                uv: [x as f32 / w as f32, y as f32 / ht as f32],
                color: color_of(h.cell(x, y).pass),
            });
        }
    }
    let first = s.indices.len() as u32;
    for y in 0..ht.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            let i = base + (y * w + x) as u32;
            let (r, d) = (1, w as u32);
            s.indices.extend_from_slice(&[i, i + r, i + d + r, i, i + d + r, i + d]);
        }
    }
    s.draws.push(Draw { first_index: first, index_count: s.indices.len() as u32 - first, texture: 0, texture1: None, alpha_test: false });
}

struct Material {
    name: String,
    diffuse: Option<String>,
    diffuse1: Option<String>,
    alpha_test: bool,
}

struct Materials(Vec<Material>);

impl Materials {
    /// The `.material` library next to a mesh: SDL nodes like
    /// `{bump "name" {diffuse "path"} {blend none|test|...}}`.
    fn load(vfs: &Vfs, dir: &str) -> Self {
        let mut v = Vec::new();
        let Ok(data) = vfs.read(&format!("{dir}/.material")) else { return Materials(v) };
        let Ok(doc) = m2_sdl::parse(&data) else { return Materials(v) };
        for node in doc.nodes() {
            let Some(name) = node.value(0).and_then(|v| v.as_str()) else { continue };
            let get = |k: &str| node.child(k).and_then(|d| d.value(0)).and_then(|v| v.as_str()).map(str::to_owned);
            let (diffuse, diffuse1) = (get("diffuse"), get("diffuse1"));
            let blend = node.child("blend").and_then(|d| d.value(0)).and_then(|v| v.as_str()).unwrap_or("none");
            v.push(Material { name: name.to_owned(), diffuse, diffuse1, alpha_test: blend == "test" });
        }
        Materials(v)
    }

    fn get(&self, name: &str) -> Option<&Material> {
        self.0.iter().find(|m| m.name.eq_ignore_ascii_case(name))
    }
}

fn add_mesh(vfs: &Vfs, s: &mut SceneData, m: &Mesh, mats: &Materials, dir: &str) {
    // Map meshes (BM01) give every submesh the whole vertex buffer: copy each
    // distinct range once.
    let mut copied: Vec<((u32, u32, u16), u32)> = Vec::new();
    for sm in &m.submeshes {
        let l = VertexLayout::from_format(sm.format);
        let (lo, hi) = (sm.first_vertex as usize, (sm.first_vertex + sm.vertex_count) as usize);
        let key = (sm.first_vertex, sm.vertex_count, sm.format);
        let known = copied.iter().find(|(k, _)| *k == key).map(|e| e.1);
        let base = known.unwrap_or(s.vertices.len() as u32);
        if known.is_none() {
            copied.push((key, base));
        }
        for i in (lo..hi).filter(|_| known.is_none()) {
            let pos = l.position.map_or([0.0; 3], |o| m.floats::<3>(i, o));
            let normal = l.normal.map_or([0.0, 0.0, 1.0], |o| m.floats::<3>(i, o));
            let uv = if l.texcoords.1 > 0 { m.floats::<2>(i, l.texcoords.0) } else { [0.0; 2] };
            let color = match l.color0 {
                Some(o) => {
                    let c = &m.vertex(i)[o..o + 4];
                    // D3DCOLOR is BGRA in memory.
                    [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, c[3] as f32 / 255.0]
                }
                None => [1.0; 4],
            };
            s.grow(pos);
            s.vertices.push(Vertex { pos, normal, uv, color });
        }
        let first = s.indices.len() as u32;
        for t in m.triangles(sm) {
            for i in t {
                s.indices.push(base + i - lo as u32);
            }
        }
        let mat = mats.get(&sm.material);
        let texture = mat.and_then(|m| m.diffuse.as_deref()).map_or(0, |d| texture_index(vfs, s, d, dir));
        let texture1 = mat.and_then(|m| m.diffuse1.as_deref()).map(|d| texture_index(vfs, s, d, dir));
        s.draws.push(Draw {
            first_index: first,
            index_count: s.indices.len() as u32 - first,
            texture,
            texture1,
            alpha_test: mat.is_some_and(|m| m.alpha_test),
        });
    }
}

/// Resolve a material texture path (absolute from the root, or relative to
/// the material's folder, without extension) and load it once.
fn texture_index(vfs: &Vfs, s: &mut SceneData, path: &str, dir: &str) -> usize {
    let base = if path.starts_with('/') { path.trim_start_matches('/').to_owned() } else { format!("{dir}/{path}") };
    let name = m2_vfs::normalize(&format!("{base}.dds"));
    if let Some(i) = s.textures.iter().position(|t| t.name == name) {
        return i;
    }
    match vfs.read(&name).map_err(anyhow::Error::from).and_then(|d| decode_dds(&name, &d)) {
        Ok(t) => {
            s.textures.push(t);
            s.textures.len() - 1
        }
        Err(e) => {
            eprintln!("texture {name}: {e:#}");
            0
        }
    }
}

pub fn decode_dds(name: &str, data: &[u8]) -> Result<TextureData> {
    use ddsfile::{D3DFormat, Dds};
    let dds = Dds::read(data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let (w, h) = (dds.get_width(), dds.get_height());
    let mips = dds.get_num_mipmap_levels().max(1);
    let d3d = dds.get_d3d_format();
    let (format, block) = match d3d {
        Some(D3DFormat::DXT1) => (TexFormat::Bc1, 8),
        Some(D3DFormat::DXT3) => (TexFormat::Bc2, 16),
        Some(D3DFormat::DXT5) => (TexFormat::Bc3, 16),
        _ => (TexFormat::Rgba8, 0),
    };
    let data = dds.get_data(0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut out = Vec::new();
    let mut off = 0usize;
    for level in 0..mips {
        let (lw, lh) = ((w >> level).max(1) as usize, (h >> level).max(1) as usize);
        if block > 0 {
            let size = lw.div_ceil(4) * lh.div_ceil(4) * block;
            let Some(b) = data.get(off..off + size) else { break };
            out.push(b.to_vec());
            off += size;
        } else {
            let bpp = dds.get_bits_per_pixel().context("pixel size")? as usize / 8;
            let size = lw * lh * bpp;
            let Some(b) = data.get(off..off + size) else { break };
            out.push(to_rgba(&dds, b, bpp)?);
            // Uncompressed: one level is enough for the viewer.
            break;
        }
    }
    if out.is_empty() {
        bail!("no texture data");
    }
    // Block formats need sizes that are whole blocks for every kept level.
    if block > 0 {
        let keep = out.iter().enumerate().take_while(|(l, _)| (w >> l) % 4 == 0 && (h >> l) % 4 == 0).count().max(1);
        out.truncate(keep);
    }
    Ok(TextureData { name: name.to_owned(), width: w, height: h, format, mips: out })
}

fn to_rgba(dds: &ddsfile::Dds, b: &[u8], bpp: usize) -> Result<Vec<u8>> {
    let pf = &dds.header.spf;
    let masks = (pf.r_bit_mask.unwrap_or(0), pf.g_bit_mask.unwrap_or(0), pf.b_bit_mask.unwrap_or(0), pf.a_bit_mask.unwrap_or(0));
    let chan = |v: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 255;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        (((v & mask) >> shift) * 255 / max) as u8
    };
    let mut out = Vec::with_capacity(b.len() / bpp * 4);
    for px in b.chunks_exact(bpp) {
        let mut v = 0u32;
        for (k, &byte) in px.iter().enumerate() {
            v |= (byte as u32) << (8 * k);
        }
        out.extend_from_slice(&[chan(v, masks.0), chan(v, masks.1), chan(v, masks.2), chan(v, masks.3)]);
    }
    Ok(out)
}
