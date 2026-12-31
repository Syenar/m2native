//! Convex shape-shape tests of traceable.dll (`xTraceable::Intersecting`
//! 0x1000bd70, a GJK after SOLID's `DT_GJK`), read through REA from its
//! listing and decompile and cited by address.
//!
//! The simplex keeps the game's layout (0x274 bytes on the stack):
//! `det[16][4]` +0, `edge[4][4]` +0x100, `y[4]` +0x220, `ylen2[4]` +0x250,
//! `maxlen2` +0x260, `bits` +0x264, `last` +0x268, `last_bit` +0x26c,
//! `all_bits` +0x270, then the two support points of each vertex. Precision
//! as in `rigid`: register values are f64, a store to memory an f32 round.
//!
//! Tolerances: `xTraceable::Intersecting` sets 0x10011324 = 1e-4 (relative
//! error), 0x10011328 = 1.02, 0x1001132c = 1e-5 (absolute error) before each
//! test; 0x10011334 = 2⁻²³, 0x10011338 = FLT_MAX, 0x10011384 = 1e-10,
//! 0x1000d5cc = 1e30 [O read_bytes].
//!
//! [R av2j-29540] all 20,000 recorded Intersecting calls (13_giant_ogre:
//! boxes, cylinders, polyhedra) give the game's result, and all 4,460
//! penetrations its point, normal and depth bit for bit
//! (tests/solid_oracle.rs).
// The x87 compares keep their NaN cases (`!(a < b)`).
#![allow(clippy::needless_range_loop, clippy::neg_cmp_op_on_partial_ord)]

use crate::num::st;

fn f(x: f32) -> f64 {
    x as f64
}

const REL: f64 = 1e-4f32 as f64;
const ABS: f64 = 1e-5f32 as f64;
const EPS: f64 = 1.192_092_9e-7f32 as f64;
const BIG: f64 = 1e30f32 as f64;

/// A convex shape in its own frame (traceable.dll's `Support` methods).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Convex {
    /// eBox::Support 0x10008910: the half size with each axis's sign.
    Box([f32; 3]),
    /// eCylinder::Support 0x10009db0: radius and half height along z.
    Cylinder { r: f32, hh: f32 },
    /// eSphere::Support 0x10006460.
    Sphere(f32),
    /// ePolyhedron::Support 0x10006fd0: its vertices.
    Poly(Vec<[f32; 3]>),
}

impl Convex {
    /// The farthest point along `v`.
    pub fn support(&self, v: [f32; 3]) -> [f32; 3] {
        match self {
            Convex::Box(h) => {
                let s = |h: f32, x: f32| if x < 0.0 { -h } else { h };
                [s(h[0], v[0]), s(h[1], v[1]), s(h[2], v[2])]
            }
            Convex::Cylinder { r, hh } => {
                let l2 = st(f(v[0]) * f(v[0]) + f(v[1]) * f(v[1]));
                let (x, y) = if f(l2) <= 1e-5 {
                    // geometry.dll I = (1, 0, 0).
                    (1.0f32, 0.0f32)
                } else {
                    let l = f(l2).sqrt();
                    (st(f(v[0]) * (f(*r) / l)), st(f(v[1]) * (f(*r) / l)))
                };
                [x, y, if v[2] < 0.0 { -hh } else { *hh }]
            }
            Convex::Sphere(r) => {
                let l2 = st(f(v[0]) * f(v[0]) + f(v[1]) * f(v[1]) + f(v[2]) * f(v[2]));
                if !(1e-10f32 < l2) {
                    // geometry.dll K = (0, 0, 1).
                    return [0.0, 0.0, *r];
                }
                let k = f(*r) / f(l2).sqrt();
                [st(f(v[0]) * k), st(f(v[1]) * k), st(k * f(v[2]))]
            }
            Convex::Poly(p) => {
                let dot = |a: &[f32; 3]| f(v[0]) * f(a[0]) + f(a[2]) * f(v[2]) + f(a[1]) * f(v[1]);
                let Some(first) = p.first() else { return [0.0; 3] };
                let (mut best, mut at) = (dot(first), 0);
                for (i, q) in p.iter().enumerate().skip(1) {
                    let d = dot(q);
                    if d > best {
                        best = d;
                        at = i;
                    }
                }
                p[at]
            }
        }
    }
}

