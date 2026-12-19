//! Pathfinding (`xPather`, scene.dll): profiles, terrain costs, obstacle
//! inflation, the node network search and path acceptance rules.
//! See docs/simulation.md §3. Parts still open in the trace (border portals,
//! exact obstacle clipping, swept shapes) are not reproduced yet.

use crate::loco::V2;
use crate::num::{st, trunc0, Lcg};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

pub const INF: f32 = f32::INFINITY;
/// `EvaluateCost` saturates here.
pub const COST_CAP: f32 = 1e5;
pub const SLOPE_STEP_DEG: f64 = 5.625;

/// Obstacle class ids (obstacles.set). 0xFF = none.
pub mod obstacle {
    pub const NOTHING: u8 = 0;
    pub const FLY_OVER: u8 = 1;
    pub const DESTRUCTABLE: u8 = 2;
    pub const NO_PASS: u8 = 3;
    pub const NONE: u8 = 0xFF;
}

/// Pass-ability profile (`eProfile`, 0xe0 bytes).
#[derive(Debug, Clone)]
pub struct Profile {
    pub name: String,
    pub linear_path: bool,
    pub radius: f32,
    pub priority: i32,
    pub blockers: bool,
    /// Network slot; -1 means the grid fallback.
    pub slot: i32,
    pub obstacle_cost: Vec<f32>,
    /// Extra cost per slope level (16 levels of 5.625 degrees); < 0 = impassable.
    pub slope: [f32; 16],
    /// Extra cost per pp terrain type; < 0 = impassable.
    pub terrain: [f32; 16],
}

impl Default for Profile {
    fn default() -> Self {
        Profile { name: String::new(), linear_path: false, radius: 1.5, priority: 0, blockers: false, slot: -1, obstacle_cost: Vec::new(), slope: [0.0; 16], terrain: [-1.0; 16] }
    }
}

impl Profile {
    /// The shipped ground profile shape: ground 0, shallow water 1.5,
    /// slope `[0,0,0,0,0,1.25, -1 x10]`, obstacles nothing 0 / others INF.
    pub fn shipped_ground(name: &str, radius: f32, destroyer: bool) -> Self {
        let mut p = Profile { name: name.into(), radius, priority: 1, slot: 0, ..Default::default() };
        p.terrain[0] = 0.0; // ground
        p.terrain[1] = 1.5; // shallow_water
        p.slope = [0.0, 0.0, 0.0, 0.0, 0.0, 1.25, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0];
        p.obstacle_cost = vec![0.0, INF, if destroyer { 1.0 } else { INF }, INF];
        p
    }

    pub fn obstacle_cost(&self, id: u8) -> f32 {
        if id == obstacle::NONE {
            return 0.0;
        }
        self.obstacle_cost.get(id as usize).copied().unwrap_or(INF)
    }

    /// Terrain quadtree leaf cost (0x100f9b90): `1 + T + S`, INF if either is
    /// negative; pp types 4 and 5 ignore the slope.
    pub fn leaf_cost(&self, pp: u8, slope_level: u8) -> f32 {
        let t = self.terrain[(pp & 15) as usize];
        let s = if pp == 4 || pp == 5 { 0.0 } else { self.slope[(slope_level & 15) as usize] };
        if t < 0.0 || s < 0.0 { INF } else { st(1.0 + t as f64 + s as f64) }
    }
}

/// Sample a slope curve given as (degrees, cost) points (0x100d2740): below
/// the first point the first y; past the last point -1; empty = all -1.
pub fn sample_slope_curve(points: &[(f32, f32)]) -> [f32; 16] {
    let mut out = [-1.0f32; 16];
    if points.is_empty() {
        return out;
    }
    for (i, o) in out.iter_mut().enumerate() {
        let x = (i as f64 * SLOPE_STEP_DEG) as f32;
        *o = if x < points[0].0 {
            points[0].1
        } else if x > points[points.len() - 1].0 {
            -1.0
        } else {
            let k = points.windows(2).position(|w| x >= w[0].0 && x <= w[1].0).unwrap_or(0);
            let (a, b) = if points.len() == 1 { (points[0], points[0]) } else { (points[k], points[k + 1]) };
            if b.0 == a.0 { a.1 } else { st(a.1 as f64 + (b.1 - a.1) as f64 * ((x - a.0) / (b.0 - a.0)) as f64) }
        };
    }
    out
}

/// One heightfield cell: `{i16 height cm, u16 bits}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub height_cm: i16,
    pub bits: u16,
}

