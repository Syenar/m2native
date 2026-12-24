//! The path network build (`xPather` pp_network, scene.dll `Build`
//! 0x100faee0): per 10 m block, a BSP of the obstacle edges whose leaves are
//! the navigation nodes, portals between touching leaves (inside a block and
//! across block borders), node centres and cost factors, and portal costs.
//! See docs/simulation.md §3.4.
//!
//! Input is the network as it stands once obstacles (and terrain regions)
//! are registered: the obstacles with their inflated polygons and costs, and
//! each block's obstacle list and edge list. Rounding follows the x87 code
//! (53-bit): values are f64 until the engine stores them to an f32.

#![allow(clippy::needless_range_loop, clippy::needless_late_init, clippy::neg_cmp_op_on_partial_ord)]

use crate::loco::V2;
use crate::num::{st, Lcg};

/// `_DAT_101af040`: the classification tolerance.
const EPS: f64 = 0.01f32 as f64;
const TINY: f64 = 1e-5f32 as f64;
const CAP: f32 = 100000.0;
const INTERNAL: u32 = 0x8000_0000;

fn w(x: f32) -> f64 {
    x as f64
}

/// A directed segment (0x14 bytes): start, extent, owning obstacle.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Seg {
    pub p: V2,
    pub d: V2,
    pub owner: i32,
}

impl Seg {
    pub fn new(p: V2, d: V2, owner: i32) -> Self {
        Seg { p, d, owner }
    }
    fn is_null(&self) -> bool {
        self.d.x == 0.0 && self.d.y == 0.0
    }
    fn zero(&mut self) {
        self.d = V2::new(0.0, 0.0);
    }
    /// 0x100f3d50: from `a` to `b`.
    fn between(a: V2, b: V2, owner: i32) -> Seg {
        Seg { p: a, d: V2::new(st(w(b.x) - w(a.x)), st(w(b.y) - w(a.y))), owner }
    }
}

/// A BSP node (0x18 bytes). A child with bit 31 set is another tree node,
/// otherwise it is a leaf holding a navigation node id.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TreeNode {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub neg: u32,
    pub pos: u32,
    pub parent: u32,
}

impl TreeNode {
    /// 0x100fef50: the line through `s`, normal (d.y, -d.x)/|d|.
    fn from_seg(s: &Seg, parent: u32) -> TreeNode {
        let l2 = w(s.d.x) * w(s.d.x) + w(s.d.y) * w(s.d.y);
        let (ux, uy) = if l2 <= TINY {
            (1.0, 0.0)
        } else {
            let inv = 1.0 / l2.sqrt();
            (w(s.d.x) * inv, w(s.d.y) * inv)
        };
        let a = st(uy);
        let b = st(-ux);
        let c = st(-(w(s.p.x) * w(a) + w(s.p.y) * w(b)));
        TreeNode { a, b, c, neg: 0, pos: 0, parent }
    }

    /// 0x100fefd0: 0 negative side, 1 positive, 2/3 crossing (starting on
    /// the negative/positive side, with the crossing point), 4 on the line.
    fn classify(&self, s: &Seg) -> (u8, V2) {
        let (a, b, c) = (w(self.a), w(self.b), w(self.c));
        let dist = b * w(s.p.y) + w(s.p.x) * a + c;
        let dd = w(s.d.x) * a + w(s.d.y) * b;
        let side;
        if EPS <= dist.abs() {
            if EPS <= (dd + dist).abs() && (dd + dist) * dist <= 0.0 {
                let t = -(dist / dd);
                let x = V2::new(st(w(s.d.x) * t + w(s.p.x)), st(w(s.d.y) * t + w(s.p.y)));
                return (if dist <= 0.0 { 2 } else { 3 }, x);
            }
            side = dist;
        } else {
            if dd.abs() < EPS {
                return (4, V2::new(0.0, 0.0));
            }
            side = dd;
        }
        (if side <= 0.0 { 0 } else { 1 }, V2::new(0.0, 0.0))
    }

    /// 0x100ff0c0: the part of `s` on the negative side and the part on the
    /// positive side (a null extent where there is none).
    fn split(&self, s: &Seg) -> (Seg, Seg) {
        let (k, x) = self.classify(s);
        let mut neg = *s;
        let mut pos = *s;
        let end = V2::new(st(w(s.p.x) + w(s.d.x)), st(w(s.d.y) + w(s.p.y)));
        match k {
            0 => pos.zero(),
            1 => neg.zero(),
            2 => {
                neg = Seg::between(s.p, x, s.owner);
                pos = Seg::between(x, end, s.owner);
            }
            3 => {
                pos = Seg::between(s.p, x, s.owner);
                neg = Seg::between(x, end, s.owner);
            }
            _ => {
                neg.zero();
                pos.zero();
            }
        }
        (neg, pos)
    }
}