/// A shape placed by a Matrix34 (rows = the frame's axes, then the
/// position), as `xTraceable::Intersecting` wraps it: a `DT_Transform`
/// (vtable 0x1000d310, support 0x100027b0) around the object
/// (`eDTToObject`, support 0x10005ad0). Its matrix comes through
/// geometry.dll `Matrix44(Matrix34 const&)` 0x1000da40, a straight embed
/// (rows 0..2 the Matrix34's rows, row 3 its position, last column
/// 0 0 0 1), stored transposed by 0x1000bd70; `m` here is the Matrix34
/// itself and the products below are 0x100027b0's in that light [O].
#[derive(Debug, Clone, Copy)]
pub struct Placed<'a> {
    pub shape: &'a Convex,
    pub m: [f32; 12],
}

impl Placed<'_> {
    /// 0x100027b0: the direction into the shape's frame, its support, back.
    pub fn support(&self, v: [f32; 3]) -> [f32; 3] {
        let m = self.m.map(f);
        let v = v.map(f);
        let u = [
            st(m[0] * v[0] + m[2] * v[2] + m[1] * v[1]),
            st(m[5] * v[2] + m[3] * v[0] + m[4] * v[1]),
            st(m[8] * v[2] + m[6] * v[0] + m[7] * v[1]),
        ];
        let s = self.shape.support(u).map(f);
        [
            st(m[0] * s[0] + m[3] * s[1] + m[6] * s[2] + m[9]),
            st(m[1] * s[0] + m[4] * s[1] + m[7] * s[2] + m[10]),
            st(m[2] * s[0] + m[5] * s[1] + m[8] * s[2] + m[11]),
        ]
    }

    /// The same shape moved by `d` (0x1000c1aa: the matrix copy's origin).
    fn moved(&self, d: [f64; 3]) -> Self {
        let mut m = self.m;
        m[9] = st(f(m[9]) + d[0]);
        m[10] = st(f(m[10]) + d[1]);
        m[11] = st(f(m[11]) + d[2]);
        Placed { shape: self.shape, m }
    }
}

/// The game's simplex (see the module doc).
struct Gjk {
    det: [[f32; 4]; 16],
    edge: [[[f32; 3]; 4]; 4],
    y: [[f32; 3]; 4],
    ylen2: [f32; 4],
    maxlen2: f32,
    bits: u32,
    last: usize,
    last_bit: u32,
    all_bits: u32,
    p: [[f32; 3]; 4],
    q: [[f32; 3]; 4],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f64 {
    f(a[0]) * f(b[0]) + f(a[1]) * f(b[1]) + f(a[2]) * f(b[2])
}

impl Gjk {
    fn new() -> Self {
        Gjk { det: [[0.0; 4]; 16], edge: [[[0.0; 3]; 4]; 4], y: [[0.0; 3]; 4], ylen2: [0.0; 4], maxlen2: 0.0, bits: 0, last: 0, last_bit: 0, all_bits: 0, p: [[0.0; 3]; 4], q: [[0.0; 3]; 4] }
    }

    /// 0x100010a0: the first free slot takes `w`, then 0x10001700 (edges)
    /// and 0x100019e0 (determinants).
    fn add(&mut self, w: [f32; 3]) {
        self.last = 0;
        self.last_bit = 1;
        while self.bits & self.last_bit != 0 {
            self.last += 1;
            self.last_bit <<= 1;
        }
        self.y[self.last] = w;
        self.ylen2[self.last] = st(dot(w, w));
        self.all_bits = self.last_bit | self.bits;
        let l = self.last;
        for i in 0..4 {
            if self.bits & (1 << i) != 0 {
                let e = [st(f(self.y[i][0]) - f(self.y[l][0])), st(f(self.y[i][1]) - f(self.y[l][1])), st(f(self.y[i][2]) - f(self.y[l][2]))];
                self.edge[i][l] = e;
                self.edge[l][i] = [-e[0], -e[1], -e[2]];
            }
        }
        self.compute_det();
    }

