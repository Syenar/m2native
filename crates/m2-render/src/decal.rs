//! Ground decals: roads, building footprints, beaches and puddles that a
//! `{view decal {Sprite ...}}` projects onto the land (scene.dll
//! `eDecalView::Cast` 0x1002d1d0 and its static mesh builder 0x1002cb40).
//!
//! The sprite quad is laid flat in a frame at the owner's position, turned
//! to its heading; the land triangles under it are clipped to the quad in
//! the ground plane and keep their own positions and normals, and every
//! point gets the texture coordinate of the quad above it (a planar
//! projection, the UV matrix of 0x1002bca0). See docs/render/land.md.

use crate::vertex::Vertex;
use m2_sdl::{Node, Value};
use m2_vfs::Vfs;
use m2_world::Matrix34;
use std::collections::HashMap;

/// Metres per texture pixel: sprites load with flag 0x200, which scales
/// positions by 0.05 (`eRenderInfo::Init` render.dll 0x100151b0).
pub const PIXEL_SIZE: f32 = 0.05;
/// `r_stampResolutionScale` (scene.dll, set up at 0x101105c0; no config
/// changes it): the size factor of a decal whose sprite has no scale channel
/// (`ResolutionScaledMatrix` 0x1002bc00).
pub const STAMP_RESOLUTION_SCALE: f32 = 0.585_937_5;

/// FX channel names in index order (render.dll table 0x100657b8), matched
/// without case: `{Visibility 0.9}`, `{PreScaleX 0.5}`...
pub const CHANNELS: [&str; 18] = [
    "light",
    "redlight",
    "greenlight",
    "bluelight",
    "visibility",
    "prescalex",
    "prescaley",
    "scale",
    "scalex",
    "scaley",
    "preturn",
    "turn",
    "preshiftx",
    "preshifty",
    "preshiftz",
    "shiftx",
    "shifty",
    "shiftz",
];

/// Constant FX channels of a sprite (`eFXAnimator`): `values[i]` belongs
/// to `CHANNELS[i]`; bit `i` of `present` is set when the sprite names it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Channels {
    pub values: [f32; 18],
    pub present: u32,
}

impl Default for Channels {
    fn default() -> Self {
        let mut values = [0.0; 18];
        values[..10].fill(1.0);
        Channels { values, present: 0 }
    }
}

impl Channels {
    pub fn has(&self, i: usize) -> bool {
        self.present & (1 << i) != 0
    }

    /// Any of prescalex..scaley (animator flag 4, `AddFunctional` 0x10019300).
    pub fn has_scale(&self) -> bool {
        self.present & 0x3e0 != 0
    }

    /// The sprite-plane part of `eFXAnimator::GetMatrix` (0x10018860): rows
    /// x, y and the translation of `p * PreScale * PreTurn + PreShift`, then
    /// `* Scale * Turn + Shift`. Turns are in radians as stored.
    pub fn matrix(&self) -> [[f32; 2]; 3] {
        let mut m = [[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]];
        let v = &self.values;
        let col = |m: &mut [[f32; 2]; 3], c: usize, s: f32| m.iter_mut().for_each(|r| r[c] *= s);
        let turn = |m: &mut [[f32; 2]; 3], a: f32| {
            let (s, c) = a.sin_cos();
            m.iter_mut().for_each(|r| *r = [r[0] * c - r[1] * s, r[0] * s + r[1] * c]);
        };
        if self.has(5) {
            col(&mut m, 0, v[5]);
        }
        if self.has(6) {
            col(&mut m, 1, v[6]);
        }
        if self.has(10) {
            turn(&mut m, v[10]);
        }
        for k in 0..2 {
            if self.has(12 + k) {
                m[2][k] += v[12 + k];
            }
        }
        if self.has(7) {
            col(&mut m, 0, v[7]);
            col(&mut m, 1, v[7]);
        } else {
            if self.has(8) {
                col(&mut m, 0, v[8]);
            }
            if self.has(9) {
                col(&mut m, 1, v[9]);
            }
        }
        if self.has(11) {
            turn(&mut m, v[11]);
        }
        for k in 0..2 {
            if self.has(15 + k) {
                m[2][k] += v[15 + k];
            }
        }
        m
    }

    /// The animator colour as the decal's texture factor (`eFXAnimator::Update`
    /// 0x10018cc0): rgb = the colour channel or 1, times `light`; alpha =
    /// `visibility`. Channel values taken as 0..1 (provisional).
    pub fn color(&self) -> [f32; 4] {
        let v = &self.values;
        [v[0] * v[1], v[0] * v[2], v[0] * v[3], v[4]]
    }
}