impl Cell {
    pub fn pp(self) -> u8 { (self.bits & 0xf) as u8 }
    pub fn land(self) -> u8 { ((self.bits >> 4) & 0x7f) as u8 }
    pub fn slope_level(self) -> u8 { ((self.bits >> 11) & 0xf) as u8 }
    pub fn no_data(self) -> bool { self.bits & 0x8000 != 0 }
}

/// Heightfield node index along one axis: `trunc0((p + off) / cell)`.
pub fn node_index(p: f32, off: f32, cell: f32) -> i64 {
    trunc0((p as f64 + off as f64) / cell as f64)
}

/// Slope level from a plane normal's z (`BuildNormals`): 5.625 degrees each.
pub fn slope_level(nz: f32) -> u8 {
    let v = trunc0((nz as f64).clamp(-1.0, 1.0).acos() * 10.1859);
    v.clamp(0, 15) as u8
}

/// Inflated circle obstacle (0x100f7170): `trunc(5 + R)` vertices on radius
/// `R / cos(pi / n)`, with `R = shape radius + network radius`.
pub fn inflate_circle(c: V2, shape_r: f32, net_r: f32) -> Vec<V2> {
    let r = shape_r as f64 + net_r as f64;
    let n = trunc0(5.0 + r).max(3) as usize;
    let rr = r / (std::f64::consts::PI / n as f64).cos();
    (0..n)
        .map(|i| {
            let a = i as f64 * 2.0 * std::f64::consts::PI / n as f64;
            V2::new(st(c.x as f64 + rr * a.cos()), st(c.y as f64 + rr * a.sin()))
        })
        .collect()
}

/// Network radius: largest profile radius + 0.005.
pub fn network_radius(profiles: &[Profile]) -> f32 {
    st(profiles.iter().map(|p| p.radius as f64).fold(0.0, f64::max) + 0.005)
}

/// Portal cost (0x100f4e50) between node centres `ca` and `cb` across the
/// portal `p + t d`, `t` clamped to [0.05, 0.95]. (Which line `t` is taken
/// from is inferred: the centre-to-centre line.)
pub fn portal_cost(ca: V2, fa: f32, cb: V2, fb: f32, p: V2, d: V2) -> f32 {
    if fa >= INF || fb >= INF {
        return INF;
    }
    // Where the centre-to-centre line crosses the portal line; parallel
    // lines give t = 0 (which the clamp turns into 0.05).
    let (ex, ey) = ((cb.x - ca.x) as f64, (cb.y - ca.y) as f64);
    let den = d.x as f64 * ey - d.y as f64 * ex;
    let t = if den == 0.0 {
        0.0
    } else {
        ((ca.x - p.x) as f64 * ey - (ca.y - p.y) as f64 * ex) / den
    };
    let t = t.clamp(0.05, 0.95);
    let x = (p.x as f64 + t * d.x as f64, p.y as f64 + t * d.y as f64);
    let la = (x.0 - ca.x as f64).hypot(x.1 - ca.y as f64);
    let lb = (cb.x as f64 - x.0).hypot(cb.y as f64 - x.1);
    st(la * fa as f64 + lb * fb as f64)
}

/// A node of the portal network.
#[derive(Debug, Clone)]
pub struct Node {
    pub center: V2,
    pub factor: f32,
    /// (neighbour, portal cost)
    pub links: Vec<(usize, f32)>,
}

#[derive(PartialEq)]
struct Open {
    f: f32,
    n: usize,
}
impl Eq for Open {}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.partial_cmp(&self.f).unwrap_or(Ordering::Equal).then(o.n.cmp(&self.n))
    }
}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) }
}

pub struct SearchResult {
    /// Node path, start first.
    pub nodes: Vec<usize>,
    pub reached: bool,
    /// Closest node to the goal when not reached.
    pub found: usize,
}

