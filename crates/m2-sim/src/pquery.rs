//! Path queries on a built network (`xNetwork::xGoal::ePoint::GetPath`,
//! scene.dll 0x101007a0): clip the end points, find the nodes holding
//! them, A* over portals (0x100f5fa0), then turn the node chain into gates
//! and waypoints (`eGeneric::BuildPath` 0x10100130). See
//! docs/simulation.md §3.6.
//!
//! Rounding follows the x87 code as in [`crate::pnet`].

use crate::loco::V2;
use crate::num::{st, trunc0};
use crate::pnet::{intersecting_lines, Network};

fn w(x: f32) -> f64 {
    x as f64
}

/// Initial "best distance" of a point goal and the A* g of unseen nodes.
const FAR: f32 = 1e38;
const UNSEEN: f32 = 100000.0;

/// One point query.
#[derive(Debug, Clone, Copy)]
pub struct Query {
    pub from: V2,
    pub to: V2,
    /// The mover's clipper rectangle: min x, min y, max x, max y.
    pub rect: [f32; 4],
    /// Movement profile slot (which portal cost and node factor to use).
    pub slot: usize,
    /// Mover radius (used by partial results).
    pub radius: f32,
    /// Accept the closest reachable node when the goal is not reached.
    pub partial: bool,
    /// `DAT_101b2164` and the task's smoothing flag: both must be set for
    /// gate relaxation and shortcuts.
    pub smooth: bool,
    /// The task's cost limit: the search stops at a node costlier than it.
    pub max_cost: f32,
}

/// A path gate (0x1c bytes): the node the following stretch runs through,
/// the gate segment and the crossing parameter, and the cost from here to
/// the destination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gate {
    pub node: u32,
    pub p: V2,
    pub d: V2,
    pub t: f32,
    pub cost: f32,
}

impl Gate {
    fn point(&self) -> (f64, f64) {
        (w(self.t) * w(self.d.x) + w(self.p.x), w(self.p.y) + w(self.d.y) * w(self.t))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// End points after clipping.
    pub from: V2,
    pub to: V2,
    /// The node the search ended on (the goal node when reached).
    pub found: Option<u32>,
    /// Smallest squared distance from an expanded node centre to `to`.
    pub best: f32,
    /// Gates, destination first; `None` when no path was built.
    pub gates: Option<Vec<Gate>>,
}

/// `eHandle::Clip` (0x100f38f0): clamp into [min, max - 1]; true when
/// anything moved.
pub fn clip(p: &mut V2, r: [f32; 4]) -> bool {
    let mut moved = false;
    if p.x < r[0] {
        p.x = r[0];
        moved = true;
    } else if w(r[2]) - 1.0 < w(p.x) {
        p.x = st(w(r[2]) - 1.0);
        moved = true;
    }
    if p.y < r[1] {
        p.y = r[1];
        moved = true;
    } else if w(r[3]) - 1.0 < w(p.y) {
        p.y = st(w(r[3]) - 1.0);
        moved = true;
    }
    moved
}

impl Network {
    /// 0x100f4a90: the leaf node holding `p`, if its block has a tree.
    pub fn locate(&self, p: V2) -> Option<u32> {
        let bx = trunc0(w(st((w(p.x) - w(self.origin.x)) / w(self.size))));
        let by = trunc0(w(st((w(p.y) - w(self.origin.y)) / w(self.size))));
        if bx < 0 || by < 0 || bx >= self.nx as i64 || by >= self.ny as i64 {
            return None;
        }
        let tree = &self.blocks[self.nx * by as usize + bx as usize].tree;
        if tree.is_empty() {
            return None;
        }
        let mut t = 0usize;
        loop {
            let n = &tree[t];
            let v = w(n.a) * w(p.x) + w(n.b) * w(p.y) + w(n.c);
            let child = if v <= 0.0 { n.neg } else { n.pos };
            if child & 0x8000_0000 == 0 {
                return Some(child);
            }
            t = (child & 0x7fff_ffff) as usize;
        }
    }

