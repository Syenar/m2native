//! What a building piece's rigid body is made of, read from the data as
//! scene.dll reads it (REA decompile of scene.dll / traceable.dll) [O]:
//!
//! * eMaterials::GM_Create (0x10096080) reads `/set/materials.set`, one
//!   material a node, tag = its name; eMP_Physics::Load (0x10095d20) reads
//!   `{physics {friction f} {restitution e}}`. A material without physics,
//!   and a tag the file lacks (eMaterials::Get 0x10096290 → Dummy
//!   0x10096020), take eMP_Physics::dummy (0x101aa620: 1.0, 0.3) [O].
//! * the def's `{"volumes" {defaultmaterial "rock"} ..}` (eVolumes +0x18)
//!   and `{"simulator" .. {mass m}}`;
//! * the model's `{"volumes" {"name" {box X Y Z} | {cylinder R H} |
//!   {sphere R} | {polyhedron "hex"}  {bone ..} {Position ..} | {matrix34
//!   ..} [{density d}] [{material m}]}}` (volume data 0x10093d30; density
//!   +0x84 defaults to 1.0, 0x10094190; no shipped model sets one) [O].
//!
//! The shape's virtual +0xc is GetBoundaryPoints(transform, points) (box
//! 0x10009910, cylinder 0x1000a990, sphere 0x10006b70, polyhedron
//! 0x10008390) [O]; its +0x1c is the cubature this module computes.
//!
//! The body (eSimulatorRigidBody::UpdateBody 0x100751b0) [O]: mass from
//! Mass (notify 0x25); centre of mass the cubature-weighted volume centres
//! (0x10076610); inertia from each shape's 16 random points (traceable
//! 0x1000b710, cached on the shape) weighted density × cubature / count
//! about that centre (0x100766f0), scaled by mass / Σ density × cubature.

use crate::sdl::{child, f32_of, str_of};
use m2_sdl::{Node, Value};

/// eMP_Physics (0x10056150: friction +4, restitution +8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Physics {
    pub friction: f32,
    pub restitution: f32,
}

/// eMP_Physics::dummy at scene.dll 0x101aa620 (bytes `0000803f 9a99993e`)
/// [O]: what a material without a `physics` block, or an unknown tag,
/// gives.
pub const DUMMY: Physics = Physics { friction: 1.0, restitution: 0.3 };

/// `/set/materials.set` by tag (case kept: eTag compares exactly) [O].
#[derive(Clone, Debug, Default)]
pub struct Materials {
    pub by_tag: Vec<(String, Physics)>,
}

impl Materials {
    pub fn parse(src: &[u8]) -> Result<Materials, m2_sdl::ParseError> {
        let doc = m2_sdl::parse(src)?;
        let by_tag = doc
            .nodes()
            .map(|n| {
                let p = child(n, "physics").map(|p| Physics {
                    friction: f32_of(p, "friction").unwrap_or(DUMMY.friction),
                    restitution: f32_of(p, "restitution").unwrap_or(DUMMY.restitution),
                });
                (n.name.clone(), p.unwrap_or(DUMMY))
            })
            .collect();
        Ok(Materials { by_tag })
    }

    pub fn load(vfs: &m2_vfs::Vfs) -> Option<Materials> {
        Materials::parse(&vfs.read("set/materials.set").ok()?).ok()
    }

    /// eMaterials::Find by tag, else the Dummy's physics.
    pub fn physics(&self, tag: &str) -> Physics {
        self.by_tag.iter().find(|(t, _)| t == tag).map_or(DUMMY, |(_, p)| *p)
    }
}

/// A contact's friction and restitution: the larger friction and the
/// smaller restitution of the two materials (0x10056860 / 0x100568d0) [O].
pub fn combine(a: Physics, b: Physics) -> Physics {
    Physics { friction: a.friction.max(b.friction), restitution: a.restitution.min(b.restitution) }
}

/// A piece def's physics: `volumes` `defaultmaterial` and `simulator`
/// `mass`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieceDef {
    pub default_material: Option<String>,
    pub mass: Option<f32>,
}

