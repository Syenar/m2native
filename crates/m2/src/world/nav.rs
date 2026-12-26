//! Navigation: the path network of a map and the units' path handles.
//!
//! The network is m2-sim's `pnet::Network` (the scene's pather blocks,
//! 10 m grid over the map's world clipper) with the obstacle polygons of the
//! placed entities inserted the way scene.dll inserts them, built with the
//! BSP of `pnet::Network::build`. Paths come from `pquery` (A* over portals,
//! gates relaxed and shortcut), become curves with `curve::CurveBuilder` and
//! are followed with `curve::follow_step`, as `Game::AI::FootMover` does.
//!
//! After them come the terrain regions (water and steep slopes from the
//! land quadtree, scene.dll 0x100faca0; m2_sim::terrain), as owned boxes.
//! Not traced: their update when a building changes the land (0x100fa1c0).
//! One network (the DEFAULT profile, radius 0.8) serves every unit.

use std::collections::BTreeMap;

use m2_sim::cost::{CostGrid, CostTables};
use m2_sim::curve::{self, Controller, CurveBuilder, Seg, Traj};
use m2_sim::loco::{FootMover, V2};
use m2_sim::num::Lcg;
use m2_sim::pnet::{Block, Network, Shape};
use m2_sim::pquery::Query;

use m2_game::tasks::movement::bits;

/// `g_pnetGridSize`.
pub const GRID: f32 = 10.0;
/// The DEFAULT pass-ability profile (`set/pp_profiles.set`, network "medium").
pub const PROFILE_RADIUS: f32 = 0.8;
/// The networks of `set/pp_profiles.set` in name order, with their radius.
const NETWORKS: [(&str, f32); 7] = [
    ("dont_delete_modify", 1.0),
    ("medium", PROFILE_RADIUS),
    ("medium_0_5", 0.5),
    ("medium_1", 1.0),
    ("medium_1_5", 1.5),
    ("medium_destroyer_1", 1.0),
    ("medium_destroyer_1_5", 1.5),
];
/// Cost of an impassable obstacle for the profile (`-1` in pp_profiles, as stored).
pub const BLOCKED: f32 = 100000.0;
/// Per-slot costs of a building obstacle (one network, impassable).
const COSTS: [f32; 8] = [BLOCKED, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// The tasks' cost limit (recorded `maxCost`, 100000): a search never
/// crosses an obstacle.
pub const MAX_COST: f32 = 100000.0;

/// The map's network and the terrain it needs.
pub struct Nav {
    pub net: Option<Network>,
    /// Pather clipper: min x, min y, max x, max y.
    pub rect: [f32; 4],
    pub obstacles: usize,
    /// The network changed since the map load (buildings raised or
    /// destroyed): a save stores it whole, as it can no longer be rebuilt
    /// from the map alone.
    pub edited: bool,
    /// The other networks of pp_profiles.set (NETWORKS order without
    /// "medium"): no path is searched in them, but they take every
    /// obstacle and landscape change "medium" takes and rebuild their
    /// blocks from the synced generator as the game's do.
    pub shadow: Vec<Shadow>,
    /// The entity areas the passage cost meets (`xSpatial` zones), as the
    /// outlines the obstacles were inflated from, by "medium" obstacle.
    pub areas: BTreeMap<u32, Vec<V2>>,
}

/// A network kept for its rebuild draws, with the index each "medium"
/// obstacle has in it. It holds obstacles and block edges only: a
/// block's BSP draws depend on its segments alone, so no tree, node or
/// portal is made or saved.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Shadow {
    pub net: Network,
    pub links: std::collections::BTreeMap<u32, u32>,
}

/// An obstacle outline in world space, counter-clockwise.
#[derive(Clone)]
pub struct Outline {
    /// Zone name in the model (`obstacle_l0_`), for the instance's `areadisable`.
    pub name: String,
    pub radius: f32,
    pub verts: Vec<V2>,
}

impl Outline {
    /// The `ePolygon2` vertex records: position and the edge's outward normal.
    fn shape(&self) -> Option<Shape> {
        let n = self.verts.len();
        if n < 3 {
            return None;
        }
        let mut verts = Vec::with_capacity(n);
        for i in 0..n {
            let (p, q) = (self.verts[i], self.verts[(i + 1) % n]);
            let (dx, dy) = (q.x - p.x, q.y - p.y);
            let l = (dx * dx + dy * dy).sqrt();
            if l <= 1e-6 {
                return None;
            }
            verts.push((p, V2::new(dy / l, -dx / l)));
        }
        Some(Shape::Polygon { radius: self.radius, verts })
    }

    /// The shape with the vertices counter-clockwise.
    /// The vertices counter-clockwise.
    pub fn ccw_verts(&self) -> Vec<V2> {
        let mut v = self.verts.clone();
        if self.area2() < 0.0 {
            v.reverse();
        }
        v
    }

    fn ccw_shape(&self) -> Option<Shape> {
        let mut o = Outline { name: String::new(), radius: self.radius, verts: self.verts.clone() };
        if o.area2() < 0.0 {
            o.verts.reverse();
        }
        o.shape()
    }