    /// `ePoint::GetPath` without the end-point adjustment and with no
    /// obstacle disabled for the mover.
    pub fn get_path(&self, q: &Query) -> Outcome {
        let mut to = q.to;
        let mut from = q.from;
        clip(&mut to, q.rect);
        let mut out = Outcome { from, to, found: None, best: FAR, gates: None };
        if clip(&mut from, q.rect) {
            out.from = from;
            return out;
        }
        out.from = from;
        let start = self.locate(from);
        let goal = self.locate(to);
        let search = match (start, goal) {
            (Some(s), Some(g)) => self.astar(s, g, to, q),
            _ => return out,
        };
        out.found = search.found;
        out.best = search.best;
        let found = match search.found {
            Some(f) => f,
            None => return out,
        };
        let (node, target) = if !q.partial || Some(found) == goal {
            (found, if Some(found) == goal { to } else { self.nodes[found as usize].center })
        } else {
            let np = self.closest_on_portals(found, to);
            let d1 = dist(np, to);
            let r = w(q.radius);
            if r * 4.0 + d1 <= dist(from, to) || r * 10.0 <= d1 {
                if dist(from, np) <= d1 {
                    return out;
                }
                (found, np)
            } else {
                (start.unwrap(), from)
            }
        };
        out.gates = Some(self.build_path(&search.parent, node, from, target, q));
        out
    }

    /// 0x100f51d0: the point of `node`'s portals closest to `p` (or its
    /// centre), moved 1% toward the centre.
    fn closest_on_portals(&self, node: u32, p: V2) -> V2 {
        let n = &self.nodes[node as usize];
        let c = n.center;
        let (dx, dy) = (w(c.x) - w(p.x), w(c.y) - w(p.y));
        let mut best = st(dy * dy + dx * dx);
        let mut r = c;
        for &pi in &n.portals {
            let s = self.portals[pi as usize].seg;
            let ex = w(s.d.x) + w(s.p.x);
            let ey = w(s.d.y) + w(s.p.y);
            let (ux, uy) = (ex - w(s.p.x), ey - w(s.p.y));
            let l2 = ux * ux + uy * uy;
            let (u, len) = if l2 <= 1e-5f32 as f64 {
                (V2::new(1.0, 0.0), 0.0f32)
            } else {
                let l = l2.sqrt();
                let inv = 1.0 / l;
                (V2::new(st(ux * inv), st(uy * inv)), st(l))
            };
            let d2 = sqr_distance(s.p, u, len, p);
            if !(d2 < w(best)) {
                continue;
            }
            best = st(d2);
            let proj = w(u.y) * (w(p.y) - w(s.p.y)) + w(u.x) * (w(p.x) - w(s.p.x));
            let t = if proj < 0.0 { 0.0 } else if w(len) < proj { len } else { st(proj) };
            r = V2::new(st(w(s.p.x) + w(u.x) * w(t)), st(w(s.p.y) + w(u.y) * w(t)));
        }
        let k = 0.01f32 as f64;
        V2::new(st(w(r.x) + (w(c.x) - w(r.x)) * k), st(w(r.y) + (w(c.y) - w(r.y)) * k))
    }