impl PieceDef {
    pub fn parse(src: &[u8]) -> Result<PieceDef, m2_sdl::ParseError> {
        let doc = m2_sdl::parse(src)?;
        let mut d = PieceDef::default();
        for e in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("entity")) {
            for x in e.children() {
                if x.name.eq_ignore_ascii_case("volumes") {
                    d.default_material = str_of(x, "defaultmaterial").or(d.default_material.take());
                } else if x.name.eq_ignore_ascii_case("simulator") {
                    d.mass = f32_of(x, "mass").or(d.mass);
                }
            }
        }
        Ok(d)
    }
}

/// An xTraceable shape as its Load builds it [O].
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// eBox(Vec3) 0x10009c50: half sizes X/2, Y/2, Z/2 (+0x38..+0x40).
    Box([f32; 3]),
    /// eCylinder(R, H) 0x1000a840: radius (+0x3c), half height (+0x38).
    Cylinder { r: f32, hh: f32 },
    /// eSphere(R) 0x10006a50.
    Sphere(f32),
    Polyhedron(crate::buildings::spawn::effects::Polyhedron),
}

impl Shape {
    /// The shape node of a model volume.
    pub fn of(v: &Node) -> Option<Shape> {
        let fl = |n: &Node| n.values().filter_map(Value::as_f64).map(|x| x as f32).collect::<Vec<f32>>();
        if let Some(b) = child(v, "box").map(fl).filter(|b| b.len() >= 3) {
            Some(Shape::Box([b[0] * 0.5, b[1] * 0.5, b[2] * 0.5]))
        } else if let Some(c) = child(v, "cylinder").map(fl).filter(|c| c.len() >= 2) {
            Some(Shape::Cylinder { r: c[0], hh: c[1] * 0.5 })
        } else if let Some(r) = child(v, "sphere").map(fl).and_then(|f| f.first().copied()) {
            Some(Shape::Sphere(r))
        } else {
            child(v, "polyhedron").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(crate::buildings::spawn::effects::Polyhedron::from_hex).map(Shape::Polyhedron)
        }
    }

    /// The shape's +0x1c, as its constructor computes it [O]: a box
    /// `hz·hy·hx·8` (0x10009c50), a cylinder `hh·r·r·2π` (0x1000a840, i.e.
    /// twice its volume), a sphere `r³·π` (0x10006a50, three quarters of
    /// its volume); a polyhedron Σ d·area/3 over its triangles (0x10008410;
    /// [I] about the vertices' mean, the game's origin being its random
    /// points' mean: the same for a convex shape up to rounding).
    pub fn cubature(&self) -> f32 {
        match self {
            // On the x87 stack, rounded once (eBox 0x10009c50, eCylinder
            // 0x1000a840, eSphere 0x10006a50) [O; R av2k: 20 box weights
            // were an ulp off rounded per step].
            Shape::Box(h) => (h[2] as f64 * h[1] as f64 * h[0] as f64 * 8.0) as f32,
            Shape::Cylinder { r, hh } => (*hh as f64 * *r as f64 * *r as f64 * 6.283_185_5f32 as f64) as f32,
            Shape::Sphere(r) => (*r as f64 * *r as f64 * *r as f64 * std::f32::consts::PI as f64) as f32,
            Shape::Polyhedron(p) => {
                let n = p.verts.len().max(1) as f64;
                let c = [0, 1, 2].map(|k| p.verts.iter().map(|v| v[k] as f64).sum::<f64>() / n);
                let mut sum = 0.0f64;
                for f in &p.faces {
                    let [a, b, cc] = f.map(|v| [v[0] as f64 - c[0], v[1] as f64 - c[1], v[2] as f64 - c[2]]);
                    let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]]);
                    let x = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                    let len = libm::sqrt(x[0] * x[0] + x[1] * x[1] + x[2] * x[2]);
                    if len > 0.0 {
                        let d = ((x[0] * a[0] + x[1] * a[1] + x[2] * a[2]) / len).abs();
                        sum += d * len * 0.5 / 3.0;
                    }
                }
                sum as f32
            }
        }
    }
}

