//! Terrain regions of the path network (scene.dll, REA): the heightfield's
//! pass-ability bits, its slope levels (`eHeightmap::BuildNormals`
//! 0x100b41f0) and the quadtree of cost regions (0x100faca0 → 0x100f9b90,
//! regions inserted by 0x100f9ad0 as owned boxes). See docs/simulation.md
//! §3.2-3.3.
//!
//! Arithmetic follows the x87 code with the game's 24-bit precision
//! control: every operation is rounded to f32 (`st`), except `acos`
//! (the CRT's `_CIacos`), taken in f64.

use crate::loco::V2;
use crate::num::{st, trunc0};
use crate::pather::{Cell, Profile};
use crate::pnet::{Network, Shape};

/// `ePPEnum`: the pass-ability types registered by 0x100a75c0 (undef 0 ..
/// deep_water 5) and `set/land_pp_types+.set` (fly_over 6).
pub const PP_TYPES: [&str; 7] = ["undef", "ground", "no_pass", "shallow_water", "water", "deep_water", "fly_over"];

/// `EnumPP` (0x100a6bc0): the type of a pass-ability name; an unknown one
/// warns and gives 0.
pub fn pp_of(name: &str) -> u8 {
    PP_TYPES.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or(0) as u8
}

fn w(x: f32) -> f64 {
    x as f64
}

/// `eHeightIntegrator` (0x100a62f0 Reset, 0x100a6330 Integrate,
/// 0x100a6390 EvaluatePlane): least squares of z = a x + b y + c.
#[derive(Default, Clone, Copy)]
struct Integrator {
    n: i32,
    sx: f32,
    sy: f32,
    sxx: f32,
    syy: f32,
    sxy: f32,
    sxz: f32,
    syz: f32,
    sz: f32,
}

impl Integrator {
    fn integrate(&mut self, x: f32, y: f32, z: f32) {
        let a = |s: f32, v: f64| st(v + w(s));
        self.sx = a(self.sx, w(x));
        self.sxx = a(self.sxx, w(st(w(x) * w(x))));
        self.sy = a(self.sy, w(y));
        self.syy = a(self.syy, w(st(w(y) * w(y))));
        self.sxy = a(self.sxy, w(st(w(y) * w(x))));
        self.sz = a(self.sz, w(z));
        self.sxz = a(self.sxz, w(st(w(z) * w(x))));
        self.n += 1;
        self.syz = a(self.syz, w(st(w(z) * w(y))));
    }

    /// The plane's x and y slopes (+0x24, +0x28), or None when the
    /// determinant is below 1e-5.
    fn plane(&self) -> Option<(f32, f32)> {
        let m = |a: f32, b: f32| st(w(a) * w(b));
        let ad = |a: f32, b: f32| st(w(a) + w(b));
        let sb = |a: f32, b: f32| st(w(a) - w(b));
        let n = self.n as f32;
        let (sx, sy, sxx, syy, sxy, sxz, syz, sz) = (self.sx, self.sy, self.sxx, self.syy, self.sxy, self.sxz, self.syz, self.sz);
        let f5 = m(sy, sy);
        let f2 = m(sxy, sxy);
        let f3 = m(sxy, sx);
        let f6 = m(sx, sx);
        let inner = sb(m(m(syy, n), sxx), m(n, f2));
        let det = sb(sb(ad(ad(m(sy, f3), m(sy, f3)), inner), m(syy, f6)), m(f5, sxx));
        if det.abs() < 1e-5 {
            return None;
        }
        let inv = st(1.0 / w(det));
        let a = m(sb(ad(sb(ad(m(m(syy, sxz), n), m(sb(m(sy, sx), m(n, sxy)), syz)), m(m(syy, sz), sx)), m(m(sz, sy), sxy)), m(sxz, f5)), inv);
        let c = sb(sb(m(m(sxz, n), sxy), m(sz, f3)), m(m(sxz, sy), sx));
        let inner = sb(ad(m(m(sy, sz), sxx), c), m(m(syz, sxx), n));
        let b = -m(ad(m(syz, f6), inner), inv);
        Some((a, b))
    }
}