    /// 0x100f5fa0 with the point goal's `IsReached` (0x100fffb0).
    fn astar(&self, start: u32, goal: u32, to: V2, q: &Query) -> Search {
        let n = self.nodes.len();
        let mut g = vec![UNSEEN; n];
        let mut parent = vec![-1i32; n];
        // Heap slot, or usize::MAX when not in the heap.
        let mut slot = vec![usize::MAX; n];
        let mut lo = V2::new(-FAR, -FAR);
        let mut hi = V2::new(FAR, FAR);
        clip(&mut lo, q.rect);
        clip(&mut hi, q.rect);
        let goal_c = self.nodes[goal as usize].center;
        let mut heap = Heap::default();
        g[start as usize] = 0.0;
        heap.push(0.0, start, &mut slot);
        let mut s = Search { found: None, best: FAR, parent: Vec::new() };
        while let Some(cur) = heap.pop(&mut slot) {
            // IsReached.
            let c = self.nodes[cur as usize].center;
            if cur == goal {
                s.found = Some(cur);
                break;
            }
            let dy = w(to.y) - w(c.y);
            let dx = w(to.x) - w(c.x);
            let d2 = dy * dy + dx * dx;
            if d2 < w(s.best) {
                s.best = st(d2);
                s.found = Some(cur);
            }
            if q.max_cost < g[cur as usize] {
                break;
            }
            for &pi in &self.nodes[cur as usize].portals {
                let p = &self.portals[pi as usize];
                let nb = if p.a == cur { p.b } else { p.a } as usize;
                let ng = w(p.costs[q.slot]) + w(g[cur as usize]);
                let nc = self.nodes[nb].center;
                if !(ng < w(g[nb]) && lo.x <= nc.x && nc.x <= hi.x && lo.y <= nc.y && nc.y <= hi.y) {
                    continue;
                }
                g[nb] = st(ng);
                parent[nb] = pi as i32;
                let hx = w(nc.x) - w(goal_c.x);
                let hy = w(nc.y) - w(goal_c.y);
                let key = st((hy * hy + hx * hx).sqrt() + ng);
                if slot[nb] == usize::MAX {
                    heap.push(key, nb as u32, &mut slot);
                } else {
                    heap.update(slot[nb], key, &mut slot);
                }
            }
        }
        s.parent = parent;
        s
    }

