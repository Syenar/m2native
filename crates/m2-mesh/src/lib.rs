//! Reader for Majesty 2 `.mesh` files.
//!
//! Traced with REA in render.dll (symbols from its export table):
//!
//! * `eMeshContainer` constructor (0x10023d50, mesh_serialize.cpp) reads
//!   `"PMSH"`, `"MTBL"`, an `i32` count, then for each mesh a string name and
//!   a `u32` offset. Offsets count from the end of the table; each mesh runs
//!   to the next offset, the last one to the end of the file.
//! * The writer (0x100238e0) shows each mesh blob starts with `"MESH"` and a
//!   four-byte kind, `"PM01"` for `ePolyMesh`.
//! * `eMesh::Load` (0x10022af0) then reads tagged chunks until the end of the
//!   blob, with no chunk sizes. `ePolyMesh::LoadChunk` (0x10028370) knows
//!   `BNDS`, `SUBM`, `VERT`, `INDX` and `SKIN`; anything else is an error.
//! * `eSubMesh::Load` (0x1002add0) and `VertexSizeByFormat` (0x1004e140), with
//!   the vertex declaration builder (0x1004e220), give the vertex layout.
//!
//! * Map meshes use kind `"BM01"` (`xBigMesh::eBigMesh`, scene.dll).
//!   `eBigMesh::LoadChunk` (0x1003a1a0) knows `BNDS`, `BSUB` (submesh:
//!   `u16` format, `u32` first triangle, `u32` triangle count, material
//!   name; `eSubMesh::Load` 0x10039d20), `VERT`, `IND4` (`u32` indices),
//!   `BAS2` (48-byte basis), `InfG` (grid rectangle, two floats and a `u16`
//!   cell table) and `MTLS` (an embedded SDL material library). Its `INDX`
//!   handler reads nothing.
//!
//! Strings are a `u8` length followed by that many bytes (`eStream::GetString`).

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MeshError {
    #[error("unexpected end of data at offset {0}")]
    Eof(usize),
    #[error("bad magic at offset {at}: expected {expected}, found {found:?}")]
    Magic { at: usize, expected: &'static str, found: String },
    #[error("unknown chunk {tag:?} at offset {at}")]
    UnknownChunk { at: usize, tag: String },
    #[error("unsupported mesh kind {0:?}")]
    Kind(String),
    #[error("invalid mesh: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, MeshError>;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }
    fn eos(&self) -> bool {
        self.pos >= self.data.len()
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or(MeshError::Eof(self.pos))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn tag(&mut self) -> Result<[u8; 4]> {
        Ok(self.bytes(4)?.try_into().unwrap())
    }
    fn expect(&mut self, magic: &'static str) -> Result<()> {
        let at = self.pos;
        let t = self.tag()?;
        if &t != magic.as_bytes() {
            return Err(MeshError::Magic { at, expected: magic, found: String::from_utf8_lossy(&t).into() });
        }
        Ok(())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        Ok(self.bytes(n)?.iter().map(|&b| b as char).collect())
    }
}

/// Vertex format bits, as `VertexSizeByFormat` and the declaration builder
/// read them.
pub mod fvf {
    pub const POSITION: u16 = 0x001;
    pub const NORMAL: u16 = 0x002;
    pub const COLOR0: u16 = 0x004;
    pub const COLOR1: u16 = 0x008;
    /// Number of 2D texture coordinate sets, bits 4..7.
    pub const TEXCOORD_SHIFT: u16 = 4;
    pub const TANGENT: u16 = 0x100;
    /// Number of blend weights, bits 9..10; blend indices follow them.
    pub const WEIGHTS_SHIFT: u16 = 9;
}

/// Byte offsets of each vertex element within one vertex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VertexLayout {
    pub position: Option<usize>,
    /// Offset and count of float blend weights.
    pub weights: Option<(usize, usize)>,
    /// Four `u8` bone indices into the submesh's bone palette.
    pub bone_indices: Option<usize>,
    pub normal: Option<usize>,
    pub color0: Option<usize>,
    pub color1: Option<usize>,
    /// Offset of the first texcoord set and the number of sets (float2 each).
    pub texcoords: (usize, usize),
    /// float4: xyz and handedness.
    pub tangent: Option<usize>,
    pub size: usize,
}

impl VertexLayout {
    /// Element order from the declaration builder at render.dll 0x1004e220.
    pub fn from_format(f: u16) -> Self {
        let mut l = VertexLayout::default();
        let mut o = 0;
        if f & fvf::POSITION != 0 {
            l.position = Some(o);
            o += 12;
        }
        let w = ((f >> fvf::WEIGHTS_SHIFT) & 3) as usize;
        if w != 0 {
            l.weights = Some((o, w));
            o += 4 * w;
            l.bone_indices = Some(o);
            o += 4;
        }
        if f & fvf::NORMAL != 0 {
            l.normal = Some(o);
            o += 12;
        }
        if f & fvf::COLOR0 != 0 {
            l.color0 = Some(o);
            o += 4;
        }
        if f & fvf::COLOR1 != 0 {
            l.color1 = Some(o);
            o += 4;
        }
        let t = ((f >> fvf::TEXCOORD_SHIFT) & 0xf) as usize;
        l.texcoords = (o, t);
        o += 8 * t;
        if f & fvf::TANGENT != 0 {
            l.tangent = Some(o);
            o += 16;
        }
        l.size = o;
        l
    }
}

/// One draw range with one material.
#[derive(Debug, Clone)]
pub struct SubMesh {
    pub format: u16,
    /// Range in the index buffer, counted in triangles.
    pub first_triangle: u32,
    pub triangle_count: u32,
    /// Range in the vertex buffer (the whole buffer for map meshes).
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub flags: u8,
    pub reserved: u8,
    /// Bones this submesh uses (present when `flags & 2`); vertex bone
    /// indices point into this list, whose entries index `Mesh::bones`.
    pub bone_palette: Vec<u8>,
    /// Material name in the model's `.material` library.
    pub material: String,
}

#[derive(Debug, Clone)]
pub struct Mesh {
    pub name: String,
    pub kind: [u8; 4],
    /// Bounding box: min xyz, max xyz.
    pub bounds: [f32; 6],
    pub submeshes: Vec<SubMesh>,
    pub vertex_count: u32,
    /// Bytes per vertex in `vertices` (the largest format among submeshes).
    pub stride: u16,
    pub vertex_extra: u16,
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    /// Bone names (from `SKIN`), for skinned meshes.
    pub bones: Vec<String>,
    /// Map meshes: placement basis (`BAS2`, 12 floats).
    pub basis: Option<[f32; 12]>,
    /// Map meshes: grid info (`InfG`).
    pub grid: Option<Grid>,
    /// Map meshes: embedded SDL material library (`MTLS`).
    pub materials: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Grid {
    pub rect: [i32; 4],
    pub params: [f32; 2],
    pub cells: Vec<u16>,
}

impl Mesh {
    pub fn vertex(&self, i: usize) -> &[u8] {
        let s = self.stride as usize;
        &self.vertices[i * s..(i + 1) * s]
    }

    /// Read a float vector at a byte offset inside vertex `i`.
    pub fn floats<const N: usize>(&self, i: usize, offset: usize) -> [f32; N] {
        let v = self.vertex(i);
        std::array::from_fn(|k| f32::from_le_bytes(v[offset + 4 * k..offset + 4 * k + 4].try_into().unwrap()))
    }

    /// Triangles of a submesh as vertex indices into the whole buffer.
    pub fn triangles(&self, sm: &SubMesh) -> impl Iterator<Item = [u32; 3]> + '_ {
        let a = sm.first_triangle as usize * 3;
        let b = a + sm.triangle_count as usize * 3;
        self.indices[a.min(self.indices.len())..b.min(self.indices.len())]
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
    }

    fn check(&self) -> Result<()> {
        let inv = |m: String| Err(MeshError::Invalid(format!("{}: {m}", self.name)));
        if self.vertices.len() != self.vertex_count as usize * self.stride as usize {
            return inv("vertex buffer size".into());
        }
        for sm in &self.submeshes {
            let l = VertexLayout::from_format(sm.format);
            if l.size > self.stride as usize {
                return inv(format!("format {:#x} is wider than the stride {}", sm.format, self.stride));
            }
            if (sm.first_triangle as usize + sm.triangle_count as usize) * 3 > self.indices.len() {
                return inv(format!("submesh {} triangles past the index buffer", sm.material));
            }
            if sm.first_vertex + sm.vertex_count > self.vertex_count {
                return inv(format!("submesh {} vertices past the vertex buffer", sm.material));
            }
            let (lo, hi) = (sm.first_vertex, sm.first_vertex + sm.vertex_count);
            if let Some(t) = self.triangles(sm).flatten().find(|&i| i < lo || i >= hi) {
                return inv(format!("submesh {} index {t} outside its vertex range {lo}..{hi}", sm.material));
            }
        }
        Ok(())
    }
}

/// A `.mesh` file: named meshes (usually one per level of detail).
#[derive(Debug, Clone)]
pub struct MeshFile {
    pub meshes: Vec<Mesh>,
}

pub fn parse(data: &[u8]) -> Result<MeshFile> {
    let mut r = Reader::new(data);
    r.expect("PMSH")?;
    r.expect("MTBL")?;
    let n = r.u32()? as usize;
    if n > 4096 {
        return Err(MeshError::Invalid(format!("{n} meshes in table")));
    }
    let mut table = Vec::with_capacity(n);
    for _ in 0..n {
        let name = r.string()?;
        let off = r.u32()? as usize;
        table.push((name, off));
    }
    let base = r.pos;
    let mut meshes = Vec::with_capacity(n);
    for (i, (name, off)) in table.iter().enumerate() {
        let start = base + off;
        let end = table.get(i + 1).map_or(data.len(), |t| base + t.1);
        if start > end || end > data.len() {
            return Err(MeshError::Invalid(format!("mesh {name} range {start}..{end}")));
        }
        let m = parse_mesh(name, &data[start..end]).map_err(|e| match e {
            MeshError::Eof(p) => MeshError::Eof(start + p),
            other => other,
        })?;
        m.check()?;
        meshes.push(m);
    }
    Ok(MeshFile { meshes })
}

fn parse_mesh(name: &str, data: &[u8]) -> Result<Mesh> {
    let mut r = Reader::new(data);
    r.expect("MESH")?;
    let kind = r.tag()?;
    let big = match &kind {
        b"PM01" => false,
        b"BM01" => true,
        _ => return Err(MeshError::Kind(String::from_utf8_lossy(&kind).into())),
    };
    let mut m = Mesh {
        name: name.to_owned(),
        kind,
        bounds: [0.0; 6],
        submeshes: Vec::new(),
        vertex_count: 0,
        stride: 0,
        vertex_extra: 0,
        vertices: Vec::new(),
        indices: Vec::new(),
        bones: Vec::new(),
        basis: None,
        grid: None,
        materials: None,
    };
    while !r.eos() {

        let at = r.pos;
        match &r.tag()? {
            b"BNDS" => {
                for k in 0..6 {
                    m.bounds[k] = r.f32()?;
                }
            }
            b"BSUB" if big => {
                let format = r.u16()?;
                let first_triangle = r.u32()?;
                let triangle_count = r.u32()?;
                let material = r.string()?;
                m.submeshes.push(SubMesh {
                    format,
                    first_triangle,
                    triangle_count,
                    first_vertex: 0,
                    vertex_count: 0,
                    flags: 0,
                    reserved: 0,
                    bone_palette: Vec::new(),
                    material,
                });
            }
            b"BAS2" if big => {
                let mut b = [0f32; 12];
                for v in &mut b {
                    *v = r.f32()?;
                }
                m.basis = Some(b);
            }
            b"IND4" if big => {
                let n = r.u32()? as usize;
                m.indices = r.bytes(n.checked_mul(4).ok_or(MeshError::Eof(r.pos))?)?
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
            }
            b"InfG" if big => {
                let mut rect = [0i32; 4];
                for v in &mut rect {
                    *v = r.u32()? as i32;
                }
                let params = [r.f32()?, r.f32()?];
                let n = r.u32()? as usize;
                let cells = r.bytes(n.checked_mul(2).ok_or(MeshError::Eof(r.pos))?)?
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                m.grid = Some(Grid { rect, params, cells });
            }
            b"MTLS" if big => {
                let n = r.u32()? as usize;
                m.materials = Some(r.bytes(n)?.to_vec());
            }
            b"INDX" if big => {}
            b"SUBM" if !big => {
                let format = r.u16()?;
                let first_triangle = r.u16()? as u32;
                let triangle_count = r.u16()? as u32;
                let first_vertex = r.u16()? as u32;
                let vertex_count = r.u16()? as u32;
                let flags = r.u8()?;
                let reserved = r.u8()?;
                let bone_palette = if flags & 2 != 0 {
                    let k = r.u8()? as usize;
                    r.bytes(k)?.to_vec()
                } else {
                    Vec::new()
                };
                let material = r.string()?;
                m.submeshes.push(SubMesh {
                    format,
                    first_triangle,
                    triangle_count,
                    first_vertex,
                    vertex_count,
                    flags,
                    reserved,
                    bone_palette,
                    material,
                });
            }
            b"VERT" => {
                m.vertex_count = r.u32()?;
                m.stride = r.u16()?;
                m.vertex_extra = r.u16()?;
                m.vertices = r.bytes(m.vertex_count as usize * m.stride as usize)?.to_vec();
            }
            b"INDX" => {
                let n = r.u32()? as usize;
                m.indices = r.bytes(n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as u32).collect();
            }
            b"SKIN" if !big => {
                let n = r.u32()? as usize;
                for _ in 0..n {
                    m.bones.push(r.string()?);
                }
            }
            t => return Err(MeshError::UnknownChunk { at, tag: String::from_utf8_lossy(t).into() }),
        }
    }
    if big {
        for sm in &mut m.submeshes {
            sm.vertex_count = m.vertex_count;
        }
    }
    Ok(m)
}