/// A clipped piece of a probe line lying in one leaf (0x1c bytes).
#[derive(Debug, Clone, Copy)]
struct Interval {
    s: Seg,
    t0: f32,
    t1: f32,
    leaf: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Obstacle {
    pub costs: Vec<f32>,
    /// Inflated polygon, counter-clockwise.
    pub verts: Vec<V2>,
    /// min x, min y, max x, max y.
    pub bbox: [f32; 4],
    /// Blocks covered (+0x48): first x, first y, last x, last y.
    pub blocks: [u16; 4],
    pub flags: u8,
}

impl Obstacle {
    /// Disabled for path searches (+0x52 bit 2).
    pub fn disabled(&self) -> bool {
        self.flags & 4 != 0
    }
    /// Owned by a unit (+0x52 bit 1).
    pub fn unit(&self) -> bool {
        self.flags & 2 != 0
    }
    /// 0x100f57c0: inside or on the boundary.
    pub fn contains(&self, p: V2) -> bool {
        let n = self.verts.len();
        if n == 0 {
            return true;
        }
        let mut prev = self.verts[n - 1];
        for &cur in &self.verts {
            let c = (w(p.x) - w(prev.x)) * (w(cur.y) - w(prev.y)) - (w(p.y) - w(prev.y)) * (w(cur.x) - w(prev.x));
            if c > 0.0 {
                return false;
            }
            prev = cur;
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Node {
    pub flags: u32,
    pub center: V2,
    pub factors: Vec<f32>,
    pub block: (i16, i16),
    pub portals: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Portal {
    pub a: u32,
    pub b: u32,
    pub costs: Vec<f32>,
    pub seg: Seg,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub obstacles: Vec<usize>,
    pub edges: Vec<Seg>,
    pub tree: Vec<TreeNode>,
    pub nodes: Vec<u32>,
}

/// An obstacle shape as registered with a network (geometry.dll shapes
/// inside `eBoundingTemplate`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    /// `eBox2`: min and max corners.
    Box { min: V2, max: V2 },
    /// `ePolygon2`: radius, and per vertex its position and the unit
    /// direction stored at +0x30 of the 0x3c-byte vertex record.
    Polygon { radius: f32, verts: Vec<(V2, V2)> },
    /// `eObb2`: centre, unit axis and half extents along the axis and its
    /// left normal.
    Obb { center: V2, axis: V2, extent: V2 },
}

impl Shape {
    /// The `eBox2` the geometry virtual constructor makes of the shape.
    fn bounds(&self) -> (V2, V2) {
        match self {
            Shape::Box { min, max } => (*min, *max),
            Shape::Polygon { verts, .. } => {
                let (mut lo, mut hi) = (verts[0].0, verts[0].0);
                for (v, _) in verts {
                    lo = V2::new(lo.x.min(v.x), lo.y.min(v.y));
                    hi = V2::new(hi.x.max(v.x), hi.y.max(v.y));
                }
                (lo, hi)
            }
            Shape::Obb { center, axis, extent } => {
                // [I] the geometry.dll box of an OBB: centre -+ the
                // projected half extents.
                let hx = st(w(axis.x).abs() * w(extent.x) + w(axis.y).abs() * w(extent.y));
                let hy = st(w(axis.y).abs() * w(extent.x) + w(axis.x).abs() * w(extent.y));
                (V2::new(st(w(center.x) - w(hx)), st(w(center.y) - w(hy))), V2::new(st(w(center.x) + w(hx)), st(w(center.y) + w(hy))))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Network {
    /// `g_pnetGridSize`.
    pub size: f32,
    pub origin: V2,
    pub nx: usize,
    pub ny: usize,
    pub slots: usize,
    pub obstacles: Vec<Obstacle>,
    pub blocks: Vec<Block>,
    pub nodes: Vec<Node>,
    pub portals: Vec<Portal>,
    /// +0x20: margin added to a shape's bounding box for its block range.
    pub margin: f32,
    /// +0x24: inflation radius (largest profile radius + 0.005).
    pub inflate: f32,
    /// Freed obstacle slots (+0xb8), reused last first.
    pub obstacle_free: Vec<u32>,
    /// Freed node and portal slots (+0x70, +0x94), reused last first.
    pub node_free: Vec<u32>,
    pub portal_free: Vec<u32>,
    /// Block rectangles waiting for a rebuild (+0xe4): first x, first y,
    /// last x, last y. Obstacle inserts and removals queue them; the next
    /// query applies them ([`Network::apply_pending`]).
    pub pending: Vec<[i64; 4]>,
}

impl Network {
    fn bx(&self, i: i64) -> f64 {
        st(i as f64 * w(self.size) + w(self.origin.x)) as f64
    }
    fn by(&self, j: i64) -> f64 {
        st(j as f64 * w(self.size) + w(self.origin.y)) as f64
    }
    fn block_index(&self, x: usize, y: usize) -> usize {
        self.nx * y + x
    }

    /// `Build` after obstacle registration: every block's BSP and leaves,
    /// then portals and node finalisation, then portal costs. `rng` is the
    /// synced game randomizer, which the BSP draws from.
    pub fn build(&mut self, rng: &mut Lcg) {
        for y in 0..self.ny {
            for x in 0..self.nx {
                self.build_block(x, y, rng);
            }
        }
        for y in 0..self.ny {
            for x in 0..self.nx {
                self.internal_portals(x, y);
                self.border_portals(x, y, 1, 0);
                self.border_portals(x, y, 0, 1);
                self.finalise(x, y);
            }
        }
        for y in 0..self.ny {
            for x in 0..self.nx {
                self.block_costs(x, y);
            }
        }
    }

    /// 0x100f53e0: costs of the block's nodes' portals that have none yet.
    fn block_costs(&mut self, x: usize, y: usize) {
        let bi = self.block_index(x, y);
        for k in 0..self.blocks[bi].nodes.len() {
            let n = self.blocks[bi].nodes[k] as usize;
            for j in 0..self.nodes[n].portals.len() {
                let p = self.nodes[n].portals[j] as usize;
                let max = self.portals[p].costs.iter().fold(0.0f32, |m, &c| if m < c { c } else { m });
                if self.slots == 0 || max == 0.0 {
                    self.portal_cost(p);
                }
            }
        }
    }

    /// `0x100f9210`: rebuild the blocks in `lo..=hi` (block coordinates)
    /// after their obstacles changed. Neighbours drop their portals into
    /// the rectangle, the rectangle's nodes and portals are freed, then the
    /// blocks get new trees and nodes (reusing freed slots), new internal
    /// and border portals, centres, factors and portal costs. Neighbour
    /// centres are left as they were.
    pub fn rebuild(&mut self, lo: (i64, i64), hi: (i64, i64), rng: &mut Lcg) {
        for x in lo.0..=hi.0 {
            self.drop_portals_into(x, lo.1 - 1, 0, 1);
            self.drop_portals_into(x, hi.1 + 1, 0, -1);
        }
        for y in lo.1..=hi.1 {
            self.drop_portals_into(lo.0 - 1, y, 1, 0);
            self.drop_portals_into(hi.0 + 1, y, -1, 0);
        }
        let blocks = |f: &mut dyn FnMut(usize, usize)| {
            for y in lo.1..=hi.1 {
                for x in lo.0..=hi.0 {
                    f(x as usize, y as usize);
                }
            }
        };
        blocks(&mut |x, y| {
            let bi = self.block_index(x, y);
            self.blocks[bi].tree.clear();
            for k in 0..self.blocks[bi].nodes.len() {
                let n = self.blocks[bi].nodes[k] as usize;
                for j in 0..self.nodes[n].portals.len() {
                    let p = self.nodes[n].portals[j] as usize;
                    if (self.portals[p].a as i32) >= 0 {
                        self.portals[p].a = u32::MAX;
                        self.portals[p].b = u32::MAX;
                        self.portal_free.push(p as u32);
                    }
                }
                self.node_free.push(n as u32);
                // 0x100f5730.
                let node = &mut self.nodes[n];
                node.portals.clear();
                node.center = V2::new(0.0, 0.0);
                node.flags = (node.flags & 0xbfff_ffff) | 0x3fff_ffff;
                node.block = (-2000, -2000);
            }
            self.blocks[bi].nodes.clear();
        });
        blocks(&mut |x, y| self.build_block(x, y, rng));
        blocks(&mut |x, y| {
            self.internal_portals(x, y);
            self.border_portals(x, y, 0, 1);
            self.border_portals(x, y, 1, 0);
        });
        if lo.1 >= 1 {
            for x in lo.0..=hi.0 {
                self.border_portals(x as usize, (lo.1 - 1) as usize, 0, 1);
            }
        }
        if lo.0 >= 1 {
            for y in lo.1..=hi.1 {
                self.border_portals((lo.0 - 1) as usize, y as usize, 1, 0);
            }
        }
        blocks(&mut |x, y| self.finalise(x, y));
        blocks(&mut |x, y| self.block_costs(x, y));
    }

    /// `0x100f5c90`: set obstacle `oi`'s disabled flag, then for every node
    /// in its blocks whose centre it contains, recompute the factors over
    /// the block's enabled obstacles containing the centre (stopping once
    /// every slot is at the cap) and recompute all the node's portal costs.
    /// Trees, centres and the unit-blocked flag stay as they were.
    pub fn set_disabled(&mut self, oi: usize, on: bool) {
        let o = &mut self.obstacles[oi];
        o.flags = (o.flags & !4) | if on { 4 } else { 0 };
        let [x0, y0, x1, y1] = o.blocks;
        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let bi = self.block_index(x, y);
                for k in 0..self.blocks[bi].nodes.len() {
                    let n = self.blocks[bi].nodes[k] as usize;
                    let c = self.nodes[n].center;
                    if !self.obstacles[oi].contains(c) {
                        continue;
                    }
                    let mut f = [1.0f32; 8];
                    for &bo in &self.blocks[bi].obstacles {
                        let o = &self.obstacles[bo];
                        if !o.contains(c) || o.disabled() {
                            continue;
                        }
                        for s in 0..self.slots {
                            let v = w(f[s]) + w(o.costs[s]);
                            f[s] = if w(CAP) < v { CAP } else { st(v) };
                        }
                        let min = f[..self.slots].iter().fold(CAP, |m, &v| if v < m { v } else { m });
                        if self.slots == 0 || CAP <= min {
                            break;
                        }
                    }
                    self.nodes[n].factors = f[..self.slots].to_vec();
                    for j in 0..self.nodes[n].portals.len() {
                        let p = self.nodes[n].portals[j] as usize;
                        self.portal_cost(p);
                    }
                }
            }
        }
    }

    /// `xNetwork::InsertObstacle` (0x100fab60) for one network: insert the
    /// shape (0x100f9fa0 / 0x100f96f0) and queue the rebuild of the blocks
    /// it covers. Returns the obstacle index.
    pub fn insert_obstacle(&mut self, shape: &Shape, costs: &[f32; 8], owned: bool) -> Option<usize> {
        let idx = self.insert_shape(shape, costs, owned)?;
        let [x0, y0, x1, y1] = self.obstacles[idx].blocks;
        self.pending.push([x0 as i64, y0 as i64, x1 as i64, y1 as i64]);
        Some(idx)
    }

    /// `0x100f7c80` (per network, from `xNetwork::RemoveObstacle`
    /// 0x100f7f80): take obstacle `oi` out of the lists of the blocks it
    /// covers (rows outer, columns inner; the first matching entry), drop
    /// its edges from those blocks' edge lists (order kept), queue the
    /// rebuild of its block rectangle, clear the record (costs, vertices,
    /// block range, the low flag bits; the bounding box stays) and put the
    /// slot on the free list.
    pub fn remove_obstacle(&mut self, oi: usize) {
        let [x0, y0, x1, y1] = self.obstacles[oi].blocks;
        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let bi = self.block_index(x, y);
                let b = &mut self.blocks[bi];
                if let Some(k) = b.obstacles.iter().position(|&o| o == oi) {
                    b.obstacles.remove(k);
                }
                if !b.edges.is_empty() {
                    b.edges.retain(|e| e.owner != oi as i32);
                }
            }
        }
        self.pending.push([x0 as i64, y0 as i64, x1 as i64, y1 as i64]);
        let o = &mut self.obstacles[oi];
        o.verts.clear();
        for c in o.costs.iter_mut() {
            *c = 0.0;
        }
        o.flags &= 0xf0;
        o.blocks = [0; 4];
        self.obstacle_free.push(oi as u32);
    }

    /// `0x100f6860`, with more than one rectangle queued: drop every
    /// rectangle another live one contains (of two equal ones the later
    /// goes), keeping the order of the rest.
    pub fn merge_pending(&mut self) {
        let n = self.pending.len();
        if n <= 1 {
            return;
        }
        for i in 0..n {
            if self.pending[i][0] < 0 {
                continue;
            }
            for j in 0..n {
                let (a, b) = (self.pending[i], self.pending[j]);
                if i != j && b[0] >= 0 && a[0] <= b[0] && a[1] <= b[1] && b[2] <= a[2] && b[3] <= a[3] {
                    self.pending[j][0] = -1;
                }
            }
        }
        self.pending.retain(|r| r[0] >= 0);
    }

    /// `0x100faa90`, run at the start of a network query: with more than
    /// one queued rectangle, drop every rectangle another one contains
    /// (0x100f6860; of two equal ones the later goes), then rebuild each
    /// left in queue order (0x100f9210) and empty the queue. `rng` is the
    /// synced randomizer the BSP draws from. Terrain changes (0x100fa1c0)
    /// are not modelled.
    pub fn apply_pending(&mut self, rng: &mut Lcg) {
        if self.pending.is_empty() {
            return;
        }
        self.merge_pending();
        let rects = std::mem::take(&mut self.pending);
        for r in rects {
            self.rebuild((r[0], r[1]), (r[2], r[3]), rng);
        }
    }

    /// 0x100f3e40 then 0x100f3f40: the block holding `p`, clamped to the
    /// grid.
    fn block_of(&self, p: V2) -> (i64, i64) {
        let t = |v: f32, o: f32| st((w(v) - w(o)) / w(self.size)).trunc() as i64;
        let (x, y) = (t(p.x, self.origin.x), t(p.y, self.origin.y));
        (x.clamp(0, self.nx as i64 - 1).max(0), y.clamp(0, self.ny as i64 - 1).max(0))
    }

    /// `0x100f96f0`: inflate `shape` (0x100f7170) and register it as an
    /// obstacle with `costs` (8 slots), its edges going to every block they
    /// cross. `owned` is the caller's flag (terrain regions pass 1), kept
    /// in flag bits 0 and 3. Returns the obstacle index, or `None` when
    /// inflation gives no vertices.
    pub fn insert_shape(&mut self, shape: &Shape, costs: &[f32; 8], owned: bool) -> Option<usize> {
        self.insert_shape_in(shape, costs, owned, None)
    }

    /// [`Self::insert_shape`] with the starting block range given instead
    /// of taken from the shape's box (for shapes whose box the caller
    /// knows better, such as a recorded game's cached one).
    pub fn insert_shape_in(&mut self, shape: &Shape, costs: &[f32; 8], owned: bool, range: Option<[u16; 4]>) -> Option<usize> {
        let verts = self.inflate_shape(shape);
        if verts.is_empty() {
            return None;
        }
        let (lo, hi) = shape.bounds();
        let m = w(self.margin);
        let (b0, b1) = match range {
            Some([x0, y0, x1, y1]) => ((x0 as i64, y0 as i64), (x1 as i64, y1 as i64)),
            None => (self.block_of(V2::new(st(w(lo.x) - m), st(w(lo.y) - m))), self.block_of(V2::new(st(m + w(hi.x)), st(m + w(hi.y))))),
        };
        let o = Obstacle {
            costs: costs[..self.slots].to_vec(),
            verts: verts.clone(),
            bbox: [verts[0].x, verts[0].y, verts[0].x, verts[0].y],
            blocks: [b0.0 as u16, b0.1 as u16, b1.0 as u16, b1.1 as u16],
            flags: if owned { 9 } else { 0 },
        };
        let idx = match self.obstacle_free.pop() {
            Some(i) => {
                self.obstacles[i as usize] = o;
                i as usize
            }
            None => {
                self.obstacles.push(o);
                self.obstacles.len() - 1
            }
        };
        let n = verts.len();
        for i in 0..n {
            let (p, q) = (verts[i], verts[(i + 1) % n]);
            let d = V2::new(st(w(q.x) - w(p.x)), st(w(q.y) - w(p.y)));
            self.register_edge(idx, Seg::new(p, d, idx as i32));
            let b = &mut self.obstacles[idx].bbox;
            if b[0] <= p.x {
                if b[2] < p.x {
                    b[2] = p.x;
                }
            } else {
                b[0] = p.x;
            }
            if b[1] <= p.y {
                if b[3] < p.y {
                    b[3] = p.y;
                }
            } else {
                b[1] = p.y;
            }
        }
        let [x0, y0, x1, y1] = self.obstacles[idx].blocks;
        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let bi = self.block_index(x, y);
                self.blocks[bi].obstacles.push(idx);
            }
        }
        Some(idx)
    }

    /// 0x100f6fa0: add obstacle `oi`'s edge `e` to every block its end
    /// points span, clipped to each, widening the obstacle's block range.
    fn register_edge(&mut self, oi: usize, e: Seg) {
        let end = V2::new(st(w(e.d.x) + w(e.p.x)), st(w(e.d.y) + w(e.p.y)));
        let (a, b) = (self.block_of_raw(e.p), self.block_of_raw(end));
        let (mut x0, mut x1) = (a.0, b.0);
        let (mut y0, mut y1) = (a.1, b.1);
        if x1 < x0 {
            std::mem::swap(&mut x0, &mut x1);
        }
        if y1 < y0 {
            std::mem::swap(&mut y0, &mut y1);
        }
        let clampx = |v: i64| v.clamp(0, self.nx as i64 - 1).max(0);
        let clampy = |v: i64| v.clamp(0, self.ny as i64 - 1).max(0);
        let (x0, x1, y0, y1) = (clampx(x0), clampx(x1), clampy(y0), clampy(y1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let mut s = e;
                self.clip_to_block(&mut s, x as usize, y as usize);
                if s.d.x != 0.0 || s.d.y != 0.0 {
                    let bi = self.block_index(x as usize, y as usize);
                    self.blocks[bi].edges.push(Seg::new(s.p, s.d, oi as i32));
                    let r = &mut self.obstacles[oi].blocks;
                    let (ux, uy) = (x as u16, y as u16);
                    if ux < r[0] {
                        r[0] = ux;
                    } else if r[2] < ux {
                        r[2] = ux;
                    }
                    if uy < r[1] {
                        r[1] = uy;
                    } else if r[3] < uy {
                        r[3] = uy;
                    }
                }
            }
        }
    }

    /// 0x100f3e40 without the clamp.
    fn block_of_raw(&self, p: V2) -> (i64, i64) {
        let t = |v: f32, o: f32| st((w(v) - w(o)) / w(self.size)).trunc() as i64;
        (t(p.x, self.origin.x), t(p.y, self.origin.y))
    }

    /// 0x100f7170: the shape's polygon grown by the inflation radius.
    fn inflate_shape(&self, shape: &Shape) -> Vec<V2> {
        let r = w(self.inflate);
        match shape {
            Shape::Box { min, max } => {
                let (x0, y0) = (st(w(min.x) - r), st(w(min.y) - r));
                let (x1, y1) = (st(r + w(max.x)), st(r + w(max.y)));
                vec![V2::new(x0, y0), V2::new(x1, y0), V2::new(x1, y1), V2::new(x0, y1)]
            }
            Shape::Polygon { radius, verts } => inflate_polygon(verts, st(r + w(*radius))),
            Shape::Obb { center: c, axis: a, extent: e } => {
                // 0x100f7170, eObb2 (asm 0x100f72c5..0x100f73e1): the
                // extents grow by R (sums kept unrounded); the products
                // are stored as f32 but the first corner is summed from
                // the unrounded registers, the other three reload the
                // stored values.
                let (ea, eb) = (w(e.x) + r, w(e.y) + r);
                let (a0, b0) = (w(a.x) * ea, w(a.y) * ea);
                let (p0, q0) = (-w(a.y) * eb, w(a.x) * eb);
                let (cx, cy) = (w(c.x), w(c.y));
                let (ax, ay, px, py) = (w(st(a0)), w(st(b0)), w(st(p0)), w(st(q0)));
                vec![
                    V2::new(st((cx + a0) + p0), st((b0 + cy) + q0)),
                    V2::new(st((cx - ax) + px), st((cy - ay) + py)),
                    V2::new(st((cx - ax) - px), st((cy - ay) - py)),
                    V2::new(st((cx + ax) - px), st((ay + cy) - py)),
                ]
            }
        }
    }

    /// 0x100f5a70: remove from the nodes of block (x, y) the portals to
    /// block (x + dx, y + dy), from the first one on, keeping order.
    fn drop_portals_into(&mut self, x: i64, y: i64, dx: i64, dy: i64) {
        let (tx, ty) = (x + dx, y + dy);
        let inside = |a: i64, b: i64| a >= 0 && (a as usize) < self.nx && b >= 0 && (b as usize) < self.ny;
        if !inside(x, y) || !inside(tx, ty) {
            return;
        }
        let target = (tx as i16, ty as i16);
        let bi = self.block_index(x as usize, y as usize);
        for k in 0..self.blocks[bi].nodes.len() {
            let n = self.blocks[bi].nodes[k] as usize;
            let touches = |net: &Network, p: u32| {
                let q = &net.portals[p as usize];
                net.nodes[q.a as usize].block == target || net.nodes[q.b as usize].block == target
            };
            let list = std::mem::take(&mut self.nodes[n].portals);
            let kept = match list.iter().position(|&p| touches(self, p)) {
                None => list,
                Some(first) => {
                    let mut kept = list[..first].to_vec();
                    kept.extend(list[first + 1..].iter().copied().filter(|&p| !touches(self, p)));
                    kept
                }
            };
            self.nodes[n].portals = kept;
        }
    }

    /// 0x100f8ac0 / 0x100f4d60.
    fn new_node(&mut self, bx: usize, by: usize) -> u32 {
        if let Some(id) = self.node_free.pop() {
            let n = &mut self.nodes[id as usize];
            n.flags &= 0xbfff_ffff;
            n.center = V2::new(0.0, 0.0);
            n.factors = vec![1.0; self.slots];
            n.block = (bx as i16, by as i16);
            n.portals.clear();
            return id;
        }
        self.nodes.push(Node { flags: 0, center: V2::new(0.0, 0.0), factors: vec![1.0; self.slots], block: (bx as i16, by as i16), portals: Vec::new() });
        (self.nodes.len() - 1) as u32
    }

    /// 0x100f8bc0: gather the block's edges, cut them by geometry obstacles,
    /// build the BSP and make a node for every leaf.
    fn build_block(&mut self, bx: usize, by: usize, rng: &mut Lcg) {
        let bi = self.block_index(bx, by);
        let mut g = self.block_segments(bx, by);
        let n = g.len();
        let mut tree = Vec::new();
        build_bsp(&mut tree, &mut g, 0, n, rng);
        self.place_tree(bx, by, bi, tree);
    }

    /// The BSP draws of block (bx, by) only, as [`Self::build_block`] makes
    /// them, without keeping the tree (for a network searched by nobody).
    pub fn block_draws(&self, bx: usize, by: usize, rng: &mut Lcg) {
        let mut g = self.block_segments(bx, by);
        let n = g.len();
        build_bsp(&mut Vec::new(), &mut g, 0, n, rng);
    }

    /// [`Self::build`]'s draws only.
    pub fn build_draws(&self, rng: &mut Lcg) {
        for y in 0..self.ny {
            for x in 0..self.nx {
                self.block_draws(x, y, rng);
            }
        }
    }

    /// [`Self::apply_pending`]'s draws only (the queue merged and emptied as
    /// there).
    pub fn apply_pending_draws(&mut self, rng: &mut Lcg) {
        if self.pending.is_empty() {
            return;
        }
        self.merge_pending();
        for r in std::mem::take(&mut self.pending) {
            for y in r[1]..=r[3] {
                for x in r[0]..=r[2] {
                    self.block_draws(x as usize, y as usize, rng);
                }
            }
        }
    }

    /// The block's edges, cut by its geometry obstacles (first half of
    /// 0x100f8bc0).
    fn block_segments(&self, bx: usize, by: usize) -> Vec<Seg> {
        let bi = self.block_index(bx, by);
        let mut g = self.blocks[bi].edges.clone();
        for k in 0..self.blocks[bi].obstacles.len() {
            let oi = self.blocks[bi].obstacles[k];
            let o = &self.obstacles[oi];
            let min = o.costs.iter().fold(CAP, |m, &c| if c < m { c } else { m });
            if !(self.slots == 0 || CAP <= min) || o.unit() {
                continue;
            }
            let mut count = g.len();
            let mut i = 0;
            while i < count {
                let e = g[i];
                if e.owner != oi as i32 && !e.is_null() {
                    let mx = st(w(e.d.x) * 0.5 + w(e.p.x));
                    let my = st(w(e.p.y) + w(e.d.y) * 0.5);
                    let cx = if mx < o.bbox[0] { o.bbox[0] } else if mx <= o.bbox[2] { mx } else { o.bbox[2] };
                    let cy = if my < o.bbox[1] { o.bbox[1] } else if my <= o.bbox[3] { my } else { o.bbox[3] };
                    let dx = w(cx) - w(mx);
                    let dy = w(cy) - w(my);
                    if dx * dx + dy * dy < w(e.d.y) * w(e.d.y) + w(e.d.x) * w(e.d.x) {
                        let mut rest = e;
                        clip_outside(o, oi as i32, &mut g[i], &mut rest);
                        if g[i].is_null() {
                            g.remove(i);
                            count -= 1;
                            i = i.wrapping_sub(1);
                        }
                        if !rest.is_null() {
                            g.push(rest);
                        }
                    }
                }
                i = i.wrapping_add(1);
            }
        }
        g
    }

    /// Second half of 0x100f8bc0: a node for every leaf of `tree`.
    fn place_tree(&mut self, bx: usize, by: usize, bi: usize, mut tree: Vec<TreeNode>) {
        for t in 0..tree.len() {
            for side in 0..2 {
                let child = if side == 0 { tree[t].neg } else { tree[t].pos };
                if child & INTERNAL == 0 {
                    let id = self.new_node(bx, by);
                    let v = (child & INTERNAL) | id;
                    if side == 0 {
                        tree[t].neg = v;
                    } else {
                        tree[t].pos = v;
                    }
                    let f = &mut self.nodes[id as usize].flags;
                    *f = (*f & 0xc000_0000) | (t as u32 & 0x3fff_ffff);
                    self.blocks[bi].nodes.push(id);
                }
            }
        }
        if tree.is_empty() {
            let x0 = (bx as i64 - 1) as f64 * w(self.size) + w(self.origin.x);
            let p = V2::new(st(x0), st(self.by(by as i64)));
            let y1 = (by as i64 + 1) as f64 * w(self.size) + w(self.origin.y);
            let d = V2::new(0.0, st(y1 - w(p.y)));
            let mut t = TreeNode::from_seg(&Seg::new(p, d, 0), 0);
            let id = self.new_node(bx, by);
            t.neg = id;
            t.pos = id;
            tree.push(t);
            self.nodes[id as usize].flags &= 0xc000_0000;
            self.blocks[bi].nodes.push(id);
            let (sz, ox, oy) = (w(self.size), w(self.origin.x), w(self.origin.y));
            let cx = ((bx as f64 * sz + ox) + ((bx + 1) as f64 * sz + ox)) * 0.5;
            let cy = (by as f64 * sz + oy + w(st((by + 1) as f64 * sz)) + oy) * 0.5;
            self.nodes[id as usize].center = V2::new(st(cx), st(cy));
        }
        self.blocks[bi].tree = tree;
    }

    /// 0x100f8780: portals between the leaves on either side of every
    /// splitting line, last tree node first.
    fn internal_portals(&mut self, bx: usize, by: usize) {
        let bi = self.block_index(bx, by);
        if self.blocks[bi].nodes.len() < 2 {
            return;
        }
        for t in (0..self.blocks[bi].tree.len()).rev() {
            let mut probe = self.probe_line(bx, by, t);
            self.clip_to_block(&mut probe, bx, by);
            let tree = &self.blocks[bi].tree;
            // 0x100f47c0: clip to the tree node's region, walking up.
            let mut cur = t;
            loop {
                let parent = tree[cur].parent as usize;
                if cur == 0 && parent == 0 {
                    break;
                }
                let pn = &tree[parent];
                let keep_pos = pn.pos & INTERNAL != 0 && (pn.pos & !INTERNAL) as usize == cur;
                let (neg, pos) = pn.split(&probe);
                probe = if keep_pos { pos } else { neg };
                cur = parent;
            }
            let mut la = Vec::new();
            let mut lb = Vec::new();
            let node = tree[t];
            if node.neg & INTERNAL != 0 {
                collect(tree, (node.neg & !INTERNAL) as usize, &probe, &mut la);
            } else {
                la.push(Interval { s: probe, t0: 0.0, t1: 0.0, leaf: node.neg & !INTERNAL });
            }
            if node.pos & INTERNAL != 0 {
                collect(tree, (node.pos & !INTERNAL) as usize, &probe, &mut lb);
            } else {
                lb.push(Interval { s: probe, t0: 0.0, t1: 0.0, leaf: node.pos & !INTERNAL });
            }
            self.sweep(probe.p, probe.d, la, lb);
        }
    }

    /// 0x100f48e0: a 3-block-long stretch of tree node `t`'s line centred
    /// on the block centre.
    fn probe_line(&self, bx: usize, by: usize, t: usize) -> Seg {
        let n = &self.blocks[self.block_index(bx, by)].tree[t];
        let (a, b, c) = (w(n.a), w(n.b), w(n.c));
        let fx = a * -c;
        let fy = b * -c;
        let s = w(self.size);
        let cx = (bx as f64 + 0.5) * s + w(self.origin.x);
        let cy = (by as f64 + 0.5) * s + w(self.origin.y);
        let along = (cx - fx) * -b + (cy - fy) * a;
        let h = s * 1.5;
        let lo = along - h;
        // -b*lo goes through memory; the start is stored with `fst` and
        // the extent subtracts the unrounded start.
        let px = w(st(-b * lo)) + fx;
        let py = lo * a + fy;
        let hi = h + along;
        Seg::new(V2::new(st(px), st(py)), V2::new(st((hi * -b + fx) - px), st((a * hi + fy) - py)), 0)
    }

    /// 0x100f3ff0: clip to the block square.
    fn clip_to_block(&self, s: &mut Seg, bx: usize, by: usize) {
        let lo = V2::new(st(self.bx(bx as i64)), st(self.by(by as i64)));
        let hi = V2::new(st(self.bx(bx as i64 + 1)), st(self.by(by as i64 + 1)));
        half_plane(s, lo, (1.0, 0.0));
        half_plane(s, lo, (0.0, 1.0));
        half_plane(s, hi, (0.0, -1.0));
        half_plane(s, hi, (-1.0, 0.0));
    }

    /// 0x100f8510: portals across the right (dx = 1) or upper (dy = 1)
    /// border to the neighbouring block.
    fn border_portals(&mut self, bx: usize, by: usize, dx: usize, dy: usize) {
        let (nx, ny) = (bx + dx, by + dy);
        if nx >= self.nx || ny >= self.ny {
            return;
        }
        let (p, end) = if dx == 0 {
            let y = st(self.by(by as i64 + 1));
            (V2::new(st(self.bx(bx as i64)), y), V2::new(st(self.bx(bx as i64 + 1)), y))
        } else {
            let x = st(self.bx(bx as i64 + 1));
            (V2::new(x, st(self.by(by as i64))), V2::new(x, st(self.by(by as i64 + 1))))
        };
        let probe = Seg::between(p, end, 0);
        let mut la = Vec::new();
        let mut lb = Vec::new();
        collect(&self.blocks[self.block_index(bx, by)].tree, 0, &probe, &mut la);
        collect(&self.blocks[self.block_index(nx, ny)].tree, 0, &probe, &mut lb);
        self.sweep(probe.p, probe.d, la, lb);
    }

    /// 0x100f8150: a portal for every overlap of an interval of `la` with
    /// one of `lb` along the probe line.
    fn sweep(&mut self, p: V2, d: V2, mut la: Vec<Interval>, mut lb: Vec<Interval>) {
        let (ux, uy) = unit(d);
        project(p, (ux, uy), &mut la);
        project(p, (ux, uy), &mut lb);
        let (mut i, mut j) = (0, 0);
        while i < la.len() && j < lb.len() {
            let (a, b) = (la[i], lb[j]);
            if w(b.t0) + EPS < w(a.t1) && w(a.t0) + EPS < w(b.t1) {
                let lo = if b.t0 < a.t0 { a.t0 } else { b.t0 };
                let hi = if a.t1 <= b.t1 { a.t1 } else { b.t1 };
                // The direction is stored as f32 here; the start is stored
                // but the extent subtracts its unrounded value.
                let (vx, vy) = (w(st(ux)), w(st(uy)));
                let sx = vx * w(lo) + w(p.x);
                let sy = vy * w(lo) + w(p.y);
                let seg = Seg::new(V2::new(st(sx), st(sy)), V2::new(st((w(p.x) + vx * w(hi)) - sx), st((w(p.y) + vy * w(hi)) - sy)), 0);
                self.add_portal(a.leaf, b.leaf, seg);
            }
            if b.t1 <= a.t1 {
                j += 1;
            } else {
                i += 1;
            }
        }
    }

    /// 0x100f7b10.
    fn add_portal(&mut self, a: u32, b: u32, seg: Seg) {
        let p = Portal { a, b, costs: vec![0.0; self.slots], seg };
        let id = match self.portal_free.pop() {
            Some(id) => {
                self.portals[id as usize] = p;
                id
            }
            None => {
                self.portals.push(p);
                (self.portals.len() - 1) as u32
            }
        };
        self.nodes[a as usize].portals.push(id);
        self.nodes[b as usize].portals.push(id);
    }

    /// 0x100f5820: node centres (length-weighted mean of portal midpoints)
    /// and cost factors (1 + the costs of the block's obstacles containing
    /// the centre).
    fn finalise(&mut self, bx: usize, by: usize) {
        let bi = self.block_index(bx, by);
        for k in 0..self.blocks[bi].nodes.len() {
            let n = self.blocks[bi].nodes[k] as usize;
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            let mut total = 0.0f64;
            if self.nodes[n].portals.is_empty() {
                self.nodes[n].center = V2::new(0.0, 0.0);
                continue;
            }
            for &pi in &self.nodes[n].portals {
                let s = self.portals[pi as usize].seg;
                let len = (w(s.d.x) * w(s.d.x) + w(s.d.y) * w(s.d.y)).sqrt();
                cx = st((w(s.p.x) + w(s.d.x) * 0.5) * len + w(cx));
                cy = st((w(s.d.y) * 0.5 + w(s.p.y)) * len + w(cy));
                total += len;
            }
            if TINY < total {
                let inv = 1.0 / total;
                let c = V2::new(st(w(cx) * inv), st(inv * w(cy)));
                let mut f = [1.0f32; 8];
                let mut unit_inf = false;
                for &oi in &self.blocks[bi].obstacles {
                    let o = &self.obstacles[oi];
                    if !o.contains(c) {
                        continue;
                    }
                    for s in 0..self.slots {
                        let v = w(f[s]) + w(o.costs[s]);
                        f[s] = if w(CAP) < v { CAP } else { st(v) };
                    }
                    if self.slots != 0 {
                        let max = o.costs.iter().fold(0.0f32, |m, &c| if m < c { c } else { m });
                        if CAP <= max {
                            if !o.unit() {
                                unit_inf = false;
                                break;
                            }
                            unit_inf = true;
                        }
                    }
                }
                let node = &mut self.nodes[n];
                node.center = c;
                node.flags = (node.flags & !0x4000_0000) | if unit_inf { 0x4000_0000 } else { 0 };
                node.factors = f[..self.slots].to_vec();
            } else {
                self.nodes[n].center = V2::new(st(w(cx)), st(w(cy)));
            }
        }
    }

    /// 0x100f4e50: per slot, |cA - X| fA + |cB - X| fB where X is where the
    /// line between the centres crosses the portal, kept 5% from its ends.
    fn portal_cost(&mut self, pi: usize) {
        let p = &self.portals[pi];
        let (na, nb) = (&self.nodes[p.a as usize], &self.nodes[p.b as usize]);
        let mut costs = vec![0.0f32; self.slots];
        for s in 0..self.slots {
            let (fa, fb) = (na.factors[s], nb.factors[s]);
            costs[s] = if CAP <= fa || !(fb < CAP) {
                CAP
            } else {
                let dir = V2::new(st(w(nb.center.x) - w(na.center.x)), st(w(nb.center.y) - w(na.center.y)));
                let (_, t2) = intersecting_lines(na.center, dir, p.seg.p, p.seg.d);
                let t = if w(t2) < 0.05f32 as f64 { 0.05f32 } else if w(t2) <= 0.95f32 as f64 { t2 } else { 0.95f32 };
                let x = V2::new(st(w(p.seg.d.x) * w(t) + w(p.seg.p.x)), st(w(t) * w(p.seg.d.y) + w(p.seg.p.y)));
                let (ax, ay) = (w(na.center.x) - w(x.x), w(na.center.y) - w(x.y));
                let (bxx, byy) = (w(nb.center.x) - w(x.x), w(nb.center.y) - w(x.y));
                st((ay * ay + ax * ax).sqrt() * w(fa) + (byy * byy + bxx * bxx).sqrt() * w(fb))
            };
        }
        self.portals[pi].costs = costs;
    }
}

/// The polygon branch of 0x100f7170: per vertex, a mitred corner when the
/// half-angle cosine between the neighbouring edge directions is at least
/// 0.6, else a bevel of two points.
fn inflate_polygon(verts: &[(V2, V2)], r: f32) -> Vec<V2> {
    let n = verts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (p, a) = verts[i];
        let b = verts[(n - 1 + i) % n].1;
        let dot = w(a.x) * w(b.x) + w(a.y) * w(b.y);
        let half = (dot.clamp(-1.0, 1.0).acos() * 0.5).cos();
        if 0.6 <= half {
            let (sx, sy) = (w(a.x) + w(b.x), w(a.y) + w(b.y));
            let l2 = sx * sx + sy * sy;
            let (mx, my) = if l2 <= TINY {
                (1.0, 0.0)
            } else {
                let k = w(r) / half / l2.sqrt();
                (k * sx, sy * k)
            };
            out.push(V2::new(st(mx + w(p.x)), st(my + w(p.y))));
        } else {
            let (sx, sy) = (w(st(w(a.x) + w(b.x))), w(st(w(a.y) + w(b.y))));
            let l2 = w(st(sx * sx + sy * sy));
            let (nx, ny) = if l2 <= TINY { (1.0f32, 0.0f32) } else {
                let k = st(1.0 / l2.sqrt());
                (st(w(k) * sx), st(w(k) * sy))
            };
            let base = V2::new(st(w(nx) * w(r) + w(p.x)), st(w(ny) * w(r) + w(p.y)));
            let pb = V2::new(st(w(b.x) * w(r) + w(p.x)), st(w(b.y) * w(r) + w(p.y)));
            let pa = V2::new(st(w(a.x) * w(r) + w(p.x)), st(w(r) * w(a.y) + w(p.y)));
            let tang = V2::new(ny, -nx);
            let (t1, _) = intersecting_lines(base, tang, pb, V2::new(b.y, -b.x));
            out.push(V2::new(st(w(ny) * w(t1) + w(base.x)), st(w(t1) * w(-nx) + w(base.y))));
            let (t2, _) = intersecting_lines(base, tang, pa, V2::new(a.y, -a.x));
            out.push(V2::new(st(w(ny) * w(t2) + w(base.x)), st(w(t2) * w(-nx) + w(base.y))));
        }
    }
    out
}

/// geometry.dll `IntersectingLines` (0x1001e890): parameters along both
/// lines of their crossing; (0, 0) when nearly parallel.
pub fn intersecting_lines(p1: V2, d1: V2, p2: V2, d2: V2) -> (f32, f32) {
    let wx = st(w(p2.x) - w(p1.x)) as f64;
    let wy = st(w(p2.y) - w(p1.y)) as f64;
    let det = st(w(d2.x) * w(d1.y) - w(d1.x) * w(d2.y)) as f64;
    if det.abs() <= TINY {
        return (0.0, 0.0);
    }
    let inv = 1.0 / det;
    let t1 = st((w(d2.x) * wy - w(d2.y) * wx) * inv);
    let t2 = st((wy * w(d1.x) - wx * w(d1.y)) * inv);
    (t1, t2)
}

/// Unit direction, (1, 0) when degenerate.
fn unit(d: V2) -> (f64, f64) {
    let l2 = w(d.x) * w(d.x) + w(d.y) * w(d.y);
    if l2 <= TINY {
        (1.0, 0.0)
    } else {
        let inv = 1.0 / l2.sqrt();
        (inv * w(d.x), inv * w(d.y))
    }
}

/// 0x100f80a0: parameters of each interval along the probe line, then the
/// engine's `std::sort` by start.
fn project(p: V2, (ux, uy): (f64, f64), list: &mut [Interval]) {
    for q in list.iter_mut() {
        let t0 = (w(q.s.p.x) - w(p.x)) * ux + (w(q.s.p.y) - w(p.y)) * uy;
        q.t0 = st(t0);
        q.t1 = st(w(q.s.d.x) * ux + w(q.s.d.y) * uy + t0);
    }
    msvc_sort(list);
}

/// 0x100ff3f0: keep the part of `s` where (x - c) . n >= 0.
fn half_plane(s: &mut Seg, c: V2, n: (f64, f64)) {
    let f1 = (w(s.p.y) - w(c.y)) * n.1 + n.0 * (w(s.p.x) - w(c.x));
    let f2 = w(s.d.x) * n.0 + w(s.d.y) * n.1;
    let side;
    if EPS <= f1.abs() {
        if EPS <= (f2 + f1).abs() && (f2 + f1) * f1 <= 0.0 {
            let t = -(f1 / f2);
            if f1 <= 0.0 {
                s.p = V2::new(st(w(s.p.x) + w(s.d.x) * t), st(w(s.d.y) * t + w(s.p.y)));
                s.d = V2::new(st(w(s.d.x) * (1.0 - t)), st((1.0 - t) * w(s.d.y)));
            } else {
                s.d = V2::new(st(w(s.d.x) * t), st(t * w(s.d.y)));
            }
            return;
        }
        side = f1;
    } else {
        if f2.abs() < EPS {
            s.zero();
            return;
        }
        side = f2;
    }
    if side < 0.0 {
        s.zero();
    }
}

/// 0x100ff6c0: the pieces of `s` in each leaf below tree node `t`.
fn collect(tree: &[TreeNode], t: usize, s: &Seg, out: &mut Vec<Interval>) {
    let n = tree[t];
    let (neg, pos) = n.split(s);
    if !neg.is_null() {
        if n.neg & INTERNAL != 0 {
            collect(tree, (n.neg & !INTERNAL) as usize, &neg, out);
        } else {
            out.push(Interval { s: neg, t0: 0.0, t1: 0.0, leaf: n.neg & !INTERNAL });
        }
    }
    if !pos.is_null() {
        if n.pos & INTERNAL != 0 {
            collect(tree, (n.pos & !INTERNAL) as usize, &pos, out);
        } else {
            out.push(Interval { s: pos, t0: 0.0, t1: 0.0, leaf: n.pos & !INTERNAL });
        }
    }
}

/// 0x100ff2e0: |neg - pos| + 2 * splits for splitter `pick` over [lo, hi).
fn score(segs: &[Seg], pick: usize, lo: usize, hi: usize) -> i64 {
    let plane = TreeNode::from_seg(&segs[pick], 0);
    let (mut neg, mut pos, mut splits) = (0i64, 0i64, 0i64);
    for (i, s) in segs.iter().enumerate().take(hi).skip(lo) {
        if i == pick {
            continue;
        }
        match plane.classify(s).0 {
            0 => neg += 1,
            1 => pos += 1,
            2 | 3 => splits += 1,
            _ => {}
        }
    }
    (neg - pos).abs() + splits * 2
}

/// 0x100ffb10: build the BSP over `segs[lo..hi]`, appending split pieces
/// to `segs`.
fn build_bsp(tree: &mut Vec<TreeNode>, segs: &mut Vec<Seg>, mut lo: usize, mut hi: usize, rng: &mut Lcg) {
    while lo < hi {
        let n = hi - lo;
        let mut best = 10000i64;
        let mut pick = 0usize;
        if n < 8 {
            for c in lo..hi {
                let s = score(segs, c, lo, hi);
                if s < best {
                    best = s;
                    pick = c;
                }
            }
        } else {
            for _ in 0..4 {
                let r = (rng.next_raw() >> 8) as usize % n;
                let s = score(segs, r + lo, lo, hi);
                if s < best {
                    best = s;
                    pick = r + lo;
                }
            }
        }
        let plane = TreeNode::from_seg(&segs[pick], 0);
        let splitter = segs[pick];
        if tree.is_empty() {
            tree.push(TreeNode::from_seg(&splitter, 0));
        } else {
            insert(tree, 0, &splitter);
        }
        let size = segs.len();
        let a0 = size;
        let b0 = size + n - 1;
        segs.resize(size + 2 * n - 2, Seg::new(V2::new(0.0, 0.0), V2::new(0.0, 0.0), 0));
        let (mut a, mut b) = (a0, b0);
        for i in lo..hi {
            if i == pick {
                continue;
            }
            let (neg, pos) = plane.split(&segs[i]);
            segs[a] = neg;
            segs[b] = pos;
            if !neg.is_null() {
                a += 1;
            }
            if !pos.is_null() {
                b += 1;
            }
        }
        build_bsp(tree, segs, a0, a, rng);
        lo = b0;
        hi = b;
    }
}

/// 0x100ff810: insert a splitter into the tree from node `t`, cutting it by
/// every line on the way down.
fn insert(tree: &mut Vec<TreeNode>, t: usize, s: &Seg) {
    let (neg, pos) = tree[t].split(s);
    if !neg.is_null() {
        attach(tree, t, &neg, false);
    }
    if !pos.is_null() {
        attach(tree, t, &pos, true);
    }
}

/// 0x100ff560 / 0x100ff610.
fn attach(tree: &mut Vec<TreeNode>, t: usize, s: &Seg, pos: bool) {
    let child = if pos { tree[t].pos } else { tree[t].neg };
    if child & INTERNAL != 0 {
        insert(tree, (child & !INTERNAL) as usize, s);
        return;
    }
    let id = tree.len() as u32;
    let v = INTERNAL | id;
    if pos {
        tree[t].pos = v;
    } else {
        tree[t].neg = v;
    }
    tree.push(TreeNode::from_seg(s, t as u32));
}

/// 0x100f40a0: cut `s` by obstacle `o`'s polygon, keeping what lies
/// outside. `s` keeps the first outside piece, `rest` receives a second
/// one (or a null extent).
fn clip_outside(o: &Obstacle, oi: i32, s: &mut Seg, rest: &mut Seg) {
    let n = o.verts.len();
    let mut t_first = -1.0f32;
    let mut t_second = -1.0f32;
    let (mut max_s, mut max_e) = (0u8, 0u8);
    let cls = |v: f64| if v <= EPS { if -EPS <= v { 1 } else { 0 } } else { 2 };
    let mut i = 0;
    let finished_early;
    loop {
        if i >= n {
            finished_early = false;
            break;
        }
        let v = o.verts[i];
        let nv = o.verts[if i + 1 == n { 0 } else { i + 1 }];
        let ex = st(w(nv.x) - w(v.x));
        let ey = st(w(nv.y) - w(v.y));
        let l2 = w(ey) * w(ey) + w(ex) * w(ex);
        let (len, ux, uy) = if l2 <= TINY {
            (0.0f64, 1.0f64, 0.0f64)
        } else {
            let l = w(st(l2.sqrt()));
            (l, w(st((1.0 / l) * w(ex))), w(st(w(ey) * (1.0 / l))))
        };
        let s0 = uy * (w(s.p.x) - w(v.x)) - (w(s.p.y) - w(v.y)) * ux;
        let cs = cls(s0);
        let s1 = (w(s.d.x) * uy - w(s.d.y) * ux) + s0;
        let ce = cls(s1);
        max_s = max_s.max(cs);
        max_e = max_e.max(ce);
        let crossing = (cs == 0 && ce == 2) || (cs == 2 && ce == 0);
        if cs == 2 && ce != 0 {
            rest.zero();
            return;
        }
        if crossing {
            let (t1, t2) = intersecting_lines(v, V2::new(ex, ey), s.p, s.d);
            // A failed intersection reports (0, 0), which the range test rejects.
            if 0.0 < t1 && t1 < 1.0 && 0.0 < t2 && t2 < 1.0 {
                if t_first < 0.0 {
                    t_first = t2;
                } else if 0.0 <= t_second {
                    finished_early = true;
                    break;
                } else {
                    t_second = t2;
                }
            }
        }
        if cs == 1 {
            if ce == 1 {
                let a = w(st((w(s.p.y) - w(v.y)) * uy + (w(s.p.x) - w(v.x)) * ux));
                let b = w(st(w(s.d.x) * ux + w(s.d.y) * uy + a));
                let (lo, hi) = if b < a { (b, a) } else { (a, b) };
                if oi <= s.owner || len - EPS < EPS + lo || hi - EPS < EPS {
                    rest.zero();
                    return;
                }
                let c = (if hi - EPS <= len { 0 } else { 2 }) + (EPS + lo < 0.0) as u8;
                let at = |t: f64| V2::new(st(ux * t + w(v.x)), st(t * uy + w(v.y)));
                match c {
                    0 => {
                        s.zero();
                        rest.zero();
                    }
                    1 => {
                        *s = Seg::between(at(lo), at(0.0), s.owner);
                        rest.zero();
                    }
                    2 => {
                        *s = Seg::between(at(len), at(hi), s.owner);
                        rest.zero();
                    }
                    _ => {
                        *s = Seg::between(at(lo), at(0.0), s.owner);
                        *rest = Seg::between(at(len), at(hi), rest.owner);
                    }
                }
                return;
            }
            if ce == 2 {
                rest.zero();
                return;
            }
        } else if cs != 0 && ce != 0 {
            rest.zero();
            return;
        }
        i += 1;
    }
    let _ = finished_early;
    if max_s == 2 || max_e == 2 {
        if 0.0 < t_first {
            let (p, d) = (s.p, s.d);
            if 0.0 < t_second {
                let (lo, hi) = if t_second < t_first { (t_second, t_first) } else { (t_first, t_second) };
                // `fst`: the start is stored but the extent uses the
                // unrounded value.
                let qx = w(d.x) * w(hi) + w(p.x);
                let qy = w(d.y) * w(hi) + w(p.y);
                *rest = Seg::new(V2::new(st(qx), st(qy)), V2::new(st((w(d.x) + w(p.x)) - qx), st((w(d.y) + w(p.y)) - qy)), rest.owner);
                s.d = V2::new(st((w(d.x) * w(lo) + w(p.x)) - w(p.x)), st((w(d.y) * w(lo) + w(p.y)) - w(p.y)));
                return;
            }
            if max_s == 2 {
                s.d = V2::new(st((w(d.x) * w(t_first) + w(p.x)) - w(p.x)), st((w(d.y) * w(t_first) + w(p.y)) - w(p.y)));
            } else {
                let qx = w(d.x) * w(t_first) + w(p.x);
                let qy = w(d.y) * w(t_first) + w(p.y);
                s.p = V2::new(st(qx), st(qy));
                s.d = V2::new(st((w(d.x) + w(p.x)) - qx), st((w(d.y) + w(p.y)) - qy));
            }
        }
        rest.zero();
    } else {
        s.zero();
        rest.zero();
    }
}

/// MSVC 8 `std::sort` (introsort) on the interval start, so ties come out
/// in the engine's order.
fn msvc_sort(v: &mut [Interval]) {
    let n = v.len();
    sort_range(v, 0, n, n as i64);
}

fn lt(a: &Interval, b: &Interval) -> bool {
    a.t0 < b.t0
}

fn sort_range(v: &mut [Interval], mut first: usize, mut last: usize, mut ideal: i64) {
    while last - first > 32 && ideal > 0 {
        let (mf, ml) = unguarded_partition(v, first, last);
        ideal = ideal / 2 + (ideal / 2) / 2;
        if mf - first < last - ml {
            sort_range(v, first, mf, ideal);
            first = ml;
        } else {
            sort_range(v, ml, last, ideal);
            last = mf;
        }
    }
    let count = last - first;
    if count > 32 {
        // Heap sort fallback (depth exhausted); orders ties like
        // make_heap/sort_heap only approximately.
        v[first..last].sort_by(|a, b| a.t0.partial_cmp(&b.t0).unwrap_or(std::cmp::Ordering::Equal));
    } else if count > 1 {
        insertion_sort(v, first, last);
    }
}

fn insertion_sort(v: &mut [Interval], first: usize, last: usize) {
    for next in first + 1..last {
        let val = v[next];
        if lt(&val, &v[first]) {
            v.copy_within(first..next, first + 1);
            v[first] = val;
        } else {
            let mut k = next;
            while lt(&val, &v[k - 1]) {
                v[k] = v[k - 1];
                k -= 1;
            }
            v[k] = val;
        }
    }
}

fn med3(v: &mut [Interval], a: usize, b: usize, c: usize) {
    if lt(&v[b], &v[a]) {
        v.swap(b, a);
    }
    if lt(&v[c], &v[b]) {
        v.swap(c, b);
    }
    if lt(&v[b], &v[a]) {
        v.swap(b, a);
    }
}

fn median(v: &mut [Interval], first: usize, mid: usize, last: usize) {
    let count = last - first;
    if count > 40 {
        let step = (count + 1) / 8;
        med3(v, first, first + step, first + 2 * step);
        med3(v, mid - step, mid, mid + step);
        med3(v, last - 2 * step, last - step, last);
        med3(v, first + step, mid, last - step);
    } else {
        med3(v, first, mid, last);
    }
}

/// MSVC 8 `_Unguarded_partition`: returns the equal range.
fn unguarded_partition(v: &mut [Interval], first: usize, last: usize) -> (usize, usize) {
    let mid = first + (last - first) / 2;
    median(v, first, mid, last - 1);
    let mut pfirst = mid;
    let mut plast = pfirst + 1;
    while first < pfirst && !lt(&v[pfirst - 1], &v[pfirst]) && !lt(&v[pfirst], &v[pfirst - 1]) {
        pfirst -= 1;
    }
    while plast < last && !lt(&v[plast], &v[pfirst]) && !lt(&v[pfirst], &v[plast]) {
        plast += 1;
    }
    let mut gfirst = plast;
    let mut glast = pfirst;
    loop {
        while gfirst < last {
            if lt(&v[pfirst], &v[gfirst]) {
            } else if lt(&v[gfirst], &v[pfirst]) {
                break;
            } else {
                v.swap(plast, gfirst);
                plast += 1;
            }
            gfirst += 1;
        }
        while first < glast {
            if lt(&v[glast - 1], &v[pfirst]) {
            } else if lt(&v[pfirst], &v[glast - 1]) {
                break;
            } else {
                pfirst -= 1;
                v.swap(pfirst, glast - 1);
            }
            glast -= 1;
        }
        if glast == first && gfirst == last {
            return (pfirst, plast);
        }
        if glast == first {
            if plast != gfirst {
                v.swap(pfirst, plast);
            }
            plast += 1;
            v.swap(pfirst, gfirst);
            pfirst += 1;
            gfirst += 1;
        } else if gfirst == last {
            glast -= 1;
            pfirst -= 1;
            if glast != pfirst {
                v.swap(glast, pfirst);
            }
            plast -= 1;
            v.swap(pfirst, plast);
        } else {
            glast -= 1;
            v.swap(gfirst, glast);
            gfirst += 1;
        }
    }
}
