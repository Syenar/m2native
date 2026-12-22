//! Terrain passage cost along a straight segment (scene.dll pp_cost.cpp):
//! `eAccurateCostIntegrator` (0x100ee5a0), which walks the heightmap cells a
//! segment crosses and weighs each piece by the walker's per-class costs, and
//! the terrain part of `xPather::eLinearPath::EvaluateCost` (0x100ef550),
//! which samples a segment in steps of half a metre and stops at the
//! blocking cost.
//!
//! The area part of `EvaluateCost` (other entities' obstacle areas met on the
//! way, `xPather::PassageCost` over `xSpatial` areas) comes in as the
//! starting cost, since it depends on the world's entities.

use crate::loco::V2;
use crate::num::{st, trunc0};

/// Cost at and above which a passage is blocked.
pub const BLOCKED: f32 = 100000.0;

fn w(x: f32) -> f64 {
    x as f64
}

/// The heightmap's finest level as the cost walk reads it.
#[derive(Debug, Clone)]
pub struct CostGrid {
    /// Distance between cells (level record +0).
    pub spacing: f32,
    /// eHeightmap +0x24/+0x28: world position of cell (0, 0), negated.
    pub off: [f32; 2],
    pub w: i32,
    pub h: i32,
    /// The word at +2 of each cell: passability class in the low nibble,
    /// second class in bits 11..14.
    pub cells: Vec<u16>,
}

/// A walker's per-class costs (eProfile +0xa0, indexed by the cell's low
/// nibble, and +0x60, indexed by bits 11..14). A negative cost blocks.
#[derive(Debug, Clone, Copy)]
pub struct CostTables {
    pub a: [f32; 16],
    pub b: [f32; 16],
}

impl CostGrid {
    /// `eHeightmap::PlainToNode` (0x1005ef30) at level 0.
    pub fn node(&self, p: V2) -> (i64, i64) {
        let inv = 1.0 / w(self.spacing);
        let y = trunc0(w(st((w(self.off[1]) + w(p.y)) * inv)));
        let x = trunc0(w(st((w(self.off[0]) + w(p.x)) * inv)));
        (x, y)
    }

    fn cell(&self, x: i64, y: i64) -> u16 {
        let x = if x < 0 { 0 } else { x.min(self.w as i64 - 1) };
        let y = if y < 0 { 0 } else { y.min(self.h as i64 - 1) };
        self.cells[(self.w as i64 * y + x) as usize]
    }
}

/// `eAccurateCostIntegrator::Integrate` (0x100ee5a0): cost of going from
/// `*from` to `to`, then `*from = to`. Unrounded, as the game returns it.
pub fn integrate(grid: &CostGrid, t: &CostTables, from: &mut V2, to: V2) -> f64 {
    let f = *from;
    *from = to;
    let dx = w(to.x) - w(f.x);
    let dy = w(to.y) - w(f.y);
    let (dx32, dy32) = (st(dx), st(dy));
    let len = w(st((dy * dy + dx * dx).sqrt()));
    let (mut cx, mut cy) = grid.node(f);
    let (ex, ey) = grid.node(to);
    let sx = if ex > cx { 1 } else { -1 };
    let sy = if ey > cy { 1 } else { -1 };
    let bx = (ex > cx) as i64;
    let by = (ey > cy) as i64;
    let mut n = (ey - cy).abs() + (ex - cx).abs();
    let (mut acc, mut prev) = (0.0f64, 0.0f64);
    while n >= 0 {
        let u = grid.cell(cx, cy);
        let a = w(t.a[(u & 0xf) as usize]);
        if a < 0.0 {
            return w(BLOCKED);
        }
        let b = w(t.b[((u >> 11) & 0xf) as usize]);
        if b < 0.0 {
            return w(BLOCKED);
        }
        let c = b + a + 1.0;
        if cx == ex && cy == ey {
            return (1.0 - prev) * c * len + acc;
        }
        let mut tx = 2.0f64;
        if cx != ex {
            tx = (((cx + bx) as f64 * w(grid.spacing) - w(grid.off[0])) - w(f.x)) / w(dx32);
        }
        let mut ty = 2.0f64;
        if cy != ey {
            ty = (((cy + by) as f64 * w(grid.spacing) - w(grid.off[1])) - w(f.y)) / w(dy32);
        }
        let tt = if tx <= ty {
            cx += sx;
            tx
        } else {
            cy += sy;
            ty
        };
        if 0.0 < tt && tt < 1.0 {
            acc += (tt - prev) * c * len;
            prev = tt;
        }
        n -= 1;
    }
    w(st(acc))
}

/// One sample of [`evaluate`]: the point integrated to and the running cost
/// before and after it (as stored, f32).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub p: V2,
    pub before: f32,
    pub after: f32,
}

