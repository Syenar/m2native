//! Path curves (scene.dll `xPather::xTrajectory::eCurveBuilder` and
//! `xLocomotion::ePath`): turn a waypoint polyline into lines and arcs that a
//! unit with turning radii `rMin..R` can follow. See docs/simulation.md §2.6.
//!
//! Every waypoint gets a *rotor*: a circle that touches the waypoint, on the
//! inside of the turn. Its radius steps through levels
//! `rMin + level * (R - rMin) / 5`; level -1 means radius 0 (a sharp corner).
//! Tangent lines join neighbouring rotors; rotors that do not fit are lowered
//! until everything is consistent. The path is then arcs around the rotors
//! (split at each waypoint) and the tangent lines between them.
//!
//! Rounding follows the x87 code (53-bit): values are f64 until the engine
//! stores them into an f32 field.

use crate::loco::V2;
use crate::num::st;

/// 1e-5 as stored (f32).
const EPS: f64 = 1e-5_f32 as f64;
const PI_F: f64 = std::f32::consts::PI as f64;
const TWO_PI_F: f64 = 6.283_185_5_f32 as f64;

fn v(p: V2) -> (f64, f64) {
    (p.x as f64, p.y as f64)
}

/// `(v / |v|)` or `Vec2::I` when `|v|^2 <= 1e-5`, unrounded.
fn norm(x: f64, y: f64) -> (f64, f64) {
    let l2 = x * x + y * y;
    if l2 <= EPS {
        (1.0, 0.0)
    } else {
        let k = 1.0 / l2.sqrt();
        (k * x, k * y)
    }
}