impl Shape {
    /// CalculateBBox: the bounds CalculateRandomPoints draws in (box and
    /// sphere ±, cylinder (-r, -r, -hh)..(r, r, hh), polyhedron its
    /// vertices' 0x10007090) [O].
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match self {
            Shape::Box(h) => (h.map(|v| -v), *h),
            Shape::Cylinder { r, hh } => ([-r, -r, -hh], [*r, *r, *hh]),
            Shape::Sphere(r) => ([-r; 3], [*r; 3]),
            Shape::Polyhedron(p) => p.bbox(),
        }
    }

    /// The point test of CalculateRandomPoints (the shape's
    /// Intersecting(transform, point, out) == inside): a box strictly
    /// inside its half sizes [I: strict], a cylinder |z| < hh and
    /// sqrt(x² + y²) < r (0x1000a450) [O], a sphere |p| < r [I], a
    /// polyhedron [`effects::Polyhedron::inside`].
    ///
    /// [`effects::Polyhedron::inside`]: crate::buildings::spawn::effects::Polyhedron::inside
    pub fn inside(&self, p: [f32; 3]) -> bool {
        match self {
            Shape::Box(h) => (0..3).all(|k| -h[k] < p[k] && p[k] < h[k]),
            Shape::Cylinder { r, hh } => {
                let d = libm::sqrt((p[0] as f64 * p[0] as f64 + p[1] as f64 * p[1] as f64) as f32 as f64);
                -hh < p[2] && p[2] < *hh && (*r as f64) > d
            }
            Shape::Sphere(r) => {
                let d = libm::sqrt(p[0] as f64 * p[0] as f64 + p[1] as f64 * p[1] as f64 + p[2] as f64 * p[2] as f64);
                d < *r as f64
            }
            Shape::Polyhedron(q) => q.inside(p),
        }
    }

    /// xTraceable::eObject::CalculateRandomPoints (traceable 0x1000b710)
    /// [O]: until 16 points are kept, three synced draws (z, y, x) make the
    /// point `(s >> 8) · size · 2^-24 + min` per axis (one rounding: x87),
    /// kept when [`Shape::inside`]. `cap` bounds the tries of a shape that
    /// keeps nothing (the game loops for ever).
    pub fn random_points(&self, cap: u32, mut next: impl FnMut() -> u32) -> Vec<[f32; 3]> {
        let (lo, hi) = self.bounds();
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let axis = |s: u32, k: usize| ((s >> 8) as f64 * size[k] as f64 * (5.960_464_5e-8f32 as f64) + lo[k] as f64) as f32;
        let mut out = Vec::with_capacity(16);
        let mut tries = 0;
        while out.len() < 16 && tries < cap {
            let (s1, s2, s3) = (next(), next(), next());
            tries += 1;
            let p = [axis(s3, 0), axis(s2, 1), axis(s1, 2)];
            if self.inside(p) {
                out.push(p);
            }
        }
        out
    }

    /// ePolyhedron::Load (0x10008410) after its random points: the points'
    /// mean `m` (summed in order, times 1 / n) is taken off every vertex
    /// and every point [O; I: the sums kept as floats], so the shape (and
    /// its GetBoundaryPoints) moves by the draws. Other shapes stay put.
    /// Returns `m`.
    pub fn recentre(&mut self, points: &mut [[f32; 3]]) -> [f32; 3] {
        let Shape::Polyhedron(p) = self else { return [0.0; 3] };
        let mean = points_mean(points);
        for v in p.verts.iter_mut().chain(points.iter_mut()) {
            *v = [v[0] - mean[0], v[1] - mean[1], v[2] - mean[2]];
        }
        for f in p.faces.iter_mut() {
            for v in f.iter_mut() {
                *v = [v[0] - mean[0], v[1] - mean[1], v[2] - mean[2]];
            }
        }
        mean
    }
}