/// `Vec3::K`'s z, the normal of a cell without a plane.
const K_Z: f32 = 1.0;
/// 0x101221c8: radians to slope levels (5.625 degrees each).
const LEVELS_PER_RADIAN: f32 = f32::from_bits(0x4122_f983);
/// 0x101aaf44.
const NORMAL_EPS: f32 = f32::from_bits(0x2edb_e6fe);
/// The nine samples of the plane fit, in the game's order.
const OFFSETS: [(i32, i32); 9] = [(-3, 0), (-2, 2), (0, 3), (2, 2), (3, 0), (2, -2), (0, -3), (-2, -2), (0, 0)];

/// The heightfield the network reads (eHeightmap's grid).
#[derive(Debug, Clone)]
pub struct Field {
    pub w: usize,
    pub h: usize,
    /// Sample spacing (m).
    pub cell: f32,
    /// eHeightmap +0x24 / +0x28: sample (0, 0) sits at (-off[0], -off[1]).
    pub off: [f32; 2],
    pub cells: Vec<Cell>,
}

impl Field {
    /// The cost walks' view of the field (`m2_sim::cost`): the cells' class
    /// and slope words.
    pub fn cost_grid(&self) -> crate::cost::CostGrid {
        crate::cost::CostGrid { spacing: self.cell, off: self.off, w: self.w as i32, h: self.h as i32, cells: self.cells.iter().map(|c| c.bits).collect() }
    }