    /// 0x100019e0, as unrolled in the listing.
    fn compute_det(&mut self) {
        let (l, lb) = (self.last, self.last_bit as usize);
        self.det[lb][l] = 1.0;
        if self.bits == 0 {
            return;
        }
        for i in 0..4 {
            let bi = 1usize << i;
            if self.bits as usize & bi == 0 {
                continue;
            }
            let s2 = bi | lb;
            self.det[s2][i] = st(dot(self.edge[l][i], self.y[l]));
            self.det[s2][l] = st(dot(self.edge[i][l], self.y[i]));
            for j in 0..i {
                let bj = 1usize << j;
                if self.bits as usize & bj == 0 {
                    continue;
                }
                let s3 = bj | s2;
                let sj = bj | lb;
                let e = self.edge[i][j];
                self.det[s3][j] = st(dot(e, self.y[i]) * f(self.det[s2][i]) + dot(e, self.y[l]) * f(self.det[s2][l]));
                let e = self.edge[j][i];
                self.det[s3][i] = st(dot(e, self.y[j]) * f(self.det[sj][j]) + dot(e, self.y[l]) * f(self.det[sj][l]));
                let e = self.edge[j][l];
                let sij = bi | bj;
                self.det[s3][l] = st(dot(e, self.y[j]) * f(self.det[sij][j]) + dot(e, self.y[i]) * f(self.det[sij][i]));
            }
        }
        if self.all_bits == 15 {
            let d = |g: &Self, s: usize, k: usize| f(g.det[s][k]);
            let e10 = self.edge[1][0];
            self.det[15][0] = st(dot(e10, self.y[1]) * d(self, 14, 1) + dot(e10, self.y[2]) * d(self, 14, 2) + dot(e10, self.y[3]) * d(self, 14, 3));
            let e01 = self.edge[0][1];
            self.det[15][1] = st(dot(e01, self.y[0]) * d(self, 13, 0) + dot(e01, self.y[2]) * d(self, 13, 2) + dot(e01, self.y[3]) * d(self, 13, 3));
            let e02 = self.edge[0][2];
            self.det[15][2] = st(dot(e02, self.y[0]) * d(self, 11, 0) + dot(e02, self.y[1]) * d(self, 11, 1) + dot(e02, self.y[3]) * d(self, 11, 3));
            let e03 = self.edge[0][3];
            self.det[15][3] = st(dot(e03, self.y[0]) * d(self, 7, 0) + dot(e03, self.y[2]) * d(self, 7, 2) + dot(e03, self.y[1]) * d(self, 7, 1));
        }
    }

    /// 0x10001540: is subset `s` (with the vertices of `all_bits`) the
    /// closest one?
    fn valid(&self, s: u32) -> bool {
        for i in 0..4 {
            let b = 1u32 << i;
            if self.all_bits & b == 0 {
                continue;
            }
            if s & b != 0 {
                if !(self.det[s as usize][i] > 0.0) {
                    return false;
                }
            } else if self.det[(s | b) as usize][i] > 0.0 {
                return false;
            }
        }
        true
    }

    /// 0x10001590: the point of subset `s`, and `maxlen2` over it.
    fn vector(&mut self, s: u32) -> [f32; 3] {
        self.maxlen2 = 0.0;
        let (mut sum, mut v) = (0.0f64, [0.0f64; 3]);
        for i in 0..4 {
            if s & (1 << i) != 0 {
                let d = f(self.det[s as usize][i]);
                sum += d;
                if self.maxlen2 < self.ylen2[i] {
                    self.maxlen2 = self.ylen2[i];
                }
                for k in 0..3 {
                    v[k] += d * f(self.y[i][k]);
                }
            }
        }
        let k = 1.0 / sum;
        [st(v[0] * k), st(v[1] * k), st(k * v[2])]
    }

    /// 0x100013a0: the closest subset that keeps the new vertex.
    fn closest(&mut self) -> Option<[f32; 3]> {
        let mut s = self.bits;
        while s != 0 {
            if s & self.bits == s && self.valid(s | self.last_bit) {
                self.bits = s | self.last_bit;
                return Some(self.vector(self.bits));
            }
            s -= 1;
        }
        if self.valid(self.last_bit) {
            self.bits = self.last_bit;
            self.maxlen2 = self.ylen2[self.last];
            return Some(self.y[self.last]);
        }
        None
    }

    /// 0x10001480: the best subset by length when progress stalls.
    fn backup(&mut self, v: &mut [f32; 3]) {
        let mut best = f(f32::MAX);
        let mut s = self.all_bits;
        while s != 0 {
            if s & self.all_bits == s && (0..4).all(|i| s & (1 << i) == 0 || self.det[s as usize][i] > 0.0) {
                let t = self.vector(s);
                let l = f(t[2]) * f(t[2]) + f(t[1]) * f(t[1]) + f(t[0]) * f(t[0]);
                if st(l) < st(best) {
                    self.bits = s;
                    *v = t;
                    best = l;
                }
            }
            s -= 1;
        }
    }

    /// 0x10001040: is `w` already a vertex?
    fn has(&self, w: [f32; 3]) -> bool {
        (0..4).any(|i| self.all_bits & (1 << i) != 0 && self.y[i] == w)
    }