/// The mean of a polyhedron's random points as 0x10008410 takes it.
pub fn points_mean(points: &[[f32; 3]]) -> [f32; 3] {
    let mut s = [0.0f32; 3];
    for q in points {
        s = [s[0] + q[0], q[1] + s[1], q[2] + s[2]];
    }
    let k = 1.0 / points.len().max(1) as f32;
    [k * s[0], s[1] * k, k * s[2]]
}

/// A volume as the body's mass sums see it: its frame in the piece
/// entity's space (row-vector rows, then position; the model volume's own
/// frame, then its bone's, then the entity's scale [R av2h: the pieces'
/// 0.9]), density × cubature and its shape's random points.
#[derive(Clone, Debug)]
pub struct MassVolume {
    pub rows: [[f32; 3]; 3],
    pub pos: [f32; 3],
    /// density × cubature, the f32 pair's exact product: 0x10076610 and
    /// 0x100766f0 keep it on the x87 stack (FLD, FMUL) [O].
    pub weight: f64,
    pub points: Vec<[f32; 3]>,
}

/// What UpdateBody (0x100751b0) gives eRigidBody::Build and
/// SetComPosition [O].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassProps {
    pub mass: f32,
    /// Body +0x1b4: the centre of mass in the entity's space.
    pub com: [f32; 3],
    /// Body +0x84: the principal inertia.
    pub inertia: [f32; 3],
    /// Body +0x1f8: the largest |offset| of any point from the centre, per
    /// axis (0x100766f0's +0x4c).
    pub extent: [f32; 3],
    /// UpdateBody's centre in world space (0x10076610 / Σ weight); the
    /// def-frame [`mass_props`] leaves it zero.
    pub world: [f32; 3],
}

/// UpdateBody's mass properties from the volumes and the def's mass [O]:
/// - the centre: Σ weight · volume position / Σ weight (0x10076610);
/// - per point q (volume frame, less the centre) of each volume, weight /
///   points: (qy² + qz², qx² + qz², qx² + qy²) summed (0x100766f0);
/// - the inertia that sum times 1 / Σ weight times the mass.
///
/// `None` with no volume weight (UpdateBody then takes the entity's +0x54
/// and a box 0x10073130, not modelled). [I] The sums of the inertia are
/// kept in extended precision and rounded once (bit for bit on av2h's
/// object10, see the test); the game's centre is taken in world space and
/// moved into the entity's, which the port does not round through.
pub fn mass_props(vols: &[MassVolume], mass: f32) -> Option<MassProps> {
    let st = |x: f64| x as f32 as f64;
    let (mut m, mut c) = (0.0f64, [0.0f64; 3]);
    for v in vols {
        let w = v.weight;
        m = st(m + w);
        c = [st(c[0] + v.pos[0] as f64 * w), st(v.pos[1] as f64 * w + c[1]), st(v.pos[2] as f64 * w + c[2])];
    }
    if m <= 0.0 {
        return None;
    }
    // UpdateBody keeps 1/Σ weight on the x87 stack (FLD1, FDIVRP at
    // 0x1007528e; FDIV at 0x100752d5) [O; R av2k: the world centre of all
    // 125 instances].
    let inv = 1.0 / m;
    let com = [(c[0] * inv) as f32, (c[1] * inv) as f32, (inv * c[2]) as f32];
    inertia_about(vols, mass, com, inv)
}