    pub fn cell(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.w + x]
    }

    /// `BuildNormals` (0x100b41f0) over the samples from `lo - 3` to
    /// `hi + 3` (clamped, inclusive): each sample's slope level from the
    /// plane through its nine neighbours at ±3 / ±2 samples.
    pub fn build_normals(&mut self, lo: (i64, i64), hi: (i64, i64)) {
        let cl = |v: i64, max: usize| v.clamp(0, max as i64 - 1);
        let (x0, y0) = (cl(lo.0 - 3, self.w), cl(lo.1 - 3, self.h));
        let (x1, y1) = (cl(hi.0 + 3, self.w), cl(hi.1 + 3, self.h));
        let inv = st(1.0 / w(self.cell));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = self.cell(x as usize, y as usize);
                let mut nz = K_Z;
                if !c.no_data() {
                    let mut g = Integrator::default();
                    for (dx, dy) in OFFSETS {
                        let nx = cl(x + dx as i64, self.w) as usize;
                        let ny = cl(y + dy as i64, self.h) as usize;
                        let n = self.cell(nx, ny);
                        if n.no_data() {
                            continue;
                        }
                        // 0x101221ac: 0.01 as f32.
                        let hn = st(w(0.01f32) * n.height_cm as f64);
                        let hc = st(w(0.01f32) * c.height_cm as f64);
                        let dz = st(w(st(w(hn) - w(hc))) * w(inv));
                        g.integrate(dx as f32, dy as f32, dz);
                    }
                    if g.n >= 3 {
                        if let Some((a, b)) = g.plane() {
                            let (a, b) = (-a, -b);
                            let s = st(w(st(w(b) * w(b))) + w(st(w(a) * w(a))));
                            let s1 = st(w(s) + 1.0);
                            if NORMAL_EPS < s1 {
                                nz = st(1.0 / w(st(w(s1).sqrt())));
                            }
                        }
                    }
                }
                let v = st(w(nz).clamp(-1.0, 1.0).acos() * w(LEVELS_PER_RADIAN));
                let level = trunc0(v as f64).clamp(0, 15) as u16;
                let i = y as usize * self.w + x as usize;
                self.cells[i].bits = (self.cells[i].bits & !0x7800) | (level << 11);
            }
        }
    }

    /// The sample under `p` costs 100000 (an impassable region) for
    /// `profile`; outside the field, true.
    pub fn impassable(&self, p: V2, profile: &Profile) -> bool {
        let x = ((w(p.x) + w(self.off[0])) / w(self.cell)).floor();
        let y = ((w(p.y) + w(self.off[1])) / w(self.cell)).floor();
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 {
            return true;
        }
        let mut c = [0.0; 8];
        self.leaf(x as usize, y as usize, std::slice::from_ref(profile), &mut c);
        c[0] >= 100000.0
    }

    /// Leaf costs of sample (x, y) per slot (0x100f9b90): `S + T + 1`,
    /// 100000 when either is negative; pp 4 and 5 (water) take no slope.
    fn leaf(&self, x: usize, y: usize, profiles: &[Profile], out: &mut [f32; 8]) {
        let c = self.cell(x, y);
        let pp = (c.bits & 0xf) as usize;
        for (s, p) in profiles.iter().enumerate() {
            let t = p.terrain[pp];
            out[s] = if t < 0.0 {
                100000.0
            } else {
                let sl = if (4..=5).contains(&pp) { 0.0 } else { p.slope[((c.bits >> 11) & 0xf) as usize] };
                if sl < 0.0 { 100000.0 } else { st(w(st(w(sl) + w(t))) + 1.0) }
            };
        }
    }

    /// 0x100f9b90 on the rectangle `r` (samples, end exclusive): fills
    /// `out` and returns whether the whole rectangle has those costs;
    /// regions that are not merged upwards go to `emit` as they close.
    fn quad(&self, r: [i64; 4], profiles: &[Profile], out: &mut [f32; 8], emit: &mut dyn FnMut([i64; 4], [f32; 8])) -> bool {
        let ns = profiles.len();
        if r[0] < 0 || r[0] >= self.w as i64 || r[1] < 0 || r[1] >= self.h as i64 {
            *out = [0.0; 8];
            return false;
        }
        if r[2] - r[0] == 1 && r[3] - r[1] == 1 {
            self.leaf(r[0] as usize, r[1] as usize, profiles, out);
            let max = out[..ns].iter().fold(0.0f32, |m, &c| if m < c { c } else { m });
            return (max - 1.0).abs() > 1e-5;
        }
        let half = (r[2] - r[0]) / 2;
        let mut rects = [[0i64; 4]; 4];
        let mut costs = [[0f32; 8]; 4];
        let mut flags = [false; 4];
        for i in 0..4 {
            let x0 = r[0] + if i & 1 != 0 { half } else { 0 };
            let y0 = r[1] + if i & 2 != 0 { half } else { 0 };
            rects[i] = [x0, y0, x0 + half, y0 + half];
            flags[i] = self.quad(rects[i], profiles, &mut costs[i], emit);
        }
        let same = |a: usize, b: usize| costs[a][..ns] == costs[b][..ns];
        let uniform = (0..4).all(|i| flags[i] && same(0, i));
        *out = costs[0];
        if !uniform {
            for (a, b) in [(0, 1), (1, 3), (2, 3), (0, 2)] {
                if flags[a] && flags[b] && same(a, b) {
                    flags[a] = false;
                    flags[b] = false;
                    emit([rects[a][0], rects[a][1], rects[b][2], rects[b][3]], costs[a]);
                }
            }
            for i in 0..4 {
                if flags[i] {
                    emit(rects[i], costs[i]);
                }
            }
        }
        uniform
    }

    /// The cost regions of `rect` (0x100faca0 for the whole field: a
    /// power-of-two square from (0, 0)), in the order the game inserts
    /// them.
    pub fn regions(&self, rect: [i64; 4], profiles: &[Profile]) -> Vec<([i64; 4], [f32; 8])> {
        let mut v = Vec::new();
        let mut out = [0.0; 8];
        self.quad(rect, profiles, &mut out, &mut |r, c| v.push((r, c)));
        v
    }

    /// The square 0x100faca0 starts from.
    pub fn root(&self) -> [i64; 4] {
        let m = self.w.max(self.h).max(1);
        [0, 0, m.next_power_of_two() as i64, m.next_power_of_two() as i64]
    }

    /// 0x100f9ad0: the box of region `r`, shrunk by the network's
    /// inflation so that inflating it gives the samples' own edges.
    pub fn region_box(&self, r: [i64; 4], inflate: f32) -> Shape {
        let e = |i: i64, o: f32| st(w(st(i as f64 * w(self.cell))) - w(o));
        let ir = -inflate;
        let min = V2::new(st(w(e(r[0], self.off[0])) - w(ir)), st(w(e(r[1], self.off[1])) - w(ir)));
        let max = V2::new(st(w(ir) + w(e(r[2], self.off[0]))), st(w(ir) + w(e(r[3], self.off[1]))));
        Shape::Box { min, max }
    }

    /// Insert the regions of the whole field into `net` (owned boxes).
    pub fn insert_regions(&self, net: &mut Network, profiles: &[Profile]) -> usize {
        let mut n = 0;
        for (r, c) in self.regions(self.root(), profiles) {
            if net.insert_shape(&self.region_box(r, net.inflate), &c, true).is_some() {
                n += 1;
            }
        }
        n
    }
    /// The samples (end exclusive, clamped to the field) whose slope
    /// levels follow from heights in `r`: BuildNormals reads ±3 samples.
    pub fn normals_reach(&self, r: [i64; 4]) -> [i64; 4] {
        [(r[0] - 3).max(0), (r[1] - 3).max(0), (r[2] + 3).min(self.w as i64), (r[3] + 3).min(self.h as i64)]
    }

    /// The building-ground flattening of 0x54e8b0 on the samples: the
    /// `build_area` box (centre `c`, unit axis `axis`, half sizes `half`)
    /// takes height `z` inside; outside, at `d = max(|local x| - hx,
    /// |local y| - hy)`, a sample moves to `(1 - f) z + f h` with
    /// `f = d / max(max(hx, hy) / 2, 3)` while `f < 1`. The game changes
    /// the vertices of the land mesh and re-reads the heightmap from them
    /// (0x54f2a0, 0x54e440 per triangle, eLand::UpdateHeightmap; the port's
    /// m2 world::build::LandMesh). This is the stand-in for a world without
    /// a land mesh: the samples take the vertices' place. Returns the
    /// changed samples (index, new height, cm) and their rectangle, with
    /// the slope levels rebuilt around them.
    pub fn flatten(&mut self, c: V2, axis: V2, half: V2, z: f32) -> (Vec<(usize, i16)>, Option<[i64; 4]>) {
        let (hx, hy) = (half.x, half.y);
        let t = (hx.max(hy) * 0.5).max(3.0);
        let reach = st((w(hx) * w(hx) + w(hy) * w(hy)).sqrt() + w(t));
        let cell = |v: f32, o: f32| ((w(v) + w(o)) / w(self.cell)).floor() as i64;
        let x0 = cell(c.x - reach, self.off[0]).max(0);
        let y0 = cell(c.y - reach, self.off[1]).max(0);
        let x1 = (cell(c.x + reach, self.off[0]) + 2).min(self.w as i64);
        let y1 = (cell(c.y + reach, self.off[1]) + 2).min(self.h as i64);
        let mut out = Vec::new();
        let mut r: Option<[i64; 4]> = None;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y as usize * self.w + x as usize;
                let cl = self.cells[i];
                if cl.no_data() {
                    continue;
                }
                let px = st(x as f64 * w(self.cell) - w(self.off[0]));
                let py = st(y as f64 * w(self.cell) - w(self.off[1]));
                let (dx, dy) = (st(w(px) - w(c.x)), st(w(py) - w(c.y)));
                let lx = st(w(st(w(st(w(dx) * w(axis.x))) + w(st(w(axis.y) * w(dy))))).abs() - w(hx));
                let ly = st(w(st(w(st(w(axis.y) * w(dx))) - w(st(w(axis.x) * w(dy))))).abs() - w(hy));
                let h = cl.height_cm as f32 * 0.01;
                let nh = if lx < 0.0 && ly < 0.0 {
                    z
                } else {
                    let f = st(w(lx.max(ly)) / w(t));
                    if f >= 1.0 {
                        continue;
                    }
                    st(w(st((1.0 - w(f)) * w(z))) + w(st(w(h) * w(f))))
                };
                let cm = (w(nh) * 100.0).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
                if cm == cl.height_cm {
                    continue;
                }
                self.cells[i].height_cm = cm;
                out.push((i, cm));
                r = Some(match r {
                    None => [x, y, x + 1, y + 1],
                    Some(q) => [q[0].min(x), q[1].min(y), q[2].max(x + 1), q[3].max(y + 1)],
                });
            }
        }
        if let Some(q) = r {
            self.build_normals((q[0], q[1]), (q[2] - 1, q[3] - 1));
        }
        (out, r)
    }

    /// The sample rectangle of a region box inserted by
    /// [`Field::insert_regions`] (its inflated vertices are the samples'
    /// edges).
    pub fn rect_of(&self, verts: &[V2]) -> Option<[i64; 4]> {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for v in verts {
            x0 = x0.min(v.x);
            y0 = y0.min(v.y);
            x1 = x1.max(v.x);
            y1 = y1.max(v.y);
        }
        if verts.is_empty() {
            return None;
        }
        let c = |v: f32, o: f32| ((w(v) + w(o)) / w(self.cell)).round() as i64;
        Some([c(x0, self.off[0]), c(y0, self.off[1]), c(x1, self.off[0]), c(y1, self.off[1])])
    }

    /// `eHeightmap::PlainToNodeRound`: the sample corner nearest `v`
    /// (as [`Field::rect_of`]).
    fn node_round(&self, v: f32, o: f32) -> i64 {
        ((w(v) + w(o)) / w(self.cell)).round() as i64
    }

    /// A sample corner in the world (`node * spacing - offset`, as
    /// 0x100fa1c0 and 0x100f9ad0 compute it).
    fn corner(&self, i: i64, o: f32) -> f32 {
        st(w(st(i as f64 * w(self.cell))) - w(o))
    }

    /// The landscape change of `xNetwork::OnLandscapeChanged` (0x100f8000
    /// queues world boxes on the network's +0xf8 list; 0x100fa1c0 applies
    /// them first thing in the next query, 0x100faa90) [O, REA pseudocode
    /// of 0x100fa1c0, 0x100f6860, 0x100f9b90, 0x100f9ad0]:
    ///
    /// 1. Each box's corners go to sample corners (PlainToNodeRound); with
    ///    `n` the larger side, `size` is the power of two at or above it
    ///    and the box gives the aligned quad of that size at its first
    ///    corner, plus the quads to its right, above and diagonal when the
    ///    box reaches `size` past the quad's origin on that axis.
    /// 2. Quads another contains are dropped (0x100f6860). Every owned
    ///    region (flag 8) whose box overlaps a quad (strictly) without
    ///    lying inside it adds its own square: its sample rectangle's larger
    ///    side `n` (at least 1) at the corner aligned to `n`; the first
    ///    overlapping quad decides, and the list grows as it goes. Then
    ///    contained quads are dropped again.
    /// 3. Every owned region overlapping a quad shrunk by `Vec2::ID`
    ///    (1 m) on each side is taken out (0x100f7c80, which queues its
    ///    blocks), in obstacle order.
    /// 4. Each quad in list order is run through the quadtree
    ///    (0x100f9b90, whose inserts go straight in, 0x100f9ad0 ->
    ///    0x100f96f0, queuing no blocks); a quad of one cost throughout is
    ///    one region.
    ///
    /// Regions near a quad's edge that the 1 m shrink misses stay and can
    /// lie under new ones, as in the game. Returns the number of regions
    /// inserted less those removed.
    pub fn relandscape(&self, net: &mut Network, profiles: &[Profile], boxes: &[[f32; 4]]) -> isize {
        let mut quads: Vec<[i64; 4]> = Vec::new();
        for b in boxes {
            let (ax, ay) = (self.node_round(b[0], self.off[0]), self.node_round(b[1], self.off[1]));
            let (bx, by) = (self.node_round(b[2], self.off[0]), self.node_round(b[3], self.off[1]));
            let n = (bx - ax).max(by - ay);
            let mut lg = 0u32;
            let mut k = n;
            while k > 1 {
                k >>= 1;
                lg += 1;
            }
            let size = 1i64 << ((((n - 1) & n) != 0) as u32 + lg);
            let (ox, oy) = (ax & !(size - 1), ay & !(size - 1));
            let (right, up) = (size <= bx - ox, size <= by - oy);
            quads.push([ox, oy, ox + size, oy + size]);
            if right {
                quads.push([ox + size, oy, ox + 2 * size, oy + size]);
            }
            if up {
                quads.push([ox, oy + size, ox + size, oy + 2 * size]);
            }
            if right && up {
                quads.push([ox + size, oy + size, ox + 2 * size, oy + 2 * size]);
            }
        }
        let drop_contained = |q: &mut Vec<[i64; 4]>| {
            for i in 0..q.len() {
                if q[i][0] < 0 {
                    continue;
                }
                for j in 0..q.len() {
                    let (a, b) = (q[i], q[j]);
                    if i != j && b[0] >= 0 && a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3] {
                        q[j][0] = -1;
                    }
                }
            }
            q.retain(|r| r[0] >= 0);
        };
        let world = |f: &Field, q: [i64; 4]| [f.corner(q[0], f.off[0]), f.corner(q[1], f.off[1]), f.corner(q[2], f.off[0]), f.corner(q[3], f.off[1])];
        let owned = |o: &crate::pnet::Obstacle| o.flags & 8 != 0 && !o.verts.is_empty();
        drop_contained(&mut quads);
        for o in net.obstacles.iter().filter(|o| owned(o)) {
            let b = o.bbox;
            let mut k = 0;
            while k < quads.len() {
                let q = world(self, quads[k]);
                if b[0] < q[2] && q[0] < b[2] && b[1] < q[3] && q[1] < b[3] {
                    let inside = !(b[0] < q[0] || b[1] < q[1] || q[2] < b[2] || q[3] < b[3]);
                    if !inside {
                        let (rx0, ry0) = (self.node_round(b[0], self.off[0]), self.node_round(b[1], self.off[1]));
                        let (rx1, ry1) = (self.node_round(b[2], self.off[0]), self.node_round(b[3], self.off[1]));
                        let n = (rx1 - rx0).max(ry1 - ry0).max(1);
                        let (ox, oy) = (rx0 & !(n - 1), ry0 & !(n - 1));
                        quads.push([ox, oy, ox + n, oy + n]);
                    }
                    break;
                }
                k += 1;
            }
        }
        drop_contained(&mut quads);
        let mut n = 0isize;
        for i in 0..net.obstacles.len() {
            if !owned(&net.obstacles[i]) {
                continue;
            }
            let b = net.obstacles[i].bbox;
            let hit = quads.iter().any(|&q| {
                let q = world(self, q);
                st(w(q[0]) + 1.0) <= b[2] && b[0] <= st(w(q[2]) - 1.0) && st(w(q[1]) + 1.0) <= b[3] && b[1] <= st(w(q[3]) - 1.0)
            });
            if hit {
                net.remove_obstacle(i);
                n -= 1;
            }
        }
        for q in quads {
            let mut out = [0.0; 8];
            let mut found = Vec::new();
            if self.quad(q, profiles, &mut out, &mut |r, c| found.push((r, c))) {
                found.push((q, out));
            }
            for (r, c) in found {
                if net.insert_shape(&self.region_box(r, net.inflate), &c, true).is_some() {
                    n += 1;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::Lcg;
    use crate::pnet::Block;

    fn ground() -> Profile {
        let mut p = Profile { radius: 0.8, priority: 1, slot: 0, ..Default::default() };
        p.terrain[1] = 0.0;
        p.terrain[3] = 1.5;
        p.slope = crate::pather::sample_slope_curve(&[(0.0, 0.0), (25.0, 0.0), (30.0, 2.0), (31.0, -1.0)]);
        p
    }

    /// Per-sample cost of the owned boxes in `net` (1 where none lies).
    fn painted(f: &Field, net: &Network) -> Vec<f32> {
        let mut v = vec![1.0; f.w * f.h];
        for o in net.obstacles.iter().filter(|o| o.flags & 8 != 0 && !o.verts.is_empty()) {
            let r = f.rect_of(&o.verts).unwrap();
            for y in r[1]..r[3] {
                for x in r[0]..r[2] {
                    assert_eq!(v[y as usize * f.w + x as usize], 1.0, "regions overlap at {x},{y}");
                    v[y as usize * f.w + x as usize] = o.costs[0];
                }
            }
        }
        v
    }

    #[test]
    fn flattening_and_relandscape_give_the_regions_of_the_new_land() {
        // A 64 x 64 field of 0.5 m samples: flat, a 2 m high cliff along
        // x = 32 and a pool of shallow water.
        let (n, cell) = (64usize, 0.5f32);
        let mut cells = vec![Cell { height_cm: 0, bits: 1 }; n * n];
        for y in 0..n {
            for x in 0..n {
                let c = &mut cells[y * n + x];
                c.height_cm = if x >= 32 { 200 } else { 0 };
                if (8..14).contains(&x) && (40..50).contains(&y) {
                    c.bits = 3;
                }
            }
        }
        let mut f = Field { w: n, h: n, cell, off: [0.0, 0.0], cells };
        f.build_normals((0, 0), (n as i64, n as i64));
        let p = [ground()];
        let mut net = Network {
            size: 10.0,
            origin: V2::new(0.0, 0.0),
            nx: 4,
            ny: 4,
            slots: 1,
            obstacles: Vec::new(),
            blocks: vec![Block::default(); 16],
            nodes: Vec::new(),
            portals: Vec::new(),
            margin: 0.8,
            inflate: 0.805,
            obstacle_free: Vec::new(),
            node_free: Vec::new(),
            portal_free: Vec::new(),
            pending: Vec::new(),
        };
        f.insert_regions(&mut net, &p);
        net.build(&mut Lcg::new(1));
        let before = painted(&f, &net);
        assert!(before.iter().any(|&c| c >= 100000.0), "the cliff is impassable");
        // A 4 x 3 m building astride the cliff at height 1 m.
        let (changed, r) = f.flatten(V2::new(16.0, 16.0), V2::new(1.0, 0.0), V2::new(2.0, 1.5), 1.0);
        assert!(!changed.is_empty());
        let i = (16.0 / cell) as usize * n + (16.0 / cell) as usize;
        assert_eq!(f.cells[i].height_cm, 100, "inside the box");
        // The changed samples and 3 more around them, as a world box.
        let q = f.normals_reach(r.unwrap());
        let wb = [q[0] as f32 * cell - 1.0, q[1] as f32 * cell - 1.0, q[2] as f32 * cell + 1.0, q[3] as f32 * cell + 1.0];
        f.relandscape(&mut net, &p, &[wb]);
        net.apply_pending(&mut Lcg::new(2));
        let mut fresh = vec![1.0; n * n];
        for (q, c) in f.regions(f.root(), &p) {
            for y in q[1]..q[3] {
                for x in q[0]..q[2] {
                    fresh[y as usize * n + x as usize] = c[0];
                }
            }
        }
        assert_eq!(painted(&f, &net), fresh);
        assert_ne!(fresh, before, "the flattening changed the costs");
    }
}