/// A `{view decal {Sprite ...}}` of an entity definition.
#[derive(Debug, Clone, PartialEq)]
pub struct DecalDef {
    /// The `.def` it was read from.
    pub path: String,
    /// Diffuse texture (VFS `.dds` path).
    pub texture: String,
    /// `{Axis x y}` of the diffuse, in texture pixels: the point of the
    /// image that sits on the owner (0, 0 when absent).
    pub axis: [i32; 2],
    /// `{material CLASS ...}`: `simple`, `bump`...
    pub class: String,
    /// The material's other textures by key (`specular`, `bump`, `diffuse1`,
    /// `envmap`, `mask`), as VFS `.dds` paths.
    pub textures: Vec<(String, String)>,
    /// The material's `{color "r g b a"}`.
    pub color: Option<[u8; 4]>,
    /// The material's `{Blend X}`, lower case.
    pub blend: Option<String>,
    /// The `{material ...}` node as written.
    pub material: Node,
    pub channels: Channels,
    /// `{offset x y z}` of the view, added to the owner position unturned.
    pub offset: [f32; 3],
    /// Turn with the owner's heading: a view flag the ctor (0x1002c170) sets;
    /// taken as cleared by `{use_direction 0}` (no shipped def does that).
    pub use_direction: bool,
    /// Scale with the owner's scale; the same kind of flag as `use_direction`.
    pub use_scale: bool,
    /// `{layer X}` of the view, lower case.
    pub layer: Option<String>,
    /// `{"decal/bias" N}`: a group key inside the layer, not a depth offset.
    pub bias: u8,
}

/// Read the decal view of `def_path`; `None` when it has none.
pub fn from_def(vfs: &Vfs, def_path: &str) -> Option<DecalDef> {
    let path = m2_vfs::normalize(def_path);
    let doc = m2_sdl::parse(&vfs.read(&path).ok()?).ok()?;
    DecalDef::parse(&doc, &path)
}

impl DecalDef {
    /// The decal view of a parsed `.def` (`eDecalView::LoadIt` 0x1001a060,
    /// `eSpriteView::LoadLocal` 0x10034270, `xSprite::Load` render.dll
    /// 0x10012c50); textures resolve against the folder of `def_path`.
    pub fn parse(doc: &m2_sdl::Document, def_path: &str) -> Option<DecalDef> {
        let dir = def_path.rsplit_once('/').map_or("", |p| p.0);
        let entity = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("entity"))?;
        let view = find(entity, &|n| n.name.eq_ignore_ascii_case("view") && word(n, 0).is_some_and(|w| w.eq_ignore_ascii_case("decal")))?;
        let sprite = view.child("sprite")?;
        let material = sprite.child("material")?;
        let diffuse = material.child("diffuse")?;
        let texture = crate::grass::texture_path(diffuse.value(0)?.as_str()?, dir);
        let axis = diffuse.child("axis").map(floats).filter(|f| f.len() >= 2).map_or([0, 0], |f| [f[0] as i32, f[1] as i32]);
        let mut textures = Vec::new();
        for c in material.children() {
            let key = c.name.to_ascii_lowercase();
            if matches!(key.as_str(), "diffuse1" | "bump" | "specular" | "envmap" | "mask") {
                if let Some(t) = c.value(0).and_then(Value::as_str) {
                    textures.push((key, crate::grass::texture_path(t, dir)));
                }
            }
        }
        let color = material.child("color").and_then(|c| {
            let v: Vec<f64> = match c.value(0) {
                Some(Value::Str(s)) => s.split_whitespace().filter_map(|t| t.parse().ok()).collect(),
                _ => c.values().filter_map(Value::as_f64).collect(),
            };
            (v.len() >= 3).then(|| [v[0], v[1], v[2], v.get(3).copied().unwrap_or(255.0)].map(|x| x.clamp(0.0, 255.0) as u8))
        });
        let mut channels = Channels::default();
        for c in sprite.children() {
            if let Some(i) = CHANNELS.iter().position(|n| c.name.eq_ignore_ascii_case(n)) {
                // A constant; a functional channel keeps its first number.
                if let Some(v) = find_number(c) {
                    channels.values[i] = v;
                    channels.present |= 1 << i;
                }
            }
        }
        let offset = view.child("offset").map(floats).filter(|f| f.len() >= 3).map_or([0.0; 3], |f| [f[0], f[1], f[2]]);
        let bias = find(entity, &|n| n.name.eq_ignore_ascii_case("decal/bias"))
            .and_then(|n| n.value(0))
            .or_else(|| find(entity, &|n| n.name.eq_ignore_ascii_case("decal")).and_then(|n| n.child("bias")).and_then(|n| n.value(0)))
            .and_then(Value::as_f64)
            .map_or(0, |b| b.clamp(0.0, 255.0) as u8);
        Some(DecalDef {
            path: def_path.to_owned(),
            texture,
            axis,
            class: word(material, 0).unwrap_or("simple").to_ascii_lowercase(),
            textures,
            color,
            blend: material.child("blend").and_then(|b| word(b, 0)).map(str::to_ascii_lowercase),
            material: material.clone(),
            channels,
            offset,
            use_direction: view.child("use_direction").is_none_or(flag),
            use_scale: view.child("use_scale").is_none_or(flag),
            layer: view.child("layer").and_then(|l| word(l, 0)).map(str::to_ascii_lowercase),
            bias,
        })
    }

    /// Size factor of the sprite: [`STAMP_RESOLUTION_SCALE`] unless a scale
    /// channel is present.
    pub fn resolution_scale(&self) -> f32 {
        if self.channels.has_scale() {
            1.0
        } else {
            STAMP_RESOLUTION_SCALE
        }
    }

    /// The decal's colour factor: the animator colour (alpha = Visibility).
    /// The game multiplies in the owner's colour (white for map entities),
    /// keeps it as the decal primitive's tFactor and, for static decals,
    /// writes it into every vertex colour (GroupMeshUpdate flags 0x200 |
    /// 0x400, render.dll 0x1002bc90) and draws the group without TFACTOR, so
    /// it applies exactly once: as TFACTOR over [`project`]'s white vertices,
    /// or written into their colour.
    pub fn tfactor(&self) -> [f32; 4] {
        self.channels.color()
    }

    /// World corners of the quad in sprite vertex order (pixel corners
    /// (0, 0), (0, h), (w, 0), (w, h)), at the frame height; `None` for an
    /// empty texture or a degenerate quad.
    pub fn quad(&self, owner: &Matrix34, texture_size: [u32; 2]) -> Option<[[f32; 3]; 4]> {
        Projector::new(self, owner, texture_size).map(|p| p.corners.map(|c| [c[0], c[1], p.pos[2]]))
    }
}