/// The inertia loop of 0x100766f0: each volume's points through its
/// frame, about `com`, weighted by weight / count, over `inv` = 1 / total
/// weight, times `mass` [O].
fn inertia_about(vols: &[MassVolume], mass: f32, com: [f32; 3], inv: f64) -> Option<MassProps> {
    let st = |x: f64| x as f32 as f64;
    let mut sum = [0.0f64; 3];
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in vols {
        if v.points.is_empty() {
            continue;
        }
        let wp = st(v.weight / v.points.len() as f64);
        let r = &v.rows;
        for p in &v.points {
            let p = p.map(|x| x as f64);
            // 0x10076852..: (y·r1 + r0·x) + z·r2, then the position, then
            // the centre (f32) [O].
            let q: [f64; 3] = std::array::from_fn(|k| p[1] * r[1][k] as f64 + r[0][k] as f64 * p[0] + r[2][k] as f64 * p[2] + v.pos[k] as f64 - com[k] as f64);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
            // 0x100766f0 keeps the sums in the result (f32 stores).
            sum[0] = st((q[1] * q[1] + q[2] * q[2]) * wp + sum[0]);
            sum[1] = st((q[0] * q[0] + q[2] * q[2]) * wp + sum[1]);
            sum[2] = st((q[0] * q[0] + q[1] * q[1]) * wp + sum[2]);
        }
    }
    let inertia = sum.map(|s| (s * inv * mass as f64) as f32);
    let extent = std::array::from_fn(|k| if lo[k] > hi[k] { 0.0 } else { lo[k].abs().max(hi[k].abs()) as f32 });
    Some(MassProps { mass, com, inertia, extent, world: [0.0; 3] })
}

/// A Matrix34 as scene.dll stores it: three rows, then the position.
pub type M34 = [f32; 12];

/// scene.dll 0x10019690: `a` then `b` (rows of `a` turned by `b`, its
/// position moved by `b`), each element summed in x87 precision in the
/// listed order and stored as f32 [O].
pub fn m34_mul(a: &M34, b: &M34) -> M34 {
    let (a, b) = (a.map(|x| x as f64), b.map(|x| x as f64));
    let st = |x: f64| x as f32;
    let p = m34_point(&[a[9] as f32, a[10] as f32, a[11] as f32], &b.map(|x| x as f32));
    // The sums in 0x10019690's order (asm, not the decompile) [O].
    [
        st(a[1] * b[3] + a[0] * b[0] + b[6] * a[2]),
        st(a[1] * b[4] + b[7] * a[2] + b[1] * a[0]),
        st(a[1] * b[5] + b[8] * a[2] + b[2] * a[0]),
        st(a[3] * b[0] + b[6] * a[5] + a[4] * b[3]),
        st(b[7] * a[5] + b[4] * a[4] + b[1] * a[3]),
        st(b[8] * a[5] + b[5] * a[4] + b[2] * a[3]),
        st(a[7] * b[3] + a[6] * b[0] + a[8] * b[6]),
        st(a[8] * b[7] + a[7] * b[4] + a[6] * b[1]),
        st(a[8] * b[8] + a[7] * b[5] + a[6] * b[2]),
        p[0],
        p[1],
        p[2],
    ]
}


/// scene.dll 0x10019600: point `p` moved by `m` [O].
pub fn m34_point(p: &[f32; 3], m: &M34) -> [f32; 3] {
    let (p, m) = (p.map(|x| x as f64), m.map(|x| x as f64));
    // 0x10019600's order (asm) [O].
    [
        (m[3] * p[1] + m[6] * p[2] + p[0] * m[0] + m[9]) as f32,
        (m[4] * p[1] + m[1] * p[0] + m[7] * p[2] + m[10]) as f32,
        (m[5] * p[1] + m[2] * p[0] + m[8] * p[2] + m[11]) as f32,
    ]
}