    /// `eGeneric::BuildPath`: gates from the destination back to the start,
    /// optional relaxation and shortcuts, and costs to the destination.
    fn build_path(&self, parent: &[i32], found: u32, from: V2, target: V2, q: &Query) -> Vec<Gate> {
        let zero = V2::new(0.0, 0.0);
        let mut gates = vec![Gate { node: found, p: target, d: zero, t: 0.5, cost: 0.0 }];
        let mut node = found;
        while parent[node as usize] >= 0 {
            let p = &self.portals[parent[node as usize] as usize];
            gates.push(Gate { node, p: p.seg.p, d: p.seg.d, t: 0.5, cost: 0.0 });
            node = if p.a == node { p.b } else { p.a };
        }
        gates.push(Gate { node, p: from, d: zero, t: 0.5, cost: 0.0 });
        if gates.len() < 2 {
            gates.push(Gate { node, p: from, d: zero, t: 0.5, cost: 0.0 });
        }
        if q.smooth {
            let n = gates.len();
            let pt = |g: &Gate| {
                let (x, y) = g.point();
                V2::new(st(x), st(y))
            };
            for i in 1..n - 1 {
                let (a, b) = (pt(&gates[i - 1]), pt(&gates[i + 1]));
                gates[i].t = relax(&gates[i], a, b);
            }
            for i in (1..n - 1).rev() {
                let (a, b) = (pt(&gates[i - 1]), pt(&gates[i + 1]));
                gates[i].t = relax(&gates[i], a, b);
            }
        }
        let n = gates.len();
        gates[n - 1].cost = 0.0;
        for i in (0..n - 1).rev() {
            let (ax, ay) = gates[i].point();
            let (bx, by) = gates[i + 1].point();
            let (dx, dy) = (ax - bx, ay - by);
            let f = self.nodes[gates[i + 1].node as usize].factors[q.slot];
            gates[i].cost = st((dx * dx + dy * dy).sqrt() * w(f) + w(gates[i + 1].cost));
        }
        if q.smooth {
            let mut i = 0;
            while i + 1 < gates.len() {
                let mut j = i + 2;
                let mut cut = 0;
                let mut ok = 1;
                while j < gates.len() {
                    if !straight(&gates, i, j) {
                        break;
                    }
                    cut = ok;
                    ok += 1;
                    j += 1;
                }
                if cut != 0 {
                    gates.drain(i + 1..i + 1 + cut);
                }
                i += 1;
            }
        }
        gates
    }
}

fn dist(a: V2, b: V2) -> f64 {
    let (dx, dy) = (w(a.x) - w(b.x), w(a.y) - w(b.y));
    (dx * dx + dy * dy).sqrt()
}

/// geometry.dll `SqrDistance(segment, point)` (0x10019fa0) for a segment
/// from `a` with unit direction `u` and length `len`.
fn sqr_distance(a: V2, u: V2, len: f32, p: V2) -> f64 {
    // Both offsets are stored, but only x is reused from the register.
    let wx = w(p.x) - w(a.x);
    let wy_raw = w(p.y) - w(a.y);
    let wy = w(st(wy_raw));
    let proj = w(u.y) * wy_raw + w(u.x) * wx;
    let t = if proj < 0.0 { 0.0 } else if w(len) < proj { w(len) } else { w(st(proj)) };
    let rx = wx - w(u.x) * t;
    let ry = wy - t * w(u.y);
    ry * ry + rx * rx
}

struct Search {
    found: Option<u32>,
    best: f32,
    parent: Vec<i32>,
}

/// 0x10100c20: where the line from `a` to `b` crosses the gate, kept 5%
/// from its ends.
fn relax(g: &Gate, a: V2, b: V2) -> f32 {
    let dir = V2::new(st(w(b.x) - w(a.x)), st(w(b.y) - w(a.y)));
    let (_, t) = intersecting_lines(a, dir, g.p, g.d);
    if t < 0.05 {
        0.05
    } else if t <= 0.95 {
        t
    } else {
        0.95
    }
}

/// 0x100ffe50: the straight line from gate `i`'s point to gate `j`'s
/// crosses every gate between them.
fn straight(gates: &[Gate], i: usize, j: usize) -> bool {
    let (ax, ay) = gates[i].point();
    let (bx, by) = gates[j].point();
    let a = V2::new(st(ax), st(ay));
    let d = V2::new(st(bx - ax), st(by - ay));
    for g in &gates[i + 1..j] {
        let (t1, t2) = intersecting_lines(a, d, g.p, g.d);
        if t1 < 0.0 || 1.0 < t1 || t2 < 0.0 || 1.0 < t2 {
            return false;
        }
    }
    true
}

/// The engine's priority queue (`queue_priority.h`): a binary min-heap of
/// (key, node) with strict comparisons.
#[derive(Default)]
struct Heap {
    v: Vec<(f32, u32)>,
}

impl Heap {
    fn set(&mut self, i: usize, e: (f32, u32), slot: &mut [usize]) {
        self.v[i] = e;
        slot[e.1 as usize] = i;
    }
    fn swap(&mut self, i: usize, j: usize, slot: &mut [usize]) {
        let (a, b) = (self.v[i], self.v[j]);
        self.set(i, b, slot);
        self.set(j, a, slot);
    }
    fn push(&mut self, key: f32, node: u32, slot: &mut [usize]) {
        self.v.push((key, node));
        let i = self.v.len() - 1;
        slot[node as usize] = i;
        self.up(i, slot);
    }
    fn up(&mut self, mut i: usize, slot: &mut [usize]) {
        while i != 0 {
            let p = (i - 1) / 2;
            if !(self.v[i].0 < self.v[p].0) {
                break;
            }
            self.swap(i, p, slot);
            i = p;
        }
    }
    fn down(&mut self, mut i: usize, slot: &mut [usize]) {
        let n = self.v.len();
        while i < n {
            let (l, r) = (2 * i + 1, 2 * i + 2);
            let mut m = i;
            if l < n && self.v[l].0 < self.v[i].0 {
                m = l;
            }
            if r < n && self.v[r].0 < self.v[m].0 {
                m = r;
            }
            if m == i {
                return;
            }
            self.swap(i, m, slot);
            i = m;
        }
    }
    fn pop(&mut self, slot: &mut [usize]) -> Option<u32> {
        if self.v.is_empty() {
            return None;
        }
        let last = self.v.len() - 1;
        self.swap(0, last, slot);
        let (_, node) = self.v.pop().unwrap();
        slot[node as usize] = usize::MAX;
        self.down(0, slot);
        Some(node)
    }
    fn update(&mut self, i: usize, key: f32, slot: &mut [usize]) {
        let old = self.v[i].0;
        self.v[i].0 = key;
        if key <= old {
            self.up(i, slot);
        } else {
            self.down(i, slot);
        }
    }
}