/// Where the quad lies and how a world point maps to the texture.
struct Projector {
    /// Frame row x (heading and scale) and origin.
    x: [f32; 2],
    pos: [f32; 3],
    /// Inverse of the frame rows.
    inv: [[f32; 2]; 2],
    /// Quad corners in world xy, sprite vertex order.
    corners: [[f32; 2]; 4],
    /// FX matrix and its linear inverse.
    fx: [[f32; 2]; 3],
    fx_inv: [[f32; 2]; 2],
    /// Metres per pixel in the frame (0.05 times the resolution scale).
    unit: f32,
    axis: [f32; 2],
    size: [f32; 2],
}

impl Projector {
    fn new(decal: &DecalDef, owner: &Matrix34, texture_size: [u32; 2]) -> Option<Projector> {
        let size = texture_size.map(|s| s as f32);
        if size[0] <= 0.0 || size[1] <= 0.0 {
            return None;
        }
        // Frame F of Cast: the owner position plus offset, turned to the
        // owner's heading and scaled by its row 0.
        let r0 = owner.rows[0];
        let (mut x, mut y) = ([1.0f32, 0.0], [0.0f32, 1.0]);
        if decal.use_direction {
            let (s, c) = r0[1].atan2(r0[0]).sin_cos();
            (x, y) = ([c, s], [-s, c]);
        }
        if decal.use_scale {
            let k = (r0[0] * r0[0] + r0[1] * r0[1] + r0[2] * r0[2]).sqrt();
            (x, y) = (x.map(|v| v * k), y.map(|v| v * k));
        }
        let pos = [0, 1, 2].map(|k| owner.pos[k] + decal.offset[k]);
        let det = x[0] * y[1] - x[1] * y[0];
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = [[y[1] / det, -x[1] / det], [-y[0] / det, x[0] / det]];
        let fx = decal.channels.matrix();
        let fdet = fx[0][0] * fx[1][1] - fx[0][1] * fx[1][0];
        if fdet.abs() < 1e-12 {
            return None;
        }
        let fx_inv = [[fx[1][1] / fdet, -fx[0][1] / fdet], [-fx[1][0] / fdet, fx[0][0] / fdet]];
        let k = decal.resolution_scale();
        let axis = decal.axis.map(|a| a as f32);
        // Sprite vertices: pixel corner minus axis, times 0.05, through the
        // FX matrix, times the resolution scale (ResolutionScaledMatrix).
        let corner = |px: f32, py: f32| {
            let q = [(px - axis[0]) * PIXEL_SIZE, (py - axis[1]) * PIXEL_SIZE];
            let l = [0, 1].map(|c| (q[0] * fx[0][c] + q[1] * fx[1][c] + fx[2][c]) * k);
            [0, 1].map(|c| pos[c] + l[0] * x[c] + l[1] * y[c])
        };
        let corners = [corner(0.0, 0.0), corner(0.0, size[1]), corner(size[0], 0.0), corner(size[0], size[1])];
        // A degenerate quad (an edge shorter than 1e-5) draws nothing.
        let edge = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
        if edge(corners[0], corners[1]) < 1e-10 || edge(corners[0], corners[2]) < 1e-10 {
            return None;
        }
        Some(Projector { x, pos, inv, corners, fx, fx_inv, unit: PIXEL_SIZE * k, axis, size })
    }