/// scene.dll 0x10019580 (3×3 part 0x10019410): the inverse, or `None` when
/// |det| <= 1e-5 [O].
pub fn m34_invert(m: &M34) -> Option<M34> {
    let q = m.map(|x| x as f64);
    let det = (q[7] * q[3] - q[6] * q[4]) * q[2] + ((q[4] * q[8] - q[7] * q[5]) * q[0] - (q[3] * q[8] - q[6] * q[5]) * q[1]);
    // The determinant and its reciprocal stay on the x87 stack (FLD1,
    // FDIVRP at 0x1001945f) [O].
    if !(det.abs() > 1e-5f32 as f64) {
        return None;
    }
    let k = 1.0 / det;
    let st = |x: f64| x as f32;
    let mut r = [
        st((q[4] * q[8] - q[7] * q[5]) * k),
        st(-((q[1] * q[8] - q[7] * q[2]) * k)),
        st((q[1] * q[5] - q[2] * q[4]) * k),
        st(-((q[3] * q[8] - q[6] * q[5]) * k)),
        st((q[0] * q[8] - q[6] * q[2]) * k),
        st(-((q[0] * q[5] - q[3] * q[2]) * k)),
        st((q[7] * q[3] - q[6] * q[4]) * k),
        st(-((q[7] * q[0] - q[6] * q[1]) * k)),
        st((q[4] * q[0] - q[3] * q[1]) * k),
        0.0,
        0.0,
        0.0,
    ];
    let i = r.map(|x| x as f64);
    // 0x10019598..: -((i6·z + i3·y) + i0·x), from the stored rows [O].
    r[9] = st(-(i[6] * q[11] + i[3] * q[10] + i[0] * q[9]));
    r[10] = st(-(i[7] * q[11] + i[4] * q[10] + i[1] * q[9]));
    r[11] = st(-(i[8] * q[11] + i[5] * q[10] + i[2] * q[9]));
    Some(r)
}

/// UpdateBody 0x100751b0 for one instance: `world` holds each volume's
/// world matrix (eVolume +0x20, 0x10091a60), `entity` the entity's matrix
/// (+0x30). The centre is the weighted mean of the volumes' world
/// positions (0x10076610) moved into the entity's space by its inverse;
/// the inertia sums the points through each volume's world matrix times
/// that inverse (0x100766f0) [O]. The result differs from the def-frame
/// [`mass_props`] in the last bits [R av2i].
pub fn mass_props_at(vols: &[MassVolume], world: &[M34], entity: &M34, mass: f32) -> Option<MassProps> {
    let st = |x: f64| x as f32 as f64;
    let (mut m, mut c) = (0.0f64, [0.0f64; 3]);
    for (v, w34) in vols.iter().zip(world) {
        let w = v.weight;
        m = st(m + w);
        c = [st(c[0] + w34[9] as f64 * w), st(w34[10] as f64 * w + c[1]), st(w34[11] as f64 * w + c[2])];
    }
    if m <= 0.0 {
        return None;
    }
    // UpdateBody keeps 1/Σ weight on the x87 stack (FLD1, FDIVRP at
    // 0x1007528e; FDIV at 0x100752d5) [O; R av2k: the world centre of all
    // 125 instances].
    let inv = 1.0 / m;
    let cw = [(c[0] * inv) as f32, (c[1] * inv) as f32, (inv * c[2]) as f32];
    let ie = m34_invert(entity)?;
    // 0x100766f0's own centre (0x10019600) for the inertia ...
    let centre = m34_point(&cw, &ie);
    let local: Vec<MassVolume> = vols
        .iter()
        .zip(world)
        .map(|(v, w34)| {
            let l = m34_mul(w34, &ie);
            MassVolume { rows: [[l[0], l[1], l[2]], [l[3], l[4], l[5]], [l[6], l[7], l[8]]], pos: [l[9], l[10], l[11]], weight: v.weight, points: v.points.clone() }
        })
        .collect();
    let mut p = inertia_about(&local, mass, centre, inv)?;
    p.world = cw;
    // ... and SetComPosition's (0x100737f0, its sums in another order)
    // for the body's +0x1b4 [O].
    let (c, q) = (cw.map(|x| x as f64), ie.map(|x| x as f64));
    p.com = [
        // 0x10073809..: ((x·q0 + q3·y) + q6·z) + q9, and y, z with the
        // z term second [O].
        (c[0] * q[0] + q[3] * c[1] + q[6] * c[2] + q[9]) as f32,
        (c[0] * q[1] + q[7] * c[2] + q[4] * c[1] + q[10]) as f32,
        (c[0] * q[2] + q[8] * c[2] + q[5] * c[1] + q[11]) as f32,
    ];
    Some(p)
}