    /// The upgrade level a zone belongs to (`obstacle_l1_1` -> 1), if named.
    pub fn level(&self) -> Option<i64> {
        let n = self.name.to_ascii_lowercase();
        let at = n.find("_l")?;
        let digits: String = n[at + 2..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    }

    /// Area sign (> 0 counter-clockwise).
    pub fn area2(&self) -> f32 {
        let n = self.verts.len();
        (0..n).map(|i| {
            let (a, b) = (self.verts[i], self.verts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum()
    }
}

impl Nav {
    /// Build over the world clipper `world` with these obstacles. Also
    /// returns each outline's obstacle index (None when it gave none).
    ///
    /// The game builds one network per network name of `set/pp_profiles.set`,
    /// in sorted order (event 0x3305, missions.md §8.2: 7 BSP builds from the
    /// synced generator at level load, radius in the recorded inputs 1.0,
    /// 0.8, 0.5, 1.0, 1.5, 1.0, 1.5 [R m2oracle-pnet]). The port searches
    /// paths in "medium" only; the others are kept as [`Shadow`]s for
    /// their rebuild draws in play [I: the destroyers' destructable cost 1
    /// is taken as impassable, as the outlines carry no class].
    pub fn build(world: [f32; 4], pather: [f32; 4], outlines: &[Outline], terrain: Option<&m2_sim::terrain::Field>, rng: &mut Lcg) -> (Nav, Vec<Option<u32>>) {
        // The obstacles take no draws, so the seven networks get theirs at
        // once; the builds then draw in name order as the game's do.
        let mut nets: Vec<_> = std::thread::scope(|sc| {
            let hs: Vec<_> = NETWORKS.iter().map(|&(_, r)| sc.spawn(move || Self::network(world, r, outlines, terrain))).collect();
            hs.into_iter().map(|h| h.join().expect("network obstacles")).collect()
        });
        let mut kept = None;
        let mut others = Vec::new();
        for ((name, _), (mut net, n, idx)) in NETWORKS.iter().zip(nets.drain(..)) {
            if *name == "medium" {
                net.build(rng);
                kept = Some((net, n, idx));
            } else {
                net.build_draws(rng);
                others.push((net, idx));
            }
        }
        let (net, n, idx) = kept.expect("medium network");
        let shadow = others
            .into_iter()
            .map(|(s, sidx)| Shadow { net: s, links: idx.iter().zip(&sidx).filter_map(|(a, b)| Some(((*a)?, (*b)?))).collect() })
            .collect();
        let areas = idx.iter().zip(outlines).filter_map(|(i, o)| Some(((*i)?, o.ccw_shape().map(|_| o.ccw_verts())?))).collect();
        (Nav { net: Some(net), rect: pather, obstacles: n, edited: false, shadow, areas }, idx)
    }

    /// One network with its obstacles, not built yet.
    fn network(world: [f32; 4], radius: f32, outlines: &[Outline], terrain: Option<&m2_sim::terrain::Field>) -> (Network, usize, Vec<Option<u32>>) {
        let nx = ((world[2] - world[0]) / GRID).ceil().max(1.0) as usize;
        let ny = ((world[3] - world[1]) / GRID).ceil().max(1.0) as usize;
        let mut net = Network {
            size: GRID,
            origin: V2::new(world[0], world[1]),
            nx,
            ny,
            slots: 1,
            obstacles: Vec::new(),
            blocks: vec![Block::default(); nx * ny],
            nodes: Vec::new(),
            portals: Vec::new(),
            margin: radius,
            inflate: radius + 0.005,
            obstacle_free: Vec::new(),
            node_free: Vec::new(),
            portal_free: Vec::new(),
            pending: Vec::new(),
        };
        let mut n = 0;
        let mut idx = Vec::with_capacity(outlines.len());
        for o in outlines {
            let i = o.ccw_shape().and_then(|s| net.insert_shape(&s, &COSTS, false)).map(|i| i as u32);
            n += i.is_some() as usize;
            idx.push(i);
        }
        if let Some(f) = terrain {
            n += f.insert_regions(&mut net, &[default_profile()]);
        }
        (net, n, idx)
    }

    /// `xNetwork::InsertObstacle` (scene.dll 0x100fab60) for an entity
    /// placed during play: each outline becomes an obstacle and its blocks
    /// are queued for a rebuild at the next [`Nav::apply`]. Returns the
    /// obstacle indices.
    ///
    /// `actor`: the owner is an actor (`eEntity` +0xb7 bit 0); 0x100f9fa0
    /// then sets obstacle flag bit 1, the "unit" bit: in a rebuild such an
    /// obstacle does not clip other edges (0x100f8bc0) and the nodes it
    /// alone blocks get `bit30` (0x100f5820).
    pub fn insert(&mut self, outlines: &[Outline], actor: bool) -> Vec<u32> {
        let Some(net) = &mut self.net else { return Vec::new() };
        let mut out = Vec::new();
        // 0x100fab60 inserts into every network in turn [O].
        for o in outlines {
            let Some(shape) = o.ccw_shape() else { continue };
            let mine = net.insert_obstacle(&shape, &COSTS, false);
            for sh in &mut self.shadow {
                if let Some(j) = sh.net.insert_obstacle(&shape, &COSTS, false) {
                    if actor {
                        sh.net.obstacles[j].flags |= 2;
                    }
                    if let Some(i) = mine {
                        sh.links.insert(i as u32, j as u32);
                    }
                }
            }
            if let Some(i) = mine {
                if actor {
                    net.obstacles[i].flags |= 2;
                }
                self.areas.insert(i as u32, o.ccw_verts());
                out.push(i as u32);
                self.obstacles += 1;
                self.edited = true;
            }
        }
        out
    }

    /// `xNetwork::RemoveObstacle` (0x100f7f80 -> 0x100f7c80): the obstacles
    /// stop blocking at once and their blocks are queued for a rebuild.
    pub fn remove(&mut self, obstacles: &[u32]) {
        let Some(net) = &mut self.net else { return };
        for &i in obstacles {
            if (i as usize) < net.obstacles.len() && !net.obstacles[i as usize].verts.is_empty() {
                net.remove_obstacle(i as usize);
                self.areas.remove(&i);
                self.obstacles -= 1;
                self.edited = true;
                for sh in &mut self.shadow {
                    if let Some(j) = sh.links.remove(&i) {
                        if (j as usize) < sh.net.obstacles.len() && !sh.net.obstacles[j as usize].verts.is_empty() {
                            sh.net.remove_obstacle(j as usize);
                        }
                    }
                }
            }
        }
    }

    /// Rebuild the queued blocks (0x100faa90, which the game runs at the
    /// start of the next path query) with the synced randomizer.
    pub fn apply(&mut self, rng: &mut Lcg) {
        // In name order, "medium" second [I: the game rebuilds each at
        // its own next query].
        let n = self.shadow.len().min(1);
        let (first, rest) = self.shadow.split_at_mut(n);
        for sh in first {
            sh.net.apply_pending_draws(rng);
        }
        if let Some(net) = &mut self.net {
            net.apply_pending(rng);
        }
        for sh in rest {
            sh.net.apply_pending_draws(rng);
        }
    }

    /// No network (straight paths only).
    #[cfg(test)]
    pub fn none(pather: [f32; 4]) -> Nav {
        Nav { net: None, rect: pather, obstacles: 0, edited: false, shadow: Vec::new(), areas: BTreeMap::new() }
    }

    /// Inside an entity obstacle. The terrain regions (owned boxes) are
    /// left to [`super::World::blocked`], which reads the sample under the
    /// point instead of the block's hundreds of boxes.
    pub fn blocked(&self, p: V2) -> bool {
        let Some(net) = &self.net else { return false };
        let bx = ((p.x - net.origin.x) / net.size).floor() as i64;
        let by = ((p.y - net.origin.y) / net.size).floor() as i64;
        if bx < 0 || by < 0 || bx >= net.nx as i64 || by >= net.ny as i64 {
            return true;
        }
        let b = &net.blocks[net.nx * by as usize + bx as usize];
        b.obstacles.iter().any(|&o| {
            let ob = &net.obstacles[o];
            ob.flags & 8 == 0 && !ob.disabled() && ob.costs.first().is_some_and(|&c| c >= BLOCKED) && ob.contains(p)
        })
    }

    /// Waypoints from `from` to `to` (both included), or None when no path.
    pub fn path(&self, from: V2, to: V2, radius: f32) -> Option<Vec<V2>> {
        let Some(net) = &self.net else { return Some(vec![from, to]) };
        // Recorded walk queries are all partial with the 100000 limit: the
        // unit walks as close as it can get.
        let q = Query { from, to, rect: self.rect, slot: 0, radius, partial: true, smooth: true, max_cost: MAX_COST };
        let out = net.get_path(&q);
        let gates = out.gates?;
        let mut pts: Vec<V2> = gates
            .iter()
            .rev()
            .map(|g| V2::new((g.t as f64 * g.d.x as f64 + g.p.x as f64) as f32, (g.p.y as f64 + g.d.y as f64 * g.t as f64) as f32))
            .collect();
        pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4);
        if pts.len() < 2 {
            pts = vec![out.from, out.to];
        }
        Some(pts)
    }
}

/// `FindPath` (0x4bc0c0) for a walk that starts on a blocked spot, with
/// repathCount 0 (every port walk is fresh): the escape search 0x4bb910
/// with `(0, m2PathStruckCount 5)`, then `(5, 5)` when that gave no path
/// [O]. A unit standing inside a building's footprint (pushed there, or
/// spawned at a door that a later building covered) would otherwise never
/// find a path: the network locates its start in a node priced blocked.
/// The game's repaths after a blocked step (n = repathCount > 0, which
/// also widens the arrive radius) are not modelled.
fn escape_path(nav: &Nav, pos: V2, dest: V2, radius: f32, rng: &mut Lcg) -> Option<Vec<V2>> {
    for k in [0, 5] {
        let from = escape_point(nav, pos, radius, k, 5, rng);
        let tail = nav.path(from.unwrap_or(pos), dest, radius);
        if let Some(mut pts) = tail {
            // 0x4bb910: the straight leg out, then the normal search from
            // its end, attached.
            if from.is_some() {
                pts.insert(0, pos);
            }
            return Some(pts);
        }
    }
    None
}

/// 0x4bae00: up to `tries` points around `pos`, two synced draws each:
/// distance `((x>>8)*2^-25 + 0.5) * 1.7^k * radius`, angle
/// `(x>>8)*2pi/2^24`; the first one not blocked [O].
fn escape_point(nav: &Nav, pos: V2, radius: f32, k: u32, tries: u32, rng: &mut Lcg) -> Option<V2> {
    // 1.7^k by squaring, in f32.
    let (mut base, mut pow, mut e) = (1.7f32, 1.0f32, k);
    loop {
        if e & 1 != 0 {
            pow *= base;
        }
        e >>= 1;
        if e == 0 {
            break;
        }
        base *= base;
    }
    for _ in 0..tries {
        let d = ((rng.next_raw() >> 8) as f32 * 2.980_232_2e-8 + 0.5) * pow * radius;
        let a = (rng.next_raw() >> 8) as f32 * 3.745_070_4e-7;
        let a = a as f64;
        let p = V2::new(pos.x + (a.cos() as f32) * d, d * (a.sin() as f32) + pos.y);
        if !nav.blocked(p) {
            return Some(p);
        }
    }
    None
}

/// One move request of a unit (`PathHandle`, docs/simulation.md §2.4).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Move {
    pub handle: u32,
    /// [`bits`]: found, not found, moving, done, failed.
    pub status: u32,
    /// Stop this far from the destination (−1: at it).
    pub stop_dist: f32,
    pub segs: Vec<Seg>,
    pub ctl: Option<Controller>,
    /// Phase 0 (the motionless arming quant) has passed.
    pub armed: bool,
    /// A pure rotation towards this point.
    pub face: Option<V2>,
}

/// The unit's movement state: its FootMover and its current path handle.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Motion {
    pub foot: FootMover,
    pub radius: f32,
    pub next: u32,
    pub cur: Option<Move>,
    /// Avoidance offset carried between quants.
    pub offset: V2,
    /// Moved this quant (animation and avoidance).
    pub moving: bool,
}

impl Motion {
    pub fn new(foot: FootMover) -> Motion {
        Motion { foot, radius: PROFILE_RADIUS, next: 1, cur: None, offset: V2::new(0.0, 0.0), moving: false }
    }