    /// Texture coordinates of a world point: inverse frame, then the UV
    /// matrix of 0x1002bca0 (divide by 0.05 * scale, inverse FX matrix,
    /// add the axis, divide by the texture size). v runs along the frame's y.
    fn uv(&self, p: [f32; 3]) -> [f32; 2] {
        let d = [p[0] - self.pos[0], p[1] - self.pos[1]];
        let l = [0, 1].map(|c| d[0] * self.inv[0][c] + d[1] * self.inv[1][c]);
        let q = [0, 1].map(|c| l[c] / self.unit - self.fx[2][c]);
        let px = [0, 1].map(|c| q[0] * self.fx_inv[0][c] + q[1] * self.fx_inv[1][c] + self.axis[c]);
        [px[0] / self.size[0], px[1] / self.size[1]]
    }

    /// The decal's x direction on the ground, for bump tangents.
    fn tangent(&self) -> [f32; 4] {
        let l = (self.x[0] * self.x[0] + self.x[1] * self.x[1]).sqrt();
        [self.x[0] / l, self.x[1] / l, 0.0, -1.0]
    }
}

/// World-space land triangles with a grid over the ground plane for box
/// queries (the decal targets `ePolygonsInRange::Gather` walks).
#[derive(Debug, Clone, Default)]
pub struct LandTriangles {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    origin: [f32; 2],
    cell: f32,
    dims: [usize; 2],
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl LandTriangles {
    /// Triangles of `indices` (three per triangle) over `positions`; a
    /// triangle with an index out of range is left out. `normals` are per
    /// position; where one is missing the face normal is used.
    pub fn new(positions: &[[f32; 3]], normals: &[[f32; 3]], indices: &[u32]) -> Self {
        let n = positions.len() as u32;
        let triangles: Vec<[u32; 3]> = indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).filter(|t| t.iter().all(|&i| i < n)).collect();
        let mut s = LandTriangles { positions: positions.to_vec(), normals: normals.to_vec(), triangles, ..Default::default() };
        if s.triangles.is_empty() {
            return s;
        }
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in positions {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let ext = [hi[0] - lo[0], hi[1] - lo[1]];
        s.cell = 8.0f32.max((ext[0] * ext[1] / (1 << 20) as f32).sqrt());
        s.origin = lo;
        s.dims = ext.map(|e| ((e / s.cell) as usize + 1).min(4096));
        let mut counts = vec![0u32; s.dims[0] * s.dims[1] + 1];
        for pass in 0..2 {
            if pass == 1 {
                let mut sum = 0;
                for c in counts.iter_mut() {
                    let v = *c;
                    *c = sum;
                    sum += v;
                }
                s.starts = counts.clone();
                s.items = vec![0; sum as usize];
            }
            for (ti, t) in s.triangles.iter().enumerate() {
                let (a, b) = s.tri_cells(t);
                for cy in a[1]..=b[1] {
                    for cx in a[0]..=b[0] {
                        let c = cy * s.dims[0] + cx;
                        if pass == 0 {
                            counts[c] += 1;
                        } else {
                            s.items[counts[c] as usize] = ti as u32;
                            counts[c] += 1;
                        }
                    }
                }
            }
        }
        s
    }

    pub fn len(&self) -> usize {
        self.triangles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    fn cell_of(&self, p: [f32; 2]) -> [usize; 2] {
        [0, 1].map(|k| (((p[k] - self.origin[k]) / self.cell).max(0.0) as usize).min(self.dims[k] - 1))
    }

    fn tri_cells(&self, t: &[u32; 3]) -> ([usize; 2], [usize; 2]) {
        let p = t.map(|i| self.positions[i as usize]);
        let lo = [0, 1].map(|k| p[0][k].min(p[1][k]).min(p[2][k]));
        let hi = [0, 1].map(|k| p[0][k].max(p[1][k]).max(p[2][k]));
        (self.cell_of(lo), self.cell_of(hi))
    }

    /// Indices of the triangles whose ground-plane box meets `[lo, hi]`.
    pub fn query(&self, lo: [f32; 2], hi: [f32; 2]) -> Vec<u32> {
        let mut out = Vec::new();
        if self.triangles.is_empty() {
            return out;
        }
        let (a, b) = (self.cell_of(lo), self.cell_of(hi));
        for cy in a[1]..=b[1] {
            for cx in a[0]..=b[0] {
                let c = cy * self.dims[0] + cx;
                out.extend_from_slice(&self.items[self.starts[c] as usize..self.starts[c + 1] as usize]);
            }
        }
        out.sort_unstable();
        out.dedup();
        out.retain(|&t| {
            let p = self.triangles[t as usize].map(|i| self.positions[i as usize]);
            (0..2).all(|k| p[0][k].min(p[1][k]).min(p[2][k]) <= hi[k] && p[0][k].max(p[1][k]).max(p[2][k]) >= lo[k])
        });
        out
    }

    fn normal(&self, t: &[u32; 3], k: usize) -> [f32; 3] {
        match self.normals.get(t[k] as usize) {
            Some(n) => *n,
            None => {
                let p = t.map(|i| self.positions[i as usize]);
                let (u, v) = ([0, 1, 2].map(|c| p[1][c] - p[0][c]), [0, 1, 2].map(|c| p[2][c] - p[0][c]));
                normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
            }
        }
    }
}

/// Project `decal`, owned by an entity at `owner`, onto `land`, with the
/// diffuse texture `texture_size` pixels large. Returns world-space
/// vertices (land position and interpolated land normal, planar `uv`,
/// white colour: see [`DecalDef::tfactor`], tangent along the decal's x
/// with w = -1 as the builder stores it) and triangles with the land's
/// winding.
///
/// As the static builder 0x1002cb40: land triangles whose box meets the
/// quad's, except those standing vertical in the ground plane, are clipped
/// to the quad there (eSlicer::Process render.dll 0x10025360, which shares
/// the vertices of the pieces; here they are welded).
pub fn project(land: &LandTriangles, decal: &DecalDef, owner: &Matrix34, texture_size: [u32; 2]) -> (Vec<Vertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let Some(pr) = Projector::new(decal, owner, texture_size) else { return (vertices, indices) };
    // The clip polygon: corners v0, v1, v3, v2.
    let poly = [pr.corners[0], pr.corners[1], pr.corners[3], pr.corners[2]];
    let area: f32 = (0..4).map(|i| cross2(poly[i], poly[(i + 1) % 4])).sum();
    let side = if area >= 0.0 { 1.0 } else { -1.0 };
    let lo = [0, 1].map(|k| poly.iter().map(|p| p[k]).fold(f32::MAX, f32::min));
    let hi = [0, 1].map(|k| poly.iter().map(|p| p[k]).fold(f32::MIN, f32::max));
    let tangent = pr.tangent();
    let mut weld: HashMap<[i64; 3], u32> = HashMap::new();
    let (mut a, mut b): (Vec<Clip>, Vec<Clip>) = (Vec::new(), Vec::new());
    for ti in land.query(lo, hi) {
        let t = land.triangles[ti as usize];
        let p = t.map(|i| land.positions[i as usize]);
        // Vertical in the ground plane: the two edges from p0 are parallel.
        let dir = |q: [f32; 3]| {
            let d = [q[0] - p[0][0], q[1] - p[0][1]];
            let l = d[0] * d[0] + d[1] * d[1];
            if l <= 1e-5 {
                [1.0, 0.0]
            } else {
                d.map(|v| v / l.sqrt())
            }
        };
        let (e1, e2) = (dir(p[2]), dir(p[1]));
        if ((e1[0] * e2[0] + e1[1] * e2[1]).abs() - 1.0).abs() <= 1e-5 {
            continue;
        }
        a.clear();
        a.extend((0..3).map(|k| {
            let mut w = [0.0; 3];
            w[k] = 1.0;
            Clip { p: [p[k][0], p[k][1]], w }
        }));
        for i in 0..4 {
            clip(&a, &mut b, poly[i], poly[(i + 1) % 4], side);
            std::mem::swap(&mut a, &mut b);
            if a.len() < 3 {
                break;
            }
        }
        if a.len() < 3 {
            continue;
        }
        let n = [0, 1, 2].map(|k| land.normal(&t, k));
        let mut ids = Vec::with_capacity(a.len());
        for c in &a {
            let pos = [0, 1, 2].map(|k| c.w[0] * p[0][k] + c.w[1] * p[1][k] + c.w[2] * p[2][k]);
            let key = pos.map(|v| (v as f64 * 4096.0).round() as i64);
            let id = *weld.entry(key).or_insert_with(|| {
                let normal = normalize([0, 1, 2].map(|k| c.w[0] * n[0][k] + c.w[1] * n[1][k] + c.w[2] * n[2][k]));
                vertices.push(Vertex { pos, normal, uv: pr.uv(pos), uv1: [0.0; 2], color: [1.0; 4], tangent });
                vertices.len() as u32 - 1
            });
            ids.push((id, c.p));
        }
        for i in 1..ids.len() - 1 {
            let (x, y, z) = (ids[0], ids[i], ids[i + 1]);
            if x.0 == y.0 || y.0 == z.0 || x.0 == z.0 {
                continue;
            }
            let ar = cross2(x.1, y.1) + cross2(y.1, z.1) + cross2(z.1, x.1);
            if ar.abs() < 1e-10 {
                continue;
            }
            indices.extend([x.0, y.0, z.0]);
        }
    }
    (vertices, indices)
}

/// A clipped point in the ground plane with its weights on the source
/// triangle's corners.
#[derive(Clone, Copy)]
struct Clip {
    p: [f32; 2],
    w: [f32; 3],
}

/// One Sutherland-Hodgman step: keep the part of `src` on the inner side of
/// the line a -> b (left when `side` is 1).
fn clip(src: &[Clip], dst: &mut Vec<Clip>, a: [f32; 2], b: [f32; 2], side: f32) {
    dst.clear();
    let e = [b[0] - a[0], b[1] - a[1]];
    let d = |c: &Clip| side * (e[0] * (c.p[1] - a[1]) - e[1] * (c.p[0] - a[0]));
    for i in 0..src.len() {
        let (cur, prev) = (src[i], src[(i + src.len() - 1) % src.len()]);
        let (dc, dp) = (d(&cur), d(&prev));
        if (dc >= 0.0) != (dp >= 0.0) {
            let t = dp / (dp - dc);
            dst.push(Clip {
                p: [0, 1].map(|k| prev.p[k] + t * (cur.p[k] - prev.p[k])),
                w: [0, 1, 2].map(|k| prev.w[k] + t * (cur.w[k] - prev.w[k])),
            });
        }
        if dc >= 0.0 {
            dst.push(cur);
        }
    }
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        v.map(|c| c / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// First node under `n` (itself included, depth first) that `pred` accepts.
fn find<'a>(n: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(n) {
        return Some(n);
    }
    n.children().find_map(|c| find(c, pred))
}

fn word(n: &Node, i: usize) -> Option<&str> {
    n.value(i).and_then(Value::as_str)
}

fn floats(n: &Node) -> Vec<f32> {
    n.values().filter_map(Value::as_f64).map(|v| v as f32).collect()
}

fn find_number(n: &Node) -> Option<f32> {
    n.values().find_map(Value::as_f64).map(|v| v as f32).or_else(|| n.children().find_map(find_number))
}

/// `{flag}` or `{flag 0|1|false|true}`.
fn flag(n: &Node) -> bool {
    match n.value(0) {
        None => true,
        Some(v) => match v.as_f64() {
            Some(x) => x != 0.0,
            None => !v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("off")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROAD: &str = r#"{entity
	{skeleton
		{view decal
			{Sprite
				{material simple {diffuse "road_big" {Axis 128 256}} {Blend blend}}
				{Scale 1.0}
				{Visibility 0.9}
			}
			{orientation normal}
			{layer grounddecal}
			{use_direction}
		}
	}
}"#;

    fn def(src: &str) -> DecalDef {
        let doc = m2_sdl::parse(src.as_bytes()).unwrap();
        DecalDef::parse(&doc, "entity/landscape/stamp/road/road_big.def").unwrap()
    }

    /// Two triangles covering [-100, 100]^2 at height `z`, wound counter-clockwise.
    fn flat(z: f32) -> LandTriangles {
        let p = [[-100.0, -100.0, z], [100.0, -100.0, z], [100.0, 100.0, z], [-100.0, 100.0, z]];
        LandTriangles::new(&p, &[[0.0, 0.0, 1.0]; 4], &[0, 1, 2, 0, 2, 3])
    }

    fn area(v: &[Vertex], i: &[u32]) -> f32 {
        i.chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| v[t[k] as usize].pos);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5
            })
            .sum()
    }