/// A* over the network (0x100f5fa0): accept a neighbour only on a strictly
/// smaller g, `f = g + |center - goal.center|`, closed nodes may reopen,
/// stop when `max_cost < g`. Tracks the node closest to the goal for partial
/// paths.
pub fn astar(nodes: &[Node], start: usize, goal: usize, max_cost: f32) -> SearchResult {
    let gc = nodes[goal].center;
    let h = |n: usize| {
        let c = nodes[n].center;
        st(((c.x - gc.x) as f64).hypot((c.y - gc.y) as f64))
    };
    let mut g = vec![INF; nodes.len()];
    let mut prev = vec![usize::MAX; nodes.len()];
    let mut heap = BinaryHeap::new();
    g[start] = 0.0;
    heap.push(Open { f: h(start), n: start });
    let (mut best, mut found) = (1e38f32, start);
    let mut reached = false;
    while let Some(Open { f, n }) = heap.pop() {
        if f > g[n] + h(n) {
            continue; // stale entry
        }
        if max_cost < g[n] {
            break;
        }
        if n == goal {
            reached = true;
            found = n;
            break;
        }
        let d = h(n);
        if d < best {
            best = d;
            found = n;
        }
        for &(m, c) in &nodes[n].links {
            let ng = st(g[n] as f64 + c as f64);
            if ng < g[m] {
                g[m] = ng;
                prev[m] = n;
                heap.push(Open { f: st(ng as f64 + h(m) as f64), n: m });
            }
        }
    }
    let mut path = vec![found];
    while let Some(&p) = path.last().map(|&n| &prev[n]) {
        if p == usize::MAX {
            break;
        }
        path.push(p);
    }
    path.reverse();
    SearchResult { nodes: path, reached, found }
}

/// `ePointTask::GetPath` acceptance: a straight path is used when the
/// profile is linear or the evaluated cost is at most 1.5x the distance.
pub fn accept_straight(linear_path: bool, evaluated_cost: f32, dist: f32) -> bool {
    linear_path || evaluated_cost <= st(1.5 * dist as f64)
}

/// Saturate a summed passage/terrain cost as `EvaluateCost` does.
pub fn cap_cost(c: f32) -> f32 {
    if c >= COST_CAP { COST_CAP } else { c }
}

/// Partial-path decision when the goal is not reached (network `GetPath`).
/// `d1` = |from - to|, `d2` = |np - to|, `d3` = |np - from|, `r` = radius.
#[derive(Debug, PartialEq, Eq)]
pub enum Partial {
    ToFrom,
    ToNearest,
    None,
}

pub fn partial_rule(d1: f32, d2: f32, d3: f32, r: f32) -> Partial {
    if d3 < d2 + 4.0 * r && d2 < 10.0 * r {
        Partial::ToFrom
    } else if d2 < d1 {
        Partial::ToNearest
    } else {
        Partial::None
    }
}