    /// 0x10001150: the closest points on the two shapes.
    fn points(&self) -> ([f32; 3], [f32; 3]) {
        let (mut sum, mut a, mut b) = (0.0f64, [0.0f32; 3], [0.0f32; 3]);
        for i in 0..4 {
            if self.bits & (1 << i) != 0 {
                let d = f(self.det[self.bits as usize][i]);
                sum += d;
                for k in 0..3 {
                    a[k] = st(f(a[k]) + f(self.p[i][k]) * d);
                    b[k] = st(f(self.q[i][k]) * d + f(b[k]));
                }
            }
        }
        let k = 1.0 / sum;
        (a.map(|x| st(f(x) * k)), b.map(|x| st(f(x) * k)))
    }

    fn keep(&mut self, p: [f32; 3], q: [f32; 3]) {
        self.p[self.last] = p;
        self.q[self.last] = q;
    }

    fn affinely_dependent(&self) -> bool {
        let s = self.all_bits as usize;
        let mut sum = 0.0f64;
        for i in 0..4 {
            if s & (1 << i) != 0 {
                sum += f(self.det[s][i]);
            }
        }
        sum <= 0.0
    }
}

fn sub(p: [f32; 3], q: [f32; 3]) -> [f64; 3] {
    [f(p[0]) - f(q[0]), f(p[1]) - f(q[1]), f(p[2]) - f(q[2])]
}

/// (v1² + v2²) + v0², the order of 0x1000b027 / 0x1000b404.
fn len2(v: [f32; 3]) -> f64 {
    f(v[1]) * f(v[1]) + f(v[2]) * f(v[2]) + f(v[0]) * f(v[0])
}

/// 0x1000ae40 (`this` = `b` in EAX, `a` its first argument): the closest
/// points of `a` and `b` (on `a`, on `b`). The search direction is
/// p − q, p = a.support(−v) (kept at +0x1c0), q = b.support(v) (+0x1f0);
/// w's dot with v is taken before w is stored. `None` when the shapes are
/// farther apart than 1e15 (vw² > dist·1e30).
fn closest_points(a: &Placed, b: &Placed) -> Option<([f32; 3], [f32; 3])> {
    let mut g = Gjk::new();
    let mut v = [0.0f32; 3];
    let mut dist = f32::MAX;
    loop {
        let p = a.support([-v[0], -v[1], -v[2]]);
        let q = b.support(v);
        let we = sub(p, q);
        let w = we.map(st);
        let vw = we[1] * f(v[1]) + we[2] * f(v[2]) + we[0] * f(v[0]);
        if vw > 0.0 && vw * vw > f(dist) * BIG {
            return None;
        }
        if g.has(w) {
            break;
        }
        if !(REL * f(dist) < f(dist) - f(st(vw))) {
            break;
        }
        g.add(w);
        g.keep(p, q);
        if g.affinely_dependent() {
            break;
        }
        let Some(nv) = g.closest() else { break };
        v = nv;
        let prev = f(dist);
        let d = len2(v);
        dist = st(d);
        if prev - d <= prev * EPS {
            g.backup(&mut v);
            break;
        }
        if g.bits == 15 || !(f(g.maxlen2) * ABS < d) {
            break;
        }
    }
    Some(g.points())
}

/// 0x1000bff0 (`a` in EAX, `b` its first argument): with the shapes
/// overlapping, the least overlap f = (b.support(d) − a.support(−d))·d
/// over the 42 directions of 0x100128c0 (the first smallest kept; the
/// kept f stored as a float), `a` moved by d·(f + 1), the closest points
/// of the moved `a` and `b` (0x1000ae40), and from them the contact
/// points (on `a`, on `b`): with n = (pa − pb)/|pa − pb| (left unscaled
/// when |pa − pb| ≤ 1e-5, 0x1000d28c), pa' = pb + n·(|pa − pb| − n·s).
fn penetration(a: &Placed, b: &Placed, dirs: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut best = BIG as f32;
    let mut dir = [0.0f32; 3];
    for &d in dirs {
        let sa = a.support([-d[0], -d[1], -d[2]]);
        let sb = b.support(d);
        let e = sub(sb, sa);
        let x = e[1] * f(d[1]) + e[0] * f(d[0]) + e[2] * f(d[2]);
        if f(best) > x {
            best = st(x);
            dir = d;
        }
    }
    let k = f(best) + 1.0;
    let se = dir.map(|x| f(x) * k);
    let s = se.map(|x| f(st(x)));
    let moved = a.moved(se);
    let (pa, pb) = closest_points(&moved, b).unwrap_or(([0.0; 3], [0.0; 3]));
    let w = sub(pa, pb);
    let len = (w[2] * w[2] + w[1] * w[1] + w[0] * w[0]).sqrt();
    let n = if len > ABS {
        let k = 1.0 / len;
        w.map(|x| x * k)
    } else {
        w
    };
    let gap = len - (n[2] * s[2] + n[1] * s[1] + n[0] * s[0]);
    ([st(n[0] * gap + f(pb[0])), st(n[1] * gap + f(pb[1])), st(n[2] * gap + f(pb[2]))], pb)
}

/// What `xTraceable::Intersecting` (0x1000bd70) gives `ePenetration`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Penetration {
    /// +0: the contact point (on `a`).
    pub point: [f32; 3],
    /// +0xc: the unit normal, from the point towards `b`'s point.
    pub normal: [f32; 3],
    /// +0x18: the depth.
    pub depth: f32,
}