    fn handle(&mut self) -> u32 {
        let h = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        h
    }

    /// FindPath + BuildLocomotion: a curve from `pos` (facing `fwd`) to `dest`.
    pub fn walk(&mut self, nav: &Nav, pos: V2, fwd: V2, dest: V2, stop_dist: f32, dest_ok: bool, mut pass: Option<&mut Passage<'_>>) -> u32 {
        let handle = self.handle();
        // The new curve starts where the unit stands, avoidance offset
        // included, so the offset starts again from zero ([I]: not traced).
        self.offset = V2::new(0.0, 0.0);
        let mut m = Move { handle, status: 0, stop_dist, segs: Vec::new(), ctl: None, armed: false, face: None };
        let pts = if !dest_ok {
            None
        } else if let Some(p) = pass.as_deref_mut().filter(|_| nav.blocked(pos)) {
            escape_path(nav, pos, dest, self.radius, p.rng)
        } else {
            nav.path(pos, dest, self.radius)
        };
        match pts {
            None => m.status = bits::NOT_FOUND | bits::FAILED,
            Some(mut pts) => {
                pts[0] = pos;
                let len: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                if len <= 0.1 {
                    m.status = bits::FOUND | bits::DONE;
                } else {
                    let mut b = CurveBuilder::new(pts.clone(), self.foot.r_min, self.foot.r);
                    // useDir: the unit's facing is within 90° of the first leg.
                    let leg = V2::new(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
                    if leg.x * fwd.x + leg.y * fwd.y > 0.0 {
                        b.start_dir = Some(fwd);
                    }
                    b.build_rotors();
                    b.clean_rotors();
                    // 0x4bc330 then checks the curve's passability.
                    if let Some(p) = pass {
                        b.check_passability(|t| p.blocked(nav, t));
                    }
                    let mut segs = curve::create(&b);
                    curve::build(&mut segs);
                    let ctl = Controller::new(&segs);
                    if ctl.total <= 0.1 || !ctl.total.is_finite() {
                        m.status = bits::FOUND | bits::DONE;
                    } else {
                        m.status = bits::FOUND;
                        m.segs = segs;
                        m.ctl = Some(ctl);
                    }
                }
            }
        }
        self.cur = Some(m);
        handle
    }

    pub fn rotate(&mut self, point: V2) -> u32 {
        let handle = self.handle();
        self.cur = Some(Move { handle, status: bits::FOUND, stop_dist: -1.0, segs: Vec::new(), ctl: None, armed: false, face: Some(point) });
        handle
    }

    pub fn status(&self, h: u32) -> u32 {
        match &self.cur {
            Some(m) if m.handle == h => m.status,
            _ => bits::FAILED,
        }
    }

    pub fn stop(&mut self, h: u32) {
        if self.cur.as_ref().is_some_and(|m| m.handle == h) {
            self.cur = None;
        }
    }

    /// One quant of `MoveStep`: arm, turn on the spot towards the path, or
    /// follow it. Returns the new position and facing.
    pub fn step(&mut self, pos: V2, fwd: V2, delta: f32, normal: (f32, f32)) -> (V2, V2) {
        self.moving = false;
        let Some(m) = self.cur.as_mut() else { return (pos, fwd) };
        if m.status & (bits::DONE | bits::FAILED | bits::NOT_FOUND) != 0 {
            return (pos, fwd);
        }
        let turn = self.foot.turn_step(delta);
        if let Some(face) = m.face {
            let want = V2::new(face.x - pos.x, face.y - pos.y);
            let err = curve::heading_change(fwd, want) as f32;
            if want.x == 0.0 && want.y == 0.0 || err.abs() <= 1f32.to_radians() {
                m.status = (m.status & !bits::MOVING) | bits::DONE;
                return (pos, fwd);
            }
            m.status |= bits::MOVING;
            return (pos, rotate(fwd, err.clamp(-turn, turn)));
        }
        let Some(ctl) = m.ctl.as_mut() else {
            m.status |= bits::DONE;
            return (pos, fwd);
        };
        if !m.armed {
            m.armed = true;
            m.status |= bits::MOVING;
            return (pos, fwd);
        }
        let tan = ctl.tangent(&m.segs);
        let err = curve::heading_change(fwd, tan) as f32;
        if ctl.seg == 0 && ctl.t == 0.0 && err.abs() > turn {
            return (pos, rotate(fwd, err.clamp(-turn, turn)));
        }
        let side = V2::new(-fwd.y, fwd.x);
        let s = curve::follow_step(ctl, &m.segs, self.foot.cur_speed, delta, normal, fwd, side, self.offset);
        self.moving = true;
        let arrived = m.stop_dist > 0.0 && ctl.to_end() <= m.stop_dist;
        if ctl.is_end(&m.segs) || arrived {
            m.status = (m.status & !bits::MOVING) | bits::DONE;
        }
        (s.pos, s.fwd)
    }
}

pub fn dist(a: V2, b: V2) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

pub fn rotate(v: V2, a: f32) -> V2 {
    let (s, c) = a.sin_cos();
    let r = V2::new(c * v.x - s * v.y, s * v.x + c * v.y);
    let l = (r.x * r.x + r.y * r.y).sqrt().max(1e-9);
    V2::new(r.x / l, r.y / l)
}

/// The pass-ability type (EnumPP) of each `MAP0` id; ids the map does
/// not name are 0.
pub fn pp_table(hm: &m2_terrain::Heightmap) -> [u8; 256] {
    let mut pp = [0u8; 256];
    for (id, name) in &hm.passability {
        pp[*id as usize] = m2_sim::terrain::pp_of(name);
    }
    pp
}

/// The height `eHeightmap::Include` (0x100b5e70) writes for a source
/// sample of `h` cm: `Altitude` (0x100b3e50) at the sample's own node is
/// h x 0.01f (0x101221ac), and Include stores ftol(A x 100.0f)
/// (`_ftol` 0x1010ebc0 truncates), in x87 extended precision [O, REA
/// assembly and decompile]. 0.01f is below 0.01, so every height but 0
/// comes out 1 cm nearer zero. The neighbours' share is 0: the sample's
/// position (cell x i - offset in float, + offset, / cell) lands on the
/// node exactly [I: modelled with the float roundings, same result].
/// [R av2-35312: single_03's differing terrain samples 72 -> 56; with f32
/// products instead 69.]
pub fn include_height(h: i16) -> i16 {
    ((h as f64 * 0.01f32 as f64) * 100.0f64) as i16
}

/// The zero cell UpdateHeightmap fills with (0x101b15bc): height 0, type
/// bits 0x11, of which the field keeps type 1 [R inc-45176: every cell's
/// value before Include; obs-29344: the last row and column].
pub const FILL_TYPE: u16 = 1;

/// The height `eHeightmap::BuildLODData` (0x100b52f0) rewrites over its
/// box: f32(h x 0.01f), kept at or above the map's lowest altitude (+0x2c,
/// never above a map height [I]), times 100.0f, truncated (FPU control
/// word 0x27F, 53-bit) [O, REA assembly 0x100b53e7..0x100b5410; R
/// inc-45176]. The grid load (0x100b6810) and every Include end with it,
/// and `eLand::HandleEvent` (0x100a4510) runs it over the whole working
/// map on event 0x331d once the level's buildings are in, without new
/// normals: on single_01 the source is L(file) and the working map
/// L(L(I(L(file)))) on 480,028 of 482,804 samples [R obs-29344].
pub fn lod_height(h: i16) -> i16 {
    (((h as f64 * 0.01f32 as f64) as f32) as f64 * 100.0f64) as i16
}

/// A source sample after Include and its BuildLODData (one pass of each):
/// the source grid itself is the map's heights after the load's
/// BuildLODData.
pub fn included_height(raw: i16) -> i16 {
    lod_height(include_height(lod_height(raw)))
}

/// The heightfield the network reads (eHeightmap's grid, 0x100b6810):
/// each sample's pass-ability type from its `MAP0` name (EnumPP; ids the
/// map does not name are 0), then the slope levels (BuildNormals over the
/// whole grid, as the load does).
pub fn field(hm: &m2_terrain::Heightmap) -> m2_sim::terrain::Field {
    let pp = pp_table(hm);
    let cells = hm.cells.iter().map(|c| m2_sim::pather::Cell { height_cm: included_height(c.height), bits: (pp[c.pass as usize] & 0xf) as u16 }).collect();
    let mut f = m2_sim::terrain::Field { w: hm.width as usize, h: hm.height as usize, cell: hm.spacing(), off: hm.params, cells };
    // eLand::UpdateHeightmap (0x100a4560) fills the working map with the
    // zero cell (0x101b15bc) and copies the loaded one in through
    // eHeightmap::Include (0x100b5e70), which takes only samples whose
    // source index is below width - 1 / height - 1: the last column and
    // row stay as the fill: height 0, type 1. On the first row the source row
    // is exactly 0, and the snap meant for it (-0.5 < row <= 0) sets the
    // column to 0 instead (0x100b6574 [O, REA decompile]): the heights
    // come from `Altitude` at the sample, but every first-row sample takes
    // the pass-ability type of sample (0, 0) (single_03: undef along the
    // south edge where the map has fly_over [R av2-35312]).
    let corner = f.cells[0].bits & 0xf;
    for x in 0..f.w {
        f.cells[x].bits = (f.cells[x].bits & !0xf) | corner;
    }
    for y in 0..f.h {
        for x in 0..f.w {
            if x + 1 == f.w || y + 1 == f.h {
                f.cells[y * f.w + x] = m2_sim::pather::Cell { height_cm: 0, bits: FILL_TYPE };
            }
        }
    }
    let (w, h) = (f.w as i64, f.h as i64);
    f.build_normals((0, 0), (w, h));
    f
}

/// The DEFAULT profile's terrain and slope costs (`set/pp_profiles.set`:
/// ground 0, shallow_water 1.5, water / deep_water / fly_over -1, other
/// types -1; slope 0° 0, 25° 0, 30° 2, 31° -1), by pass-ability type.
/// What `xPather::PassageCost` over a trajectory (scene 0x100ef890) reads:
/// the cost walk's grid and the walker's tables, and the synced generator
/// it draws a step length from per sample.
pub struct Passage<'a> {
    pub grid: &'a CostGrid,
    pub tabs: CostTables,
    pub rng: &'a mut Lcg,
}

/// 0x101aed40: the passage walk's mean step (m).
pub const PASSAGE_STEP: f32 = 0.5;

impl Passage<'_> {
    /// The walker's tables (eProfile +0xa0 by the cell's class, +0x60 by its
    /// slope level).
    pub fn tables(p: &m2_sim::pather::Profile) -> CostTables {
        CostTables { a: p.terrain, b: p.slope }
    }