    fn at(x: f32, y: f32, yaw_deg: f32, scale: f32) -> Matrix34 {
        let (s, c) = yaw_deg.to_radians().sin_cos();
        Matrix34 { rows: [[c * scale, s * scale, 0.0], [-s * scale, c * scale, 0.0], [0.0, 0.0, scale]], pos: [x, y, 3.0] }
    }

    #[test]
    fn parses_a_road() {
        let d = def(ROAD);
        assert_eq!(d.texture, "entity/landscape/stamp/road/road_big.dds");
        assert_eq!((d.axis, d.class.as_str(), d.blend.as_deref(), d.layer.as_deref()), ([128, 256], "simple", Some("blend"), Some("grounddecal")));
        assert!(d.use_direction && d.use_scale && d.channels.has_scale());
        assert_eq!((d.tfactor(), d.resolution_scale(), d.bias), ([1.0, 1.0, 1.0, 0.9], 1.0, 0));
    }

    #[test]
    fn covers_the_quad_on_flat_land() {
        let d = def(ROAD);
        let (v, i) = project(&flat(5.0), &d, &at(10.0, -20.0, 0.0, 1.0), [256, 512]);
        // 256 x 512 pixels at 0.05 m, the axis at the image centre.
        assert!((area(&v, &i) - 12.8 * 25.6).abs() < 1e-2, "{}", area(&v, &i));
        for x in &v {
            assert_eq!(x.pos[2], 5.0);
            assert!((-6.4 - 1e-4..=6.4 + 1e-4).contains(&(x.pos[0] - 10.0)) && (-12.8 - 1e-4..=12.8 + 1e-4).contains(&(x.pos[1] + 20.0)));
            let e = [(x.pos[0] - 10.0 + 6.4) / 12.8, (x.pos[1] + 20.0 + 12.8) / 25.6];
            assert!((x.uv[0] - e[0]).abs() < 1e-5 && (x.uv[1] - e[1]).abs() < 1e-5);
            assert_eq!(x.tangent, [1.0, 0.0, 0.0, -1.0]);
        }
        // Counter-clockwise like the land.
        assert!(area(&v, &i) > 0.0);
        let q = d.quad(&at(10.0, -20.0, 0.0, 1.0), [256, 512]).unwrap();
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4);
        assert!(near(q[0], [3.6, -32.8, 3.0]) && near(q[1], [3.6, -7.2, 3.0]) && near(q[3], [16.4, -7.2, 3.0]), "{q:?}");
    }

    #[test]
    fn turns_and_scales_with_the_owner() {
        let d = def(ROAD);
        let (v, i) = project(&flat(0.0), &d, &at(0.0, 0.0, 90.0, 2.0), [256, 512]);
        assert!((area(&v, &i) - 4.0 * 12.8 * 25.6).abs() < 0.05);
        // The sprite's +x now points along world +y.
        for x in &v {
            assert!((x.uv[0] - (x.pos[1] / 25.6 + 0.5)).abs() < 1e-4 && (x.uv[1] - (-x.pos[0] / 51.2 + 0.5)).abs() < 1e-4);
            assert!(x.tangent[0].abs() < 1e-6 && (x.tangent[1] - 1.0).abs() < 1e-6);
        }
        // Without use_direction and use_scale the owner's turn and scale are ignored.
        let fixed = def(&ROAD.replace("{use_direction}", "{use_direction 0} {use_scale false}"));
        let (v, i) = project(&flat(0.0), &fixed, &at(0.0, 0.0, 90.0, 2.0), [256, 512]);
        assert!((area(&v, &i) - 12.8 * 25.6).abs() < 1e-2);
    }

    #[test]
    fn stamp_scale_without_a_scale_channel() {
        let d = def(&ROAD.replace("{Scale 1.0}", "").replace("{Axis 128 256}", ""));
        assert!(!d.channels.has_scale());
        let (v, i) = project(&flat(0.0), &d, &at(0.0, 0.0, 0.0, 1.0), [256, 512]);
        let k = STAMP_RESOLUTION_SCALE;
        assert!((area(&v, &i) - 12.8 * 25.6 * k * k).abs() < 1e-2);
        // Axis 0, 0: the image corner sits on the owner.
        assert!(v.iter().all(|x| x.pos[0] >= -1e-5 && x.pos[1] >= -1e-5 && x.uv[0] >= -1e-5 && x.uv[1] >= -1e-5));
        let prescaled = def(&ROAD.replace("{Scale 1.0}", "{PreScaleX 0.5} {PreScaleY 0.25}"));
        let (v, i) = project(&flat(0.0), &prescaled, &at(0.0, 0.0, 0.0, 1.0), [256, 512]);
        assert!((area(&v, &i) - 6.4 * 6.4).abs() < 1e-2);
        assert!(v.iter().all(|x| (-1e-5..=1.0 + 1e-5).contains(&x.uv[0]) && (-1e-5..=1.0 + 1e-5).contains(&x.uv[1])));
    }

    #[test]
    fn clips_slopes_and_skips_walls() {
        // A slope rising in x and a vertical wall inside the quad.
        let p =
            [[-50.0, -50.0, 0.0], [50.0, -50.0, 10.0], [50.0, 50.0, 10.0], [-50.0, 50.0, 0.0], [0.0, -5.0, 0.0], [0.0, 5.0, 0.0], [0.0, 5.0, 4.0]];
        let n = [[-0.1f32, 0.0, 1.0]; 7].map(normalize);
        let land = LandTriangles::new(&p, &n, &[0, 1, 2, 0, 2, 3, 4, 5, 6]);
        let (v, i) = project(&land, &def(ROAD), &at(0.0, 0.0, 0.0, 1.0), [256, 512]);
        assert!((area(&v, &i) - 12.8 * 25.6).abs() < 1e-2);
        for x in &v {
            assert!((x.pos[2] - (x.pos[0] + 50.0) * 0.1).abs() < 1e-4);
            assert!((x.normal[0] - n[0][0]).abs() < 1e-6);
        }
        // Shared clip points are welded.
        assert!(v.len() < i.len());
    }

    #[test]
    fn grid_queries() {
        let mut p = Vec::new();
        let mut idx = Vec::new();
        for y in 0..50 {
            for x in 0..50 {
                let b = p.len() as u32;
                p.extend([
                    [x as f32 * 4.0, y as f32 * 4.0, 0.0],
                    [x as f32 * 4.0 + 4.0, y as f32 * 4.0, 0.0],
                    [x as f32 * 4.0, y as f32 * 4.0 + 4.0, 0.0],
                ]);
                idx.extend([b, b + 1, b + 2]);
            }
        }
        idx.extend([0, 1, 9999]);
        let land = LandTriangles::new(&p, &[], &idx);
        assert_eq!(land.len(), 2500);
        let q = land.query([10.0, 10.0], [17.0, 13.0]);
        // Triangle boxes [4x, 4x + 4] meet [10, 17] for x = 2..4 and [10, 13] for y = 2..3.
        assert_eq!(q.len(), 3 * 2);
        let (v, i) = project(&land, &def(ROAD), &at(100.0, 100.0, 30.0, 1.0), [256, 512]);
        assert!(!i.is_empty() && v.iter().all(|x| x.normal == [0.0, 0.0, 1.0]));
    }

    fn install() -> Option<Vfs> {
        let found = std::env::current_dir().ok().and_then(|d| Vfs::find_install(&d).ok()).or_else(|| {
            [
                r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
                r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
                r"C:\GOG Games\Majesty 2 Collection",
            ]
            .iter()
            .map(std::path::PathBuf::from)
            .find(|p| p.join("Majesty2.exe").is_file())
        });
        let Some(game) = found else {
            eprintln!("skipped: no Majesty 2 install");
            return None;
        };
        match Vfs::mount_install(&game, m2_vfs::Edition::Base) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("skipped: {e}");
                None
            }
        }
    }

    /// Width and height from a DDS header.
    fn dds_size(d: &[u8]) -> Option<[u32; 2]> {
        let u = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        (d.get(..4)? == b"DDS ").then_some(())?;
        Some([u(16)?, u(12)?])
    }

    #[test]
    fn every_ground_decal_parses() {
        let Some(vfs) = install() else { return };
        let mut n = 0;
        for name in vfs.names().into_iter().filter(|n| n.ends_with(".def")) {
            let text = vfs.read(name).unwrap();
            if !String::from_utf8_lossy(&text).to_ascii_lowercase().contains("grounddecal") {
                continue;
            }
            let d = from_def(&vfs, name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(d.layer.as_deref(), Some("grounddecal"), "{name}");
            assert!(vfs.exists(&d.texture), "{name}: {}", d.texture);
            assert!(d.textures.iter().all(|t| vfs.exists(&t.1)), "{name}: {:?}", d.textures);
            assert!(dds_size(&vfs.read(&d.texture).unwrap()).is_some(), "{name}");
            n += 1;
        }
        assert!(n >= 44, "{n} ground decals");
        let puddle = from_def(&vfs, "entity/landscape/stamp/puddle/decal_puddle_01.def").unwrap();
        assert_eq!((puddle.class.as_str(), puddle.color, puddle.axis), ("bump", Some([229, 229, 229, 25]), [0, 0]));
        assert_eq!(puddle.textures, [("specular".to_owned(), "entity/landscape/stamp/puddle/decal_puddle_01_spec.dds".to_owned())]);
        let sel = from_def(&vfs, "entity/utilities/selection_unit/selection_unit.def").unwrap();
        assert_eq!(sel.bias, 10);
        let castle = from_def(&vfs, "entity/landscape/stamp/build_bg/bg_castle.def").unwrap();
        assert_eq!((castle.axis, castle.channels.values[5], castle.channels.values[6]), ([215, 240], 1.0, 1.0));
    }

    #[test]
    fn road_big_on_mp_01() {
        let Some(vfs) = install() else { return };
        let dir = "map/multiplayer_missions/mp_01";
        let file = m2_mesh::parse(&vfs.read(&format!("{dir}/.mesh")).unwrap()).unwrap();
        // The land as m2-render places it: mirrored in y.
        let (mut pos, mut nrm, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        for m in &file.meshes {
            let base = pos.len() as u32;
            let l = m2_mesh::VertexLayout::from_format(m.submeshes[0].format);
            for i in 0..m.vertex_count as usize {
                let p = m.floats::<3>(i, l.position.unwrap());
                let n = m.floats::<3>(i, l.normal.unwrap());
                pos.push([p[0], -p[1], p[2]]);
                nrm.push([n[0], -n[1], n[2]]);
            }
            for sm in &m.submeshes {
                idx.extend(m.triangles(sm).flatten().map(|i| base + i));
            }
        }
        let land = LandTriangles::new(&pos, &nrm, &idx);
        let hm = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap")).unwrap()).unwrap();
        let road = from_def(&vfs, "entity/landscape/stamp/road/road_big.def").unwrap();
        let size = dds_size(&vfs.read(&road.texture).unwrap()).unwrap();
        // Where the map puts its first road_anfractuous.
        let doc = m2_sdl::parse(&vfs.read(&format!("{dir}/map")).unwrap()).unwrap();
        let e = m2_world::Instances::parse(&doc).entities.into_iter().find(|e| e.def == "road_anfractuous").unwrap();
        let [x, y] = e.xy.unwrap();
        let owner = e.matrix(hm.ground(x, y));
        let (v, i) = project(&land, &road, &owner, size);
        let quad = size[0] as f32 * size[1] as f32 * PIXEL_SIZE * PIXEL_SIZE;
        let a = area(&v, &i);
        eprintln!("road_big {size:?} at {:?} yaw {}: {} vertices, {} triangles, area {a} of {quad}", owner.pos, e.angles[0], v.len(), i.len() / 3);
        assert!((a - quad).abs() < quad * 1e-3);
        for p in &v {
            assert!(p.uv.iter().all(|&c| (-1e-4..=1.0 + 1e-4).contains(&c)), "{:?}", p.uv);
            assert!((p.pos[2] - hm.ground(p.pos[0], p.pos[1])).abs() < 0.5, "{:?}", p.pos);
            assert!(p.normal[2] > 0.5);
        }
    }
}