/// 0x1000bd70 -> 0x1000b2a0: a GJK test from v = 0 (false once w·v > 0,
/// the simplex degenerates or stops shrinking); when v gets small enough
/// or the simplex is full, the contact of 0x1000bff0.
pub fn intersecting(a: &Placed, b: &Placed, dirs: &[[f32; 3]]) -> Option<Penetration> {
    let mut g = Gjk::new();
    let mut v = [0.0f32; 3];
    let mut dist = f32::MAX;
    loop {
        let p = a.support([-v[0], -v[1], -v[2]]);
        let q = b.support(v);
        let we = sub(p, q);
        if we[1] * f(v[1]) + we[2] * f(v[2]) + we[0] * f(v[0]) > 0.0 {
            return None;
        }
        g.add(we.map(st));
        g.keep(p, q);
        if g.affinely_dependent() {
            return None;
        }
        v = g.closest()?;
        let prev = f(dist);
        let d = len2(v);
        dist = st(d);
        if prev - d <= prev * EPS {
            return None;
        }
        if g.bits == 15 || !(f(g.maxlen2) * ABS < d) {
            break;
        }
    }
    let (pa, pb) = penetration(a, b, dirs);
    let w = [st(f(pb[0]) - f(pa[0])), st(f(pb[1]) - f(pa[1])), st(f(pb[2]) - f(pa[2]))];
    let l2 = st(f(w[0]) * f(w[0]) + f(w[2]) * f(w[2]) + f(w[1]) * f(w[1]));
    if !(1e-10f32 < l2) {
        return Some(Penetration { point: pa, normal: [0.0, 0.0, 1.0], depth: 0.0 });
    }
    let len = f(l2).sqrt();
    let k = 1.0 / len;
    Some(Penetration { point: pa, normal: [st(f(w[0]) * k), st(f(w[1]) * k), st(k * f(w[2]))], depth: st(len) })
}