    /// The whole trajectory's cost reaches 100000.
    pub fn blocked(&mut self, nav: &Nav, t: &Traj) -> bool {
        let (cost, _) = m2_sim::cost::passage(self.grid, &self.tabs, t, 0.0, 1.0, PASSAGE_STEP, self.rng, |a, b| if nav.meets_area(a, b) { m2_sim::cost::BLOCKED as f64 } else { 0.0 });
        cost >= m2_sim::cost::BLOCKED
    }
}

impl Nav {
    /// A step from `a` to `b` meets an entity area (`xSpatial::eArea::
    /// Intersect` of the step's segment, scene 0x100eec10). Every area's
    /// class costs 100000 in the walkers' profiles (pp_profiles.set prices
    /// only "nothing"), so meeting one blocks. [I: the areas are the
    /// outlines the obstacles came from, rounded corners left out; units'
    /// areas are not kept, and the walker is never in the handle in the
    /// shipped game (docs/simulation.md), so no area is skipped as its own.]
    pub fn meets_area(&self, a: V2, b: V2) -> bool {
        let Some(net) = &self.net else { return false };
        let (lo, hi) = (V2::new(a.x.min(b.x), a.y.min(b.y)), V2::new(a.x.max(b.x), a.y.max(b.y)));
        let cell = |v: f32, o: f32, n: usize| (((v - o) / net.size).floor() as i64).clamp(0, n as i64 - 1) as usize;
        let (x0, x1) = (cell(lo.x, net.origin.x, net.nx), cell(hi.x, net.origin.x, net.nx));
        let (y0, y1) = (cell(lo.y, net.origin.y, net.ny), cell(hi.y, net.origin.y, net.ny));
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &o in &net.blocks[y * net.nx + x].obstacles {
                    if let Some(poly) = self.areas.get(&(o as u32)) {
                        if segment_meets_polygon(a, b, poly) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

/// A segment touches a counter-clockwise polygon: an end inside, or an
/// edge crossed.
fn segment_meets_polygon(a: V2, b: V2, poly: &[V2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let cross = |o: V2, p: V2, q: V2| (p.x - o.x) as f64 * (q.y - o.y) as f64 - (p.y - o.y) as f64 * (q.x - o.x) as f64;
    let inside = |p: V2| (0..n).all(|i| cross(poly[i], poly[(i + 1) % n], p) >= 0.0);
    if inside(a) || inside(b) {
        return true;
    }
    (0..n).any(|i| {
        let (c, d) = (poly[i], poly[(i + 1) % n]);
        let (d1, d2) = (cross(a, b, c), cross(a, b, d));
        let (d3, d4) = (cross(c, d, a), cross(c, d, b));
        (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
    })
}

pub fn default_profile() -> m2_sim::pather::Profile {
    static P: std::sync::OnceLock<m2_sim::pather::Profile> = std::sync::OnceLock::new();
    P.get_or_init(make_default_profile).clone()
}

fn make_default_profile() -> m2_sim::pather::Profile {
    let mut p = m2_sim::pather::Profile { name: "DEFAULT".into(), radius: PROFILE_RADIUS, priority: 1, slot: 0, ..Default::default() };
    p.terrain[m2_sim::terrain::pp_of("ground") as usize] = 0.0;
    p.terrain[m2_sim::terrain::pp_of("shallow_water") as usize] = 1.5;
    // A type the profile does not list (undef) costs nothing: the game's
    // zero samples on the last row and column and the undef first row of
    // single_03 are passable where they are flat [R av2-35312].
    p.terrain[m2_sim::terrain::pp_of("undef") as usize] = 0.0;
    p.slope = m2_sim::pather::sample_slope_curve(&[(0.0, 0.0), (25.0, 0.0), (30.0, 2.0), (31.0, -1.0)]);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(cx: f32, cy: f32, h: f32) -> Outline {
        Outline { name: String::new(), radius: 0.0, verts: vec![V2::new(cx - h, cy - h), V2::new(cx + h, cy - h), V2::new(cx + h, cy + h), V2::new(cx - h, cy + h)] }
    }

    /// The terrain regions of single_01 against the ones the game put into
    /// its "medium_1" network (record_pnet.js fixture of m2-sim: the 5520
    /// owned boxes after the 250 entity obstacles), bit for bit.
    #[test]
    fn terrain_regions_match_recorded_game() {
        use std::io::Read;
        let Some(vfs) = m2_game::install::vfs() else { return };
        let hm = m2_terrain::parse_heightmap(&vfs.read("map/single_missions/single_01/.heightmap").unwrap()).unwrap();
        let mut s = String::new();
        flate2::read::GzDecoder::new(&include_bytes!("../../../m2-sim/tests/oracle_pnet.json.gz")[..]).read_to_string(&mut s).unwrap();
        let inp: serde_json::Value = serde_json::from_str(s.lines().next().unwrap()).unwrap();
        let f32b = |v: &serde_json::Value| f32::from_bits(v.as_u64().unwrap() as u32);
        let (nx, ny) = (inp["nx"].as_u64().unwrap() as usize, inp["ny"].as_u64().unwrap() as usize);
        let mut net = Network {
            size: f32b(&inp["S"]),
            origin: V2::new(f32b(&inp["origin"][0]), f32b(&inp["origin"][1])),
            nx,
            ny,
            slots: 1,
            obstacles: Vec::new(),
            blocks: vec![Block::default(); nx * ny],
            nodes: Vec::new(),
            portals: Vec::new(),
            margin: f32b(&inp["r"][0]),
            inflate: f32b(&inp["r"][1]),
            obstacle_free: Vec::new(),
            node_free: Vec::new(),
            portal_free: Vec::new(),
            pending: Vec::new(),
        };
        // The world's heightfield: the map's, flattened under its buildings.
        let _ = &hm;
        let field = crate::world::World::load(std::sync::Arc::new(m2_game::install::vfs().unwrap()), "map/single_missions/single_01", 0.0, 1).unwrap().terrain;
        let n = field.insert_regions(&mut net, &[default_profile()]);
        let want: Vec<&serde_json::Value> = inp["obstacles"].as_array().unwrap().iter().filter(|o| o["flags"] == 9).collect();
        let bits = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect::<Vec<u32>>();
        // The recorded regions by their sample rectangle, and each sample's
        // cost (1 where no region lies).
        let cell = |v: f32, off: f32| ((v + off) / field.cell).round() as i64;
        let mut by_rect = std::collections::HashMap::new();
        let mut game = vec![1.0f32; field.w * field.h];
        for o in &want {
            let v: Vec<f32> = bits(&o["verts"]).into_iter().map(f32::from_bits).collect();
            let r = [cell(v[0], field.off[0]), cell(v[1], field.off[1]), cell(v[4], field.off[0]), cell(v[5], field.off[1])];
            for y in r[1]..r[3] {
                for x in r[0]..r[2] {
                    game[y as usize * field.w + x as usize] = f32::from_bits(bits(&o["costs"])[0]);
                }
            }
            by_rect.insert(r, (bits(&o["verts"]), bits(&o["bbox"]), bits(&o["costs"])));
        }
        let mut ours = vec![1.0f32; field.w * field.h];
        let (mut same, mut bad) = (0, 0);
        for ((r, c), o) in field.regions(field.root(), &[default_profile()]).iter().zip(&net.obstacles) {
            for y in r[1]..r[3] {
                for x in r[0]..r[2] {
                    ours[y as usize * field.w + x as usize] = c[0];
                }
            }
            if let Some((v, b, k)) = by_rect.get(r) {
                let verts: Vec<u32> = o.verts.iter().flat_map(|v| [v.x.to_bits(), v.y.to_bits()]).collect();
                if verts != *v || o.bbox.map(f32::to_bits).to_vec() != *b {
                    bad += 1;
                }
                if o.costs.iter().map(|c| c.to_bits()).collect::<Vec<_>>() != *k {
                    eprintln!("region {r:?}: cost {:?}, game {}", o.costs, f32::from_bits(k[0]));
                }
                same += 1;
            }
        }
        let differ = ours.iter().zip(&game).filter(|(a, b)| a != b).count();
        eprintln!("terrain regions: {n} (game {}), {same} with the game's rectangle, {differ} samples of {} cost otherwise", want.len(), ours.len());
        // Every region is bit for bit the game's box with the game's cost:
        // the heights through Include and both BuildLODData passes
        // (nav::lod_height), the map's buildground dummies flattening the
        // ground to the working map's altitude, drawn into the source as
        // written (build::dummy_z, LandMesh::drawn), and the boxes' upper
        // column and row taking a LOD pass per UpdateHeightmap.
        assert_eq!(bad, 0, "boxes that differ");
        assert!(same == want.len() && differ == 0, "{same} {differ}");

    }

    #[test]
    fn paths_go_around_an_obstacle() {
        let mut rng = Lcg::new(1);
        let (nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[square(50.0, 50.0, 10.0)], None, &mut rng);
        assert_eq!(nav.obstacles, 1);
        assert!(nav.blocked(V2::new(50.0, 50.0)));
        assert!(!nav.blocked(V2::new(20.0, 20.0)));
        let p = nav.path(V2::new(30.0, 50.0), V2::new(70.0, 50.0), PROFILE_RADIUS).expect("a path");
        assert!(p.len() >= 3, "{p:?}");
        for w in &p {
            assert!(!nav.blocked(*w), "{w:?} inside");
        }
    }

    /// A wall across the map, from (cx, 0) to (cx, 100), with a gap at the top.
    fn wall(cx: f32) -> Outline {
        Outline { name: "obstacle_l0_1".into(), radius: 0.0, verts: vec![V2::new(cx - 2.0, -5.0), V2::new(cx + 2.0, -5.0), V2::new(cx + 2.0, 80.0), V2::new(cx - 2.0, 80.0)] }
    }

    fn length(p: &[V2]) -> f32 {
        p.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    #[test]
    fn raised_and_removed_obstacles_change_paths() {
        let mut rng = Lcg::new(7);
        let (mut nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[], None, &mut rng);
        let (a, b) = (V2::new(30.0, 20.0), V2::new(70.0, 20.0));
        let straight = length(&nav.path(a, b, PROFILE_RADIUS).unwrap());
        assert!((straight - 40.0).abs() < 0.5, "{straight}");
        let ids = nav.insert(&[wall(50.0)], false);
        assert_eq!(ids.len(), 1);
        assert!(nav.edited);
        // Blocking at once; the path network after the queued rebuild.
        assert!(nav.blocked(V2::new(50.0, 20.0)));
        assert_eq!(nav.net.as_ref().unwrap().pending.len(), 1);
        nav.apply(&mut rng);
        assert!(nav.net.as_ref().unwrap().pending.is_empty());
        let around = nav.path(a, b, PROFILE_RADIUS).unwrap();
        assert!(length(&around) > 100.0, "{around:?}");
        for w in &around {
            assert!(!nav.blocked(*w), "{w:?} inside");
        }
        nav.remove(&ids);
        assert!(!nav.blocked(V2::new(50.0, 20.0)));
        nav.apply(&mut rng);
        let again = length(&nav.path(a, b, PROFILE_RADIUS).unwrap());
        assert!((again - 40.0).abs() < 0.5, "{again}");
        // The freed slot is reused by the next insert (last freed first).
        assert_eq!(nav.insert(&[wall(60.0)], false), ids);
    }

    /// An actor's obstacle (a building raised in play) carries the unit
    /// bit: it cuts no other edges, and the nodes it covers are marked
    /// `bit30` and still priced impassable, so paths go around it.
    #[test]
    fn actor_obstacles_block_as_units() {
        let mut rng = Lcg::new(9);
        let (mut nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[], None, &mut rng);
        let ids = nav.insert(&[wall(50.0)], true);
        let net = nav.net.as_ref().unwrap();
        assert_eq!(net.obstacles[ids[0] as usize].flags & 2, 2);
        nav.apply(&mut rng);
        let net = nav.net.as_ref().unwrap();
        assert!(net.nodes.iter().any(|n| n.flags & 0x4000_0000 != 0), "no node marked as unit-blocked");
        let (a, b) = (V2::new(30.0, 20.0), V2::new(70.0, 20.0));
        let around = nav.path(a, b, PROFILE_RADIUS).unwrap();
        assert!(length(&around) > 100.0, "{around:?}");
    }

    #[test]
    fn zone_levels() {
        assert_eq!(wall(0.0).level(), Some(0));
        assert_eq!(Outline { name: "obstacle_l12_3".into(), radius: 0.0, verts: vec![] }.level(), Some(12));
        assert_eq!(Outline { name: "obstacle".into(), radius: 0.0, verts: vec![] }.level(), None);
    }

    #[test]
    fn a_unit_walks_to_its_destination() {
        let nav = Nav::none([0.0, 0.0, 100.0, 100.0]);
        let mut m = Motion::new(FootMover::new([3.0, 3.0, 1.5], 300.0, 2.0, true));
        let (mut pos, mut fwd) = (V2::new(10.0, 10.0), V2::new(1.0, 0.0));
        let h = m.walk(&nav, pos, fwd, V2::new(20.0, 10.0), -1.0, true, None);
        for _ in 0..200 {
            (pos, fwd) = m.step(pos, fwd, 0.05, (0.0, 0.0));
        }
        assert_ne!(m.status(h) & bits::DONE, 0);
        assert!(dist(pos, V2::new(20.0, 10.0)) < 0.01, "{pos:?}");
        let _ = fwd;
    }
}