/// BSP splitter choice (0x100ffb10): more than 7 segments → 4 random
/// candidates from the given RNG, otherwise all; score
/// `|neg - pos| + 2 * splits`, strictly smaller wins.
pub fn choose_splitter(segs: &[(V2, V2)], rng: &mut Lcg) -> usize {
    let cands: Vec<usize> = if segs.len() > 7 {
        (0..4).map(|_| (rng.next_raw() >> 8) as usize % segs.len()).collect()
    } else {
        (0..segs.len()).collect()
    };
    let (mut best, mut pick) = (i64::MAX, 0usize);
    for &c in &cands {
        let (a, b) = segs[c];
        let (ux, uy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
        let l = ux.hypot(uy).max(1e-12);
        let (na, nb) = (uy / l, -ux / l);
        let nc = -(na * a.x as f64 + nb * a.y as f64);
        let side = |p: V2| na * p.x as f64 + nb * p.y as f64 + nc;
        let (mut pos, mut neg, mut splits) = (0i64, 0i64, 0i64);
        for (i, &(p, q)) in segs.iter().enumerate() {
            if i == c {
                continue;
            }
            let (sp, sq) = (side(p), side(q));
            let eps = 0.01;
            match (sp > eps || sq > eps, sp < -eps || sq < -eps) {
                (true, true) => splits += 1,
                (true, false) => pos += 1,
                (false, true) => neg += 1,
                _ => {} // collinear: dropped
            }
        }
        let score = (neg - pos).abs() + 2 * splits;
        if score < best {
            best = score;
            pick = c;
        }
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_terrain_factors() {
        let p = Profile::shipped_ground("guard", 0.5, false);
        // Effective multiplier inside emitted terrain is 1 + leaf cost.
        assert_eq!(1.0 + p.leaf_cost(0, 5), 3.25);
        assert_eq!(1.0 + p.leaf_cost(1, 0), 3.5);
        assert_eq!(p.leaf_cost(0, 6), INF);
        assert_eq!(p.leaf_cost(4, 15), INF); // terrain 4 is -1
        assert_eq!(p.obstacle_cost(obstacle::NONE), 0.0);
        assert_eq!(p.obstacle_cost(obstacle::DESTRUCTABLE), INF);
        assert_eq!(Profile::shipped_ground("d", 0.5, true).obstacle_cost(obstacle::DESTRUCTABLE), 1.0);
    }

    #[test]
    fn slope_levels() {
        assert_eq!(slope_level(1.0), 0);
        assert_eq!(slope_level((30f64.to_radians().cos()) as f32), 5);
        assert_eq!(slope_level(0.0), 15);
        let c = Cell { height_cm: 100, bits: (5 << 11) | (3 << 4) | 1 };
        assert_eq!((c.pp(), c.land(), c.slope_level(), c.no_data()), (1, 3, 5, false));
    }

    #[test]
    fn curve_sampling() {
        let s = sample_slope_curve(&[(0.0, 0.0), (28.125, 0.0), (28.2, 1.25), (33.75, 1.25)]);
        assert_eq!(&s[..7], &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.25]);
        assert_eq!(s[7], -1.0);
        assert_eq!(sample_slope_curve(&[]), [-1.0; 16]);
    }

    #[test]
    fn circle_inflation() {
        let v = inflate_circle(V2::new(0.0, 0.0), 1.0, 1.505);
        assert_eq!(v.len(), 7);
        let r = (v[0].x as f64).hypot(v[0].y as f64);
        assert!((r - 2.505 / (std::f64::consts::PI / 7.0).cos()).abs() < 1e-5);
    }

    #[test]
    fn portal_costs() {
        let c = portal_cost(V2::new(0.0, 0.0), 1.0, V2::new(2.0, 0.0), 1.0, V2::new(1.0, -1.0), V2::new(0.0, 2.0));
        assert!((c - 2.0).abs() < 1e-6);
        assert_eq!(portal_cost(V2::new(0.0, 0.0), INF, V2::new(2.0, 0.0), 1.0, V2::new(1.0, -1.0), V2::new(0.0, 2.0)), INF);
    }

    #[test]
    fn astar_and_partial() {
        let n = |x, y, links: Vec<(usize, f32)>| Node { center: V2::new(x, y), factor: 1.0, links };
        let nodes = vec![n(0.0, 0.0, vec![(1, 1.0), (2, 5.0)]), n(1.0, 0.0, vec![(2, 1.0)]), n(2.0, 0.0, vec![]), n(9.0, 9.0, vec![])];
        let r = astar(&nodes, 0, 2, INF);
        assert!(r.reached);
        assert_eq!(r.nodes, vec![0, 1, 2]);
        let r = astar(&nodes, 0, 3, INF);
        assert!(!r.reached);
        assert_eq!(partial_rule(10.0, 3.0, 9.0, 0.5), Partial::ToNearest);
        assert_eq!(partial_rule(10.0, 12.0, 9.0, 0.5), Partial::None);
        assert!(accept_straight(false, 14.9, 10.0) && !accept_straight(false, 15.1, 10.0));
        assert_eq!(cap_cost(3e5), COST_CAP);
    }

    #[test]
    fn splitter_small_set_is_deterministic() {
        let p = |x, y| V2::new(x, y);
        let segs = vec![(p(0.0, 0.0), p(0.0, 1.0)), (p(-1.0, 0.0), p(-1.0, 1.0)), (p(1.0, 0.0), p(1.0, 1.0))];
        assert_eq!(choose_splitter(&segs, &mut Lcg::new(1)), 0);
    }
}

#[cfg(test)]
mod portal_tests {
    use super::*;
    #[test]
    fn offset_crossing_and_clamp() {
        // Centres cross the portal (x = 1, y in [-1, 1]) at y = 0.5 -> t = 0.75.
        let c = portal_cost(V2::new(0.0, 0.0), 1.0, V2::new(2.0, 1.0), 2.0, V2::new(1.0, -1.0), V2::new(0.0, 2.0));
        let x = (1.0f64, 0.5f64);
        let want = x.0.hypot(x.1) + 2.0 * (2.0 - x.0).hypot(1.0 - x.1);
        assert!((c as f64 - want).abs() < 1e-5);
        // Parallel: t = 0 clamps to 0.05.
        let c = portal_cost(V2::new(0.0, 0.0), 1.0, V2::new(0.0, 2.0), 1.0, V2::new(1.0, 0.0), V2::new(0.0, 2.0));
        let x = (1.0f64, 0.1f64);
        assert!((c as f64 - (x.0.hypot(x.1) + (0.0 - x.0).hypot(2.0 - x.1))).abs() < 1e-5);
    }
}