/// The 42 directions at 0x100128c0, as traceable.dll's static
/// initializer 0x1000c500 (in the CRT list at 0x1000d1b0) stores them,
/// bit for bit [O, REA decompile with a function seed]: unit vectors
/// (to about 1e-5), (0, 0, -1) first.
const DIRS: [[u32; 3]; 42] = [
    [0x00000000, 0x00000000, 0xbf800000],
    [0x3f393e60, 0xbf0695ea, 0xbee4f9e4],
    [0xbe8d82ba, 0xbf59c422, 0xbee4f9e4],
    [0xbf64f91a, 0x00000000, 0xbee4f97f],
    [0xbe8d82ba, 0x3f59c422, 0xbee4fa05],
    [0x3f393e60, 0x3f0695ea, 0xbee4f9e4],
    [0x3e8d82ba, 0xbf59c422, 0x3ee4fa05],
    [0xbf393e60, 0xbf0695ea, 0x3ee4f9e4],
    [0xbf393e60, 0x3f0695ea, 0x3ee4f9e4],
    [0x3e8d82ba, 0x3f59c422, 0x3ee4f9e4],
    [0x3f64f91a, 0x00000000, 0x3ee4f97f],
    [0x00000000, 0x00000000, 0x3f800000],
    [0x3ed9c3f0, 0xbe9e36b1, 0xbf59c476],
    [0xbe265ade, 0xbeffff58, 0xbf59c476],
    [0x3e8696c4, 0xbf4f1b69, 0xbf0696c4],
    [0x3ed9c3f0, 0x3e9e36b1, 0xbf59c476],
    [0x3f59c411, 0x00000000, 0xbf0696a2],
    [0xbf06963e, 0x00000000, 0xbf59c454],
    [0xbf302d38, 0xbeffff9b, 0xbf0696a2],
    [0xbe265ade, 0x3effff58, 0xbf59c476],
    [0xbf302d38, 0x3effff9b, 0xbf0696a2],
    [0x3e8696c4, 0x3f4f1b69, 0xbf0696c4],
    [0x3f737889, 0x3e9e36f4, 0x00000000],
    [0x3f737889, 0xbe9e36f4, 0x00000000],
    [0x3f167925, 0xbf4f1bbd, 0x00000000],
    [0x00000000, 0xbf800000, 0x00000000],
    [0xbf167925, 0xbf4f1bbd, 0x00000000],
    [0xbf737889, 0xbe9e36f4, 0x00000000],
    [0xbf737889, 0x3e9e36f4, 0x00000000],
    [0xbf167925, 0x3f4f1bbd, 0x00000000],
    [0x00000000, 0x3f800000, 0x00000000],
    [0x3f167925, 0x3f4f1bbd, 0x00000000],
    [0x3f302d38, 0xbeffff9b, 0x3f0696a2],
    [0xbe8696c4, 0xbf4f1b69, 0x3f0696c4],
    [0xbf59c411, 0x00000000, 0x3f0696a2],
    [0xbe8696c4, 0x3f4f1b69, 0x3f0696c4],
    [0x3f302d38, 0x3effff9b, 0x3f0696a2],
    [0x3f06963e, 0x00000000, 0x3f59c454],
    [0x3e265ade, 0xbeffff58, 0x3f59c476],
    [0xbed9c3f0, 0xbe9e36b1, 0x3f59c476],
    [0xbed9c3f0, 0x3e9e36b1, 0x3f59c476],
    [0x3e265ade, 0x3effff58, 0x3f59c476],
];

/// [`DIRS`] as floats, in the table's order (the first smallest overlap
/// wins, so the order matters for ties).
pub fn directions() -> Vec<[f32; 3]> {
    DIRS.iter().map(|d| d.map(f32::from_bits)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intersecting_d(a: &Placed, b: &Placed) -> Option<Penetration> {
        intersecting(a, b, &directions())
    }

    fn at(x: f32, y: f32, z: f32) -> [f32; 12] {
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z]
    }

    #[test]
    fn there_are_42_unit_directions() {
        let d = directions();
        assert_eq!(d.len(), 42);
        assert!(d.iter().all(|v| ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) - 1.0).abs() < 1e-4));
        assert_eq!(d[0], [0.0, 0.0, -1.0]);
    }

    #[test]
    fn apart_boxes_do_not_touch() {
        let b = Convex::Box([1.0; 3]);
        assert!(intersecting_d(&Placed { shape: &b, m: at(0.0, 0.0, 0.0) }, &Placed { shape: &b, m: at(2.5, 0.0, 0.0) }).is_none());
    }

    #[test]
    fn stacked_boxes_touch_along_z() {
        let b = Convex::Box([1.0; 3]);
        let p = intersecting_d(&Placed { shape: &b, m: at(0.0, 0.0, 0.0) }, &Placed { shape: &b, m: at(0.2, 0.1, 1.9) }).expect("overlap");
        assert!((p.depth - 0.1).abs() < 1e-3, "{p:?}");
        assert!(p.normal[2].abs() > 0.99, "{p:?}");
    }

    #[test]
    fn a_sphere_in_a_box_corner() {
        let b = Convex::Box([1.0; 3]);
        let s = Convex::Sphere(0.5);
        let p = intersecting_d(&Placed { shape: &b, m: at(0.0, 0.0, 0.0) }, &Placed { shape: &s, m: at(1.3, 0.0, 0.0) }).expect("overlap");
        assert!((p.depth - 0.2).abs() < 1e-2, "{p:?}");
        assert!(p.normal[0].abs() > 0.9, "{p:?}");
    }

    #[test]
    fn cylinder_and_polyhedron_supports() {
        let c = Convex::Cylinder { r: 2.0, hh: 1.0 };
        assert_eq!(c.support([0.0, 3.0, -1.0]), [0.0, 2.0, -1.0]);
        let p = Convex::Poly(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]]);
        assert_eq!(p.support([0.1, 1.0, 0.0]), [0.0, 2.0, 0.0]);
    }
}