/// The terrain walk of `eLinearPath::EvaluateCost` (0x100ef550): from
/// `from` to `to` in `trunc(len / k) + 1` equal steps (`k` is 0.5 in the
/// shipped game, scene.dll 0x101aed40), starting from `start` (the area
/// cost). Returns the cost (unrounded, or exactly 100000 when blocked),
/// whether it hit the block, and the steps taken.
pub fn evaluate(grid: &CostGrid, t: &CostTables, from: V2, to: V2, start: f32, k: f32) -> (f64, bool, Vec<Step>) {
    let dx = w(to.x) - w(from.x);
    let dy = w(to.y) - w(from.y);
    let (dx32, dy32) = (st(dx), st(dy));
    let n = trunc0((dy * dy + dx * dx).sqrt() / w(k)) + 1;
    let nf = w(n as f32);
    let mut acc = start;
    let mut cur = from;
    let mut steps = Vec::new();
    let mut last = w(start);
    for i in 1..=n {
        let (ddx, ddy) = if i == 1 { (dx, dy) } else { (w(dx32), w(dy32)) };
        let tt = i as f64 / nf;
        let p = V2::new(st(ddx * tt + w(from.x)), st(tt * ddy + w(from.y)));
        let s = w(acc) + integrate(grid, t, &mut cur, p);
        let before = acc;
        acc = st(s);
        steps.push(Step { p, before, after: acc });
        if s >= w(BLOCKED) {
            return (w(BLOCKED), true, steps);
        }
        last = s;
    }
    (last, false, steps)
}

/// One step of `eAreaCostIntegrator` (0x100eec10): the terrain cost from
/// `*from` to `to` (which becomes the new `*from`) and, unless that blocks,
/// the area cost `area(old from, to)` on top. `area` returns what
/// `xPather::PassageCost` over the met areas (0x100eeb30) returns.
/// Returns the step cost (unrounded) and the terrain part as stored.
pub fn area_step(grid: &CostGrid, t: &CostTables, from: &mut V2, to: V2, area: &mut impl FnMut(V2, V2) -> f64) -> (f64, f32) {
    let old = *from;
    let terrain = integrate(grid, t, from, to);
    if terrain >= w(BLOCKED) {
        return (terrain, st(terrain));
    }
    let a = area(old, to);
    (a + w(st(terrain)), st(terrain))
}

/// One sample of [`passage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t: f32,
    pub p: V2,
    pub terrain: f32,
    pub acc: f32,
}

/// `xPather::PassageCost(eHandle, xTrajectory::eBasic, t0, t1, eBlockage*)`
/// (0x100ef890): walks the trajectory from `t0` towards `t1` in random steps
/// of half a metre on average (one draw of the game generator each), adding
/// [`area_step`] costs, until the cost reaches 100000 or `t1` is passed.
pub fn passage(
    grid: &CostGrid,
    tab: &CostTables,
    traj: &crate::curve::Traj,
    t0: f32,
    t1: f32,
    k: f32,
    rng: &mut crate::num::Lcg,
    mut area: impl FnMut(V2, V2) -> f64,
) -> (f32, Vec<Sample>) {
    let mut acc = 0.0f32;
    let mut t = t0;
    let mut from = traj.position(t0);
    let mut out = Vec::new();
    if !(t0 < t1) {
        return (acc, out);
    }
    let mut total = w(acc);
    while total < w(BLOCKED) {
        let r = (rng.next_raw() >> 8) as f64;
        let len = traj.len();
        let div = if len <= 1e-5f32 { 1e-5f32 } else { len };
        let tn = w(t) + (r * (1.0 / 16_777_216.0) + 0.5) / w(div) * w(k);
        t = if tn < 0.0 {
            0.0
        } else if 1.0 < tn {
            1.0
        } else {
            st(tn)
        };
        let p = traj.position(t);
        let (c, terrain) = area_step(grid, tab, &mut from, p, &mut area);
        total = c + w(acc);
        acc = st(total);
        out.push(Sample { t, p, terrain, acc });
        if total >= w(BLOCKED) || !(t < t1) {
            break;
        }
    }
    (acc, out)
}

/// One sample of [`passage_ahead`]: the controller after the step, the
/// distance budget left, the point, the terrain part and the running total.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AheadSample {
    pub c: crate::curve::Controller,
    pub rem: f32,
    pub p: V2,
    pub terrain: f32,
    pub acc: f32,
}

/// `xPather::PassageCost(eHandle, xLocomotion::eController, d, float*
/// used, eBlockage*)` (0x100efa40): from the controller's place, walks up to
/// `d` metres ahead along the path in random steps of half a metre on
/// average (one draw each, never past what is left), adding [`area_step`]
/// costs, until the path ends, the cost reaches 100000 or the budget is
/// spent. Returns the cost, the distance used and the samples.
pub fn passage_ahead(
    grid: &CostGrid,
    tab: &CostTables,
    segs: &[crate::curve::Seg],
    c0: crate::curve::Controller,
    d: f32,
    k: f32,
    rng: &mut crate::num::Lcg,
    mut area: impl FnMut(V2, V2) -> f64,
) -> (f32, f32, Vec<AheadSample>) {
    let mut c = c0;
    let mut from = c.position(segs);
    let mut acc32 = 0.0f32;
    let mut total = 0.0f64;
    let mut rem = d;
    let mut out = Vec::new();
    loop {
        if !(c.seg + 1 < segs.len() || !(1.0 <= c.t)) {
            break;
        }
        if !(total < w(BLOCKED)) {
            break;
        }
        if !(w(1e-5f32) < w(rem)) {
            break;
        }
        let step = ((rng.next_raw() >> 8) as f64 * (1.0 / 16_777_216.0) + 0.5) * w(k);
        let s = if step <= w(rem) { st(step) } else { rem };
        let mut left = s;
        c.move_to_edge(segs, &mut left);
        rem = st(w(rem) - (w(s) - w(left)));
        let p = c.position(segs);
        let (cost, terrain) = area_step(grid, tab, &mut from, p, &mut area);
        total = cost + w(acc32);
        acc32 = st(total);
        out.push(AheadSample { c, rem, p, terrain, acc: acc32 });
    }
    (acc32, st(w(d) - w(rem)), out)
}