/// `|a - b| <= 1e-5` on both axes.
fn same(a: V2, b: V2) -> bool {
    ((a.x - b.x).abs() as f64) <= EPS && ((a.y - b.y).abs() as f64) <= EPS
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotor {
    /// Centre (+0x00).
    pub pos: V2,
    /// Radius (+0x08); 0 when level < 0.
    pub r: f32,
    /// The waypoint the circle touches (+0x0c).
    pub base: V2,
    /// Unit direction from the waypoint to the centre (+0x14).
    pub dir: V2,
    /// Turn sense (+0x1c); the arc runs with increasing angle when set.
    pub flag: bool,
    /// Entry / exit tangent point found (+0x1d / +0x1e).
    pub has_in: bool,
    pub has_out: bool,
    /// Entry / exit tangent points (+0x20 / +0x28).
    pub tin: V2,
    pub tout: V2,
    /// Radius level (+0x30), step (+0x34) and rMin (+0x38).
    pub level: i32,
    pub step: f32,
    pub r_min: f32,
}

impl Rotor {
    fn blank() -> Self {
        let z = V2::new(0.0, 0.0);
        Rotor { pos: z, r: 0.0, base: z, dir: z, flag: false, has_in: false, has_out: false, tin: z, tout: z, level: 0, step: 0.0, r_min: 0.0 }
    }

    /// Radius for `level` (unrounded) and the centre it gives.
    fn place(&mut self, r: f64) {
        self.r = st(r);
        self.pos = V2::new(st(self.dir.x as f64 * r + self.base.x as f64), st(r * self.dir.y as f64 + self.base.y as f64));
    }

    fn radius_for(&self, level: i32) -> f64 {
        if level < 0 {
            0.0
        } else {
            level as f64 * self.step as f64 + self.r_min as f64
        }
    }

    /// 0x10105280: a path-end rotor at `p` with heading `d`, `q` the
    /// neighbouring waypoint.
    fn setup_end(&mut self, p: V2, d: V2, q: V2) {
        self.base = p;
        let cross = (q.x as f64 - p.x as f64) * d.y as f64 - (q.y as f64 - p.y as f64) * d.x as f64;
        self.flag = cross < 0.0;
        let s = if self.flag { -1.0 } else { 1.0 };
        self.dir = V2::new(st(d.y as f64 * s), st(-(d.x as f64) * s));
    }

    /// 0x10105130: an interior rotor at `b` between `a` and `c`.
    fn setup_mid(&mut self, a: V2, b: V2, c: V2) {
        let (a, bb, cc) = (v(a), v(b), v(c));
        let u1 = norm(bb.0 - a.0, bb.1 - a.1);
        let u2 = norm(cc.0 - bb.0, cc.1 - bb.1);
        let s = norm(u2.0 + u1.0, u2.1 + u1.1);
        self.base = b;
        let cross = (bb.1 - a.1) * (cc.0 - a.0) - (cc.1 - a.1) * (bb.0 - a.0);
        self.flag = cross <= 0.0;
        self.dir = if cross > 0.0 { V2::new(st(s.1), st(-s.0)) } else { V2::new(st(-s.1), st(s.0)) };
    }

    /// 0x10105590: lower the level until the neighbouring waypoint `p` is at
    /// least the radius away from both the centre and this waypoint.
    fn clamp(&mut self, p: V2) {
        let p = v(p);
        while self.level >= 0 {
            let r2 = self.r as f64 * self.r as f64;
            let (cx, cy) = (self.pos.x as f64 - p.0, self.pos.y as f64 - p.1);
            let (bx, by) = (self.base.x as f64 - p.0, self.base.y as f64 - p.1);
            if r2 <= cx * cx + cy * cy && r2 <= bx * bx + by * by {
                return;
            }
            self.level -= 1;
            let r = self.radius_for(self.level);
            self.place(r);
        }
    }

    /// The arc around this rotor from its entry to its exit tangent point.
    fn arc(&self, from: V2, to: V2) -> Arc {
        Arc::new(from, to, self.pos, self.r, self.flag)
    }

    /// 0x10105310: true if the rotor does not fit (its tangent points
    /// coincide, a tangent is missing, the arc is longer than half a turn,
    /// or the waypoint is not on the arc).
    fn is_bad(&self) -> bool {
        if same(self.tin, self.tout) {
            return true;
        }
        if !(self.has_in && self.has_out) {
            return true;
        }
        let arc = self.arc(self.tin, self.tout);
        let sweep = arc.sweep as f64;
        if PI_F < sweep.abs() {
            return true;
        }
        let mut ang = (self.base.y as f64 - self.pos.y as f64).atan2(self.base.x as f64 - self.pos.x as f64) - (sweep * 0.0 + arc.a0 as f64);
        if PI_F < ang {
            ang -= TWO_PI_F;
        } else if ang < -PI_F {
            ang += TWO_PI_F;
        }
        if sweep.abs() < ang.abs() {
            return true;
        }
        ang * sweep < 0.0
    }
}

/// 0x10105410: unit vectors `n` with `n . d = -k` (two solutions), or None.
fn tangent_normals(d: (f64, f64), k: f64) -> Option<[(f64, f64); 2]> {
    let (dx, dy) = d;
    if dx.abs() <= EPS && dy.abs() <= EPS {
        return None;
    }
    let d2 = dx * dx + dy * dy;
    if dx.abs() <= dy.abs() {
        let b = k * dx * 2.0;
        let disc = b * b - (k * k - dy * dy) * d2 * 4.0;
        if !(0.0 < disc || disc == 0.0) {
            return None;
        }
        let inv = 1.0 / (d2 * 2.0);
        let x1 = (-b - disc.sqrt()) * inv;
        let x2 = inv * (disc.sqrt() - b);
        let m = -1.0 / dy;
        Some([(x1, m * (x1 * dx + k)), (x2, m * (x2 * dx + k))])
    } else {
        let b = dy * k * 2.0;
        let disc = b * b - (k * k - dx * dx) * d2 * 4.0;
        if !(0.0 < disc || disc == 0.0) {
            return None;
        }
        let inv = 1.0 / (d2 * 2.0);
        let y1 = (-b - disc.sqrt()) * inv;
        let y2 = inv * (disc.sqrt() - b);
        let m = -1.0 / dx;
        Some([(m * (y1 * dy + k), y1), (m * (y2 * dy + k), y2)])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CurveBuilder {
    pub pts: Vec<V2>,
    pub r_min: f32,
    pub r_max: f32,
    /// `(R - rMin) * 0.2`.
    pub step: f32,
    pub start_dir: Option<V2>,
    pub end_dir: Option<V2>,
    pub rotors: Vec<Rotor>,
}

impl CurveBuilder {
    /// 0x10105b80.
    pub fn new(pts: Vec<V2>, r_min: f32, r_max: f32) -> Self {
        let step = st((r_max as f64 - r_min as f64) * 0.2_f32 as f64);
        CurveBuilder { pts, r_min, r_max, step, start_dir: None, end_dir: None, rotors: Vec::new() }
    }

    fn end_level(has: bool) -> i32 {
        if has {
            5
        } else {
            -1
        }
    }

    fn fresh(&self, level: i32) -> Rotor {
        let mut r = Rotor::blank();
        r.level = level;
        r.step = self.step;
        r.r_min = self.r_min;
        r
    }

    /// 0x10105be0. Needs at least two points.
    pub fn build_rotors(&mut self) {
        let p = self.pts.clone();
        let n = p.len();
        assert!(n >= 2, "a curve needs two points");
        self.rotors.clear();
        let i = V2::new(1.0, 0.0);

        let mut r = self.fresh(Self::end_level(self.start_dir.is_some()));
        r.setup_end(p[0], self.start_dir.unwrap_or(i), p[1]);
        let rad = r.radius_for(r.level);
        r.place(rad);
        r.clamp(p[1]);
        self.rotors.push(r);

        for k in 0..n - 2 {
            let mut r = self.fresh(5);
            r.setup_mid(p[k], p[k + 1], p[k + 2]);
            let rad = 5.0 * self.step as f64 + self.r_min as f64;
            r.place(rad);
            r.clamp(p[k]);
            r.clamp(p[k + 2]);
            self.rotors.push(r);
        }

        let mut r = self.fresh(Self::end_level(self.end_dir.is_some()));
        r.setup_end(p[n - 1], self.end_dir.unwrap_or(i), p[n - 2]);
        let rad = r.radius_for(r.level);
        r.place(rad);
        r.clamp(p[n - 2]);
        self.rotors.push(r);
    }

    /// 0x10105630.
    pub fn build_tangents(&mut self) {
        let n = self.rotors.len();
        for r in &mut self.rotors {
            r.has_in = false;
            r.has_out = false;
        }
        self.rotors[0].tin = self.pts[0];
        self.rotors[0].has_in = true;
        let last = n - 1;
        self.rotors[last].tout = self.pts[last];
        self.rotors[last].has_out = true;
        for i in 0..last {
            let (a, b) = (self.rotors[i], self.rotors[i + 1]);
            let d = (st(a.pos.x as f64 - b.pos.x as f64) as f64, st(a.pos.y as f64 - b.pos.y as f64) as f64);
            let same_sense = a.flag == b.flag;
            let k = if same_sense { a.r as f64 - b.r as f64 } else { a.r as f64 + b.r as f64 };
            let Some(sol) = tangent_normals(d, k) else {
                self.rotors[i].tout = a.base;
                self.rotors[i + 1].tin = b.base;
                continue;
            };
            let sol = sol.map(|(x, y)| (st(x) as f64, st(y) as f64));
            let p = if !a.flag { (sol[0].1, -sol[0].0) } else { (-sol[0].1, sol[0].0) };
            let idx = usize::from((b.pos.x as f64 - a.pos.x as f64) * p.0 + (b.pos.y as f64 - a.pos.y as f64) * p.1 <= 0.0);
            let nv = sol[idx];
            self.rotors[i].tout = V2::new(st(nv.0 * a.r as f64 + a.pos.x as f64), st(nv.1 * a.r as f64 + a.pos.y as f64));
            self.rotors[i + 1].tin = if same_sense {
                V2::new(st(nv.0 * b.r as f64 + b.pos.x as f64), st(nv.1 * b.r as f64 + b.pos.y as f64))
            } else {
                V2::new(st(b.pos.x as f64 - b.r as f64 * nv.0), st(b.pos.y as f64 - nv.1 * b.r as f64))
            };
            self.rotors[i].has_out = true;
            self.rotors[i + 1].has_in = true;
        }
    }

    /// 0x10105e00: rebuild the tangents and lower every rotor that does not
    /// fit, and its neighbours, until all fit.
    pub fn clean_rotors(&mut self) {
        loop {
            self.build_tangents();
            let n = self.rotors.len();
            let mut bad = vec![false; n];
            let mut any = false;
            for j in 0..n {
                if 0.0 < self.rotors[j].r && self.rotors[j].is_bad() {
                    bad[j] = true;
                    if j + 1 < n {
                        bad[j + 1] = true;
                    }
                    if j >= 1 {
                        bad[j - 1] = true;
                    }
                    any = true;
                }
            }
            if !any {
                return;
            }
            for (r, b) in self.rotors.iter_mut().zip(bad) {
                if b && r.level >= 0 {
                    r.level -= 1;
                    let rad = r.radius_for(r.level);
                    r.place(rad);
                }
            }
        }
    }

    /// 0x10106030: collapse rotors whose arc, or whose connecting line, is
    /// impassable (cost >= 100000), then clean again. `blocked` stands for
    /// the pather's passage cost check (`xPather::PassageCost` over the
    /// trajectory from 0 to 1), called for each arc and line in turn.
    pub fn check_passability(&mut self, mut blocked: impl FnMut(&Traj) -> bool) {
        let n = self.rotors.len();
        for i in 0..n {
            let r = self.rotors[i];
            if 0.0 < r.r && blocked(&Traj::Arc(r.arc(r.tin, r.tout))) {
                self.collapse(i);
            }
            if i + 1 != n {
                let line = Line::new(self.rotors[i].tout, self.rotors[i + 1].tin);
                if blocked(&Traj::Line(line)) {
                    self.collapse(i);
                    self.collapse(i + 1);
                }
            }
        }
        self.clean_rotors();
    }

    fn collapse(&mut self, i: usize) {
        let r = &mut self.rotors[i];
        r.level = -1;
        r.place(0.0);
    }
}

/// `eLine` (0x10107c90).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub a: V2,
    pub d: V2,
    pub dir: V2,
    pub len: f32,
}

impl Line {
    pub fn new(a: V2, b: V2) -> Self {
        let d = V2::new(st(b.x as f64 - a.x as f64), st(b.y as f64 - a.y as f64));
        let l2 = d.x as f64 * d.x as f64 + d.y as f64 * d.y as f64;
        if EPS < l2 {
            let l = l2.sqrt();
            let k = 1.0 / l;
            Line { a, d, dir: V2::new(st(d.x as f64 * k), st(k * d.y as f64)), len: st(l) }
        } else {
            Line { a, d, dir: V2::new(1.0, 0.0), len: 0.0 }
        }
    }
    pub fn position(&self, t: f32) -> V2 {
        V2::new(st(self.d.x as f64 * t as f64 + self.a.x as f64), st(t as f64 * self.d.y as f64 + self.a.y as f64))
    }
    pub fn tangent(&self) -> V2 {
        self.dir
    }
}

/// `eArc` (0x10108210, the from/to/centre/radius/sense constructor).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    pub c: V2,
    pub r: f32,
    pub a0: f32,
    pub sweep: f32,
    pub len: f32,
}

impl Arc {
    pub fn new(from: V2, to: V2, c: V2, r: f32, flag: bool) -> Self {
        let a0 = (from.y as f64 - c.y as f64).atan2(from.x as f64 - c.x as f64);
        let mut a1 = (to.y as f64 - c.y as f64).atan2(to.x as f64 - c.x as f64);
        if flag {
            if a1 < a0 {
                a1 += TWO_PI_F;
            }
        } else if a0 < a1 {
            a1 -= TWO_PI_F;
        }
        Arc { c, r, a0: st(a0), sweep: st(a1 - a0), len: st((a1 - a0).abs() * r as f64) }
    }
    fn angle(&self, t: f32) -> f64 {
        st(self.sweep as f64 * t as f64 + self.a0 as f64) as f64
    }
    /// 0x10107e80.
    pub fn position(&self, t: f32) -> V2 {
        let a = self.angle(t);
        let (cs, sn) = (st(a.cos()) as f64, st(a.sin()) as f64);
        let r = self.r as f64;
        V2::new(st(self.c.x as f64 + cs * r), st(r * sn + self.c.y as f64))
    }
    /// 0x101082a0.
    pub fn tangent(&self, t: f32) -> V2 {
        let a = self.angle(t);
        let (cs, sn) = (st(a.cos()), st(a.sin()));
        if self.sweep < 0.0 {
            V2::new(sn, -cs)
        } else {
            V2::new(-sn, cs)
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Traj {
    Line(Line),
    Arc(Arc),
}

impl Traj {
    pub fn len(&self) -> f32 {
        match self {
            Traj::Line(l) => l.len,
            Traj::Arc(a) => a.len,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0.0
    }
    pub fn position(&self, t: f32) -> V2 {
        match self {
            Traj::Line(l) => l.position(t),
            Traj::Arc(a) => a.position(t),
        }
    }
    pub fn tangent(&self, t: f32) -> V2 {
        match self {
            Traj::Line(l) => l.tangent(),
            Traj::Arc(a) => a.tangent(t),
        }
    }
}

pub const STOP: u32 = 0x100;
pub const CORNER: u32 = 0x200;

/// One `eTask` of an `xLocomotion::ePath`.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Seg {
    pub traj: Traj,
    /// Waypoint tag (low byte) | STOP | CORNER.
    pub flags: u32,
    /// Path distance from the start to the end of the next STOP segment.
    pub to_stop: f32,
}

/// `ePath::Create` (0x10106e60): arcs around each rotor, split at its
/// waypoint, and lines between rotors whose tangent points differ.
pub fn create(b: &CurveBuilder) -> Vec<Seg> {
    let mut segs = Vec::new();
    let seg = |traj, tag: i64| Seg { traj, flags: (tag as u32) & 0xff, to_stop: 0.0 };
    let n = b.rotors.len();
    for i in 0..n {
        let r = b.rotors[i];
        if 0.0 < r.r {
            if !same(r.tin, r.base) {
                segs.push(seg(Traj::Arc(r.arc(r.tin, r.base)), i as i64 - 1));
            }
            if !same(r.base, r.tout) {
                segs.push(seg(Traj::Arc(r.arc(r.base, r.tout)), i as i64));
            }
        }
        if i + 1 != n {
            let next = b.rotors[i + 1].tin;
            let dx = (r.tout.x - next.x).abs() as f64;
            let dy = (r.tout.y - next.y).abs() as f64;
            #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN counts as different
            let differs = EPS < dx || !(dy <= EPS);
            if differs {
                segs.push(seg(Traj::Line(Line::new(r.tout, next)), i as i64));
            }
        }
    }
    if segs.is_empty() {
        segs.push(seg(Traj::Line(Line::new(b.rotors[0].tout, b.rotors[1].tin)), 0));
    }
    segs
}

/// `ePath::Build` (0x101068a0): STOP/CORNER flags and distances to stops.
pub fn build(segs: &mut [Seg]) {
    let n = segs.len();
    if n == 0 {
        return;
    }
    segs[0].flags |= CORNER;
    let lim = st((0.005_f32 as f64).cos()) as f64;
    for i in 0..n - 1 {
        let a = segs[i].traj.tangent(1.0);
        let b = segs[i + 1].traj.tangent(0.0);
        if (b.x as f64 * a.x as f64 + b.y as f64 * a.y as f64) < lim {
            segs[i].flags |= STOP;
            segs[i + 1].flags |= CORNER;
        }
    }
    segs[n - 1].flags |= STOP;
    let mut before = 0.0f64;
    for i in 0..n {
        let mut sum = before;
        let mut j = i;
        while segs[j].flags & STOP == 0 {
            sum += segs[j].traj.len() as f64;
            j += 1;
        }
        segs[i].to_stop = st(sum + segs[j].traj.len() as f64);
        before += segs[i].traj.len() as f64;
    }
}

/// `xLocomotion::eController` (scene.dll): position on a built path.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Controller {
    /// Segment index (+0x00).
    pub seg: usize,
    /// Parameter on the segment, 0..1 (+0x04).
    pub t: f32,
    /// Distance travelled from the path start (+0x08).
    pub dist: f32,
    /// Path length (+0x0c).
    pub total: f32,
}

impl Controller {
    /// `Init` (0x101066a0).
    pub fn new(segs: &[Seg]) -> Self {
        let mut total = 0.0f32;
        for s in segs {
            total = st(s.traj.len() as f64 + total as f64);
        }
        Controller { seg: 0, t: 0.0, dist: 0.0, total }
    }

    /// `MoveToEdge` (0x10106af0): move `d` (either sign) within the current
    /// segment, stepping to the neighbouring segment at an edge; `d` keeps
    /// what is left.
    pub fn move_to_edge(&mut self, segs: &[Seg], d: &mut f32) {
        let l = segs[self.seg].traj.len() as f64;
        let off = self.t as f64 * l;
        let nd = *d as f64 + off;
        // `fcom` with the parity check: NaN counts as not forward.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let back = !(0.0 < *d);
        if back {
            if nd < 0.0 {
                if self.seg == 0 {
                    self.dist = 0.0;
                    self.t = 0.0;
                    *d = 0.0;
                    return;
                }
                self.seg -= 1;
                *d = st(*d as f64 + off);
                self.dist = st(self.dist as f64 - off);
                self.t = 1.0;
                return;
            }
        } else if l <= nd {
            if self.seg + 1 == segs.len() {
                self.dist = self.total;
                self.t = 1.0;
                *d = 0.0;
                return;
            }
            self.seg += 1;
            let rest = l - off;
            *d = st(*d as f64 - rest);
            self.dist = st(rest + self.dist as f64);
            self.t = 0.0;
            return;
        }
        self.t = st(nd / l);
        self.dist = st(*d as f64 + self.dist as f64);
        *d = 0.0;
    }

    /// `MoveToEnd` (0x10106c20): move `d`, through corners and stops; any
    /// overshoot past the path end is dropped.
    pub fn move_to_end(&mut self, segs: &[Seg], mut d: f32) {
        while d != 0.0 {
            self.move_to_edge(segs, &mut d);
        }
    }

    pub fn position(&self, segs: &[Seg]) -> V2 {
        segs[self.seg].traj.position(self.t)
    }
    pub fn tangent(&self, segs: &[Seg]) -> V2 {
        segs[self.seg].traj.tangent(self.t)
    }
    /// `IsEnd` (0x100f0520).
    pub fn is_end(&self, segs: &[Seg]) -> bool {
        self.seg + 1 >= segs.len() && self.t >= 1.0
    }
    /// `IsStop` (0x10106a80): at the end of a STOP segment.
    pub fn is_stop(&self, segs: &[Seg]) -> bool {
        if self.t == 1.0 {
            return segs[self.seg].flags & STOP != 0;
        }
        self.t == 0.0 && self.seg >= 1 && segs[self.seg - 1].flags & STOP != 0
    }
    /// `IsCorner` (0x100f0cd0): at the start of a CORNER segment.
    pub fn is_corner(&self, segs: &[Seg]) -> bool {
        segs[self.seg].flags & CORNER != 0 && self.t == 0.0
    }
    /// `ToStop` (0x100f0ca0).
    pub fn to_stop(&self, segs: &[Seg]) -> f32 {
        st(segs[self.seg].to_stop as f64 - self.dist as f64)
    }
    /// `ToEnd` (0x100ee300).
    pub fn to_end(&self) -> f32 {
        st(self.total as f64 - self.dist as f64)
    }
}

/// `atan2(to) - atan2(from)` wrapped once by the f32 2π, as FollowPath does
/// it (0x4bab52). `fpatan` ignores the precision control, so both angles
/// carry 64 bits and their difference is accurate well below an f64 ulp of
/// the result; computing the difference directly as one atan2 of the cross
/// and dot products (exact products of f32s) reproduces that, where two f64
/// atan2 calls would not when the turn is tiny.
pub fn heading_change(from: V2, to: V2) -> f64 {
    let (fx, fy, tx, ty) = (from.x as f64, from.y as f64, to.x as f64, to.y as f64);
    let raw = ty.atan2(tx) - fy.atan2(fx);
    let d = (fx * ty - fy * tx).atan2(fx * tx + fy * ty);
    // The raw difference lies in (-2π, 2π); bring d onto the same branch.
    let tau = std::f64::consts::TAU;
    let a = d + ((raw - d) / tau).round() * tau;
    if PI_F < a {
        a - TWO_PI_F
    } else if a < -PI_F {
        a + TWO_PI_F
    } else {
        a
    }
}

/// What one `FollowPath` step computes before the obstacle check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowStep {
    /// Distance passed to `MoveToEnd`.
    pub d: f32,
    /// Heading change applied to the unit's forward vector.
    pub turn: f32,
    /// New forward vector (x, y; z is 0), as SetPlacement stores it.
    pub fwd: V2,
    /// New position: path point plus the avoidance offset.
    pub pos: V2,
}

/// `FollowPath` (Majesty2.exe 0x4baa50) up to the placement: advance the
/// controller by the slope-corrected step and turn the unit onto the path
/// tangent. `speed` is the mover's current speed, `normal` the land normal
/// under the unit, `fwd`/`side` the first two rows of its matrix (x, y).
/// The caller then checks obstacles, places the unit and runs avoidance.
#[allow(clippy::too_many_arguments)]
pub fn follow_step(ctl: &mut Controller, segs: &[Seg], speed: f32, dt: f32, normal: (f32, f32), fwd: V2, side: V2, offset: V2) -> FollowStep {
    let v = speed as f64;
    let c = (normal.1 as f64 * side.x as f64 - side.y as f64 * normal.0 as f64) * v;
    let mut d = (v * v - c * c).sqrt();
    if v < 0.0 {
        d = -d;
    }
    let d = st(d * dt as f64);
    ctl.move_to_end(segs, d);
    let tan = ctl.tangent(segs);
    let p = ctl.position(segs);
    let turn = st(heading_change(fwd, tan));
    let (cs, sn) = (st((turn as f64).cos()) as f64, st((turn as f64).sin()) as f64);
    let (fx, fy) = (fwd.x as f64, fwd.y as f64);
    let (rx, ry) = (st(cs * fx - sn * fy) as f64, st(cs * fy + sn * fx) as f64);
    // SetPlacement re-orthonormalises the matrix against +Z (scene 0x10004da0).
    let inv = 1.0 / (rx * rx + ry * ry).sqrt();
    let nf = V2::new(st(rx * inv), st(ry * inv));
    let pos = V2::new(st(offset.x as f64 + p.x as f64), st(offset.y as f64 + p.y as f64));
    FollowStep { d, turn, fwd: nf, pos }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder(pts: &[(f32, f32)], r_min: f32, r_max: f32) -> CurveBuilder {
        CurveBuilder::new(pts.iter().map(|&(x, y)| V2::new(x, y)).collect(), r_min, r_max)
    }

    #[test]
    fn straight_two_point_path_is_one_line() {
        let mut b = builder(&[(0.0, 0.0), (10.0, 0.0)], 0.5, 2.0);
        b.build_rotors();
        b.clean_rotors();
        let mut s = create(&b);
        build(&mut s);
        assert_eq!(s.len(), 1);
        let Traj::Line(l) = s[0].traj else { panic!() };
        assert_eq!(l.len, 10.0);
        assert_eq!(s[0].flags & (STOP | CORNER), STOP | CORNER);
        assert_eq!(s[0].to_stop, 10.0);
    }

    #[test]
    fn right_angle_gets_a_rounded_corner() {
        let mut b = builder(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 0.5, 2.0);
        b.build_rotors();
        assert_eq!(b.rotors.len(), 3);
        assert_eq!(b.rotors[1].level, 5);
        assert!((b.rotors[1].r - 2.0).abs() < 1e-6);
        b.clean_rotors();
        let mut s = create(&b);
        build(&mut s);
        // line, arc to the waypoint, arc from it, line
        assert_eq!(s.len(), 4, "{s:?}");
        assert!(matches!(s[1].traj, Traj::Arc(_)) && matches!(s[2].traj, Traj::Arc(_)));
        // smooth: only the last segment stops
        assert_eq!(s.iter().filter(|x| x.flags & STOP != 0).count(), 1);
        // the arc passes through the waypoint
        let p = s[1].traj.position(1.0);
        assert!((p.x - 10.0).abs() < 1e-4 && p.y.abs() < 1e-4, "{p:?}");
        let total: f32 = s.iter().map(|x| x.traj.len()).sum();
        assert!((s[0].to_stop - total).abs() < 1e-4);
    }

    #[test]
    fn tight_corner_lowers_the_rotor() {
        // waypoints only 0.6 apart: a radius-2 circle cannot fit
        let mut b = builder(&[(0.0, 0.0), (0.6, 0.0), (0.6, 0.6)], 0.25, 2.0);
        b.build_rotors();
        assert!(b.rotors[1].level < 5);
    }
}