/// One volume of a piece model.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceVolume {
    pub name: String,
    pub bone: String,
    /// `matrix34` (rows, then position) or `Position` alone.
    pub frame: [f32; 12],
    pub shape: Shape,
    /// `density`, default 1.0 (0x10094190) [O].
    pub density: f32,
    /// `material`, else the def's `defaultmaterial`.
    pub material: Option<String>,
}

impl PieceVolume {
    /// density × cubature: the volume's weight in the centre of mass and
    /// inertia sums (0x10076610, 0x100766f0) [O].
    pub fn weight(&self) -> f32 {
        self.density * self.shape.cubature()
    }
}

/// The `{"volumes"}` of a model (.mdl) that have a shape.
pub fn model_volumes(src: &[u8]) -> Result<Vec<PieceVolume>, m2_sdl::ParseError> {
    let doc = m2_sdl::parse(src)?;
    let fl = |n: &Node| n.values().filter_map(Value::as_f64).map(|x| x as f32).collect::<Vec<f32>>();
    let mut out = Vec::new();
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let Some(shape) = Shape::of(v) else { continue };
        let mut frame = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        if let Some(m) = child(v, "matrix34").map(fl).filter(|m| m.len() >= 12) {
            frame.copy_from_slice(&m[..12]);
        } else if let Some(p) = child(v, "position").map(fl).filter(|p| p.len() >= 3) {
            frame[9..].copy_from_slice(&p[..3]);
        }
        out.push(PieceVolume {
            name: v.name.clone(),
            bone: str_of(v, "bone").unwrap_or_default(),
            frame,
            shape,
            density: f32_of(v, "density").unwrap_or(1.0),
            material: str_of(v, "material"),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_fall_back_to_the_dummy() {
        let m = Materials::parse(br#"{"rock" {physics {friction 10.0} {restitution 0.002}}} {"dummy"}"#).unwrap();
        assert_eq!(m.physics("rock"), Physics { friction: 10.0, restitution: 0.002 });
        assert_eq!(m.physics("dummy"), DUMMY);
        assert_eq!(m.physics("ground"), DUMMY);
    }

    #[test]
    fn shapes_have_the_games_cubature() {
        assert_eq!(Shape::Box([0.5, 1.0, 2.0]).cubature(), 8.0);
        assert_eq!(Shape::Cylinder { r: 1.0, hh: 0.5 }.cubature(), 6.283_185_5 * 0.5);
        assert_eq!(Shape::Sphere(1.0).cubature(), std::f32::consts::PI);
        let unit = crate::buildings::spawn::effects::Polyhedron {
            verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            faces: vec![
                [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
                [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
            ],
        };
        assert!((Shape::Polyhedron(unit).cubature() - 1.0 / 6.0).abs() < 1e-6);
    }

    /// av2h-32640's object10_base_peasant_house1 (body 0x4db40c58): its
    /// box's 16 points from generator state 998327551 (found by stepping
    /// back 1,712 draws from its first SimulateBody's) give the recorded
    /// mass and inertia bit for bit, the centre of mass within 2e-6 [R].
    #[test]
    fn object10_mass_properties_match_av2h() {
        let shape = Shape::Box([0.190892f32 * 0.5, 1.9824f32 * 0.5, 0.727345f32 * 0.5]);
        let mut s = 998327551u32;
        let pts = shape.random_points(1000, || {
            s = s.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
            s
        });
        assert_eq!(pts.len(), 16);
        // The volume's frame, its bone's (y mirrored), the entity's 0.9.
        let k = 0.9f32;
        let v = MassVolume { rows: [[-k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], pos: [-0.0297 * k, -0.2159 * k, -0.1969 * k], weight: shape.cubature() as f64, points: pts };
        let m = mass_props(&[v], 300.0).unwrap();
        assert_eq!(m.inertia.map(f32::to_bits), [1118127880, 1092475276, 1117008703]);
        assert_eq!(m.mass.to_bits(), 1133903872);
        let want = [3168466737u32, 3192322278, 3191174829].map(f32::from_bits);
        // The centre is the volume's: the frame above is the model's to four
        // places, the game's bone chain gives it within 2e-6 (the inertia is
        // about the centre, so it does not see this).
        assert!((0..3).all(|i| (m.com[i] - want[i]).abs() < 2e-6), "{:?} {want:?}", m.com);
    }

    #[test]
    fn a_polyhedron_moves_by_its_points_mean() {
        let p = crate::buildings::spawn::effects::Polyhedron {
            verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            faces: vec![
                [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
                [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
            ],
        };
        let mut shape = Shape::Polyhedron(p);
        let mut pts = vec![[0.25, 0.25, 0.25], [0.5, 0.0, 0.25]];
        let m = shape.recentre(&mut pts);
        assert_eq!(m, [0.375, 0.125, 0.25]);
        let Shape::Polyhedron(p) = &shape else { unreachable!() };
        assert_eq!(p.verts[1], [0.625, -0.125, -0.25]);
        assert_eq!(pts[0], [-0.125, 0.125, 0.0]);
        assert_eq!(Shape::Box([1.0; 3]).recentre(&mut pts), [0.0; 3]);
    }

    /// The installed data: materials.set's two materials, the land's
    /// `material` names falling to the Dummy, and peasant_house1's
    /// object10 piece (mass 300 in av2h-32640's body records [R]).
    #[test]
    fn install_piece_physics_reads_the_data() {
        let Some(vfs) = crate::install::vfs() else { return };
        let m = Materials::load(&vfs).unwrap();
        assert_eq!(m.physics("rock"), Physics { friction: 10.0, restitution: 0.002 });
        assert_eq!(m.physics("wood"), Physics { friction: 5.0, restitution: 0.001 });
        // The land types' `material`s: `ground`, `underwater`, `water` and
        // `sand` are not in materials.set (the Dummy); the expansion's
        // `road` and five more are `rock` [data].
        for f in ["set/land_ii_types.set", "set/land_ii_types+.set"] {
            let Ok(src) = vfs.read(f) else { continue };
            for n in m2_sdl::parse(&src).unwrap().nodes() {
                if let Some(t) = str_of(n, "material") {
                    let want = if t == "rock" { m.physics("rock") } else { DUMMY };
                    assert!(["ground", "underwater", "water", "sand", "rock"].contains(&t.as_str()), "{f} {}: {t}", n.name);
                    assert_eq!(m.physics(&t), want, "{f} {}", n.name);
                }
            }
        }
        // av2h's ground contacts: friction 10, restitution 0.002 [R].
        assert_eq!(combine(m.physics("ground"), m.physics("rock")), Physics { friction: 10.0, restitution: 0.002 });
        let p = "entity/buildings/peasant_house1/object10_base_peasant_house1/object10_base_peasant_house1";
        let d = PieceDef::parse(&vfs.read(&format!("{p}.def")).unwrap()).unwrap();
        assert_eq!(d, PieceDef { default_material: Some("rock".into()), mass: Some(300.0) });
        let v = model_volumes(&vfs.read(&format!("{p}.mdl")).unwrap()).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].name.as_str(), v[0].bone.as_str(), v[0].density, v[0].material.as_deref()), ("object10", "object10", 1.0, None));
        assert_eq!(v[0].shape, Shape::Box([0.190892 * 0.5, 1.9824 * 0.5, 0.727345 * 0.5]));
        assert_eq!(v[0].frame, [-1.0, 0.0, 0.0, -0.0, -1.0, 0.0, 0.0, 0.0, 1.0, -0.0297, 0.2159, -0.1969]);
        // The castle's base: two boxes and a cylinder, all with a shape.
        let c = "entity/buildings/castle/object01_l0_base_castle/object01_l0_base_castle";
        let v = model_volumes(&vfs.read(&format!("{c}.mdl")).unwrap()).unwrap();
        assert_eq!(v.iter().map(|v| matches!(v.shape, Shape::Cylinder { .. })).collect::<Vec<_>>(), [false, true, false]);
        assert!(v.iter().all(|v| v.weight() > 0.0));
    }
}
