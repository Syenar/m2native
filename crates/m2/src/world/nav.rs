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
/// The index of "medium" in [`NETWORKS`].
pub const MEDIUM: usize = 1;

/// The profile of each network (`set/pp_profiles.set`, one profile per
/// network): DEFAULT medium, DEFAULT_1 medium_1, DEFAULT_0_5 medium_0_5,
/// DEFAULT_1_5 medium_1_5, DEFAULT_DESTROYER medium_destroyer_1,
/// DESTROYER_1_5 medium_destroyer_1_5, DONT_DELETE_MODIFY
/// dont_delete_modify. A def names its profile with `pathprofile`
/// (DEFAULT when it has none) [O data].
pub fn network_of_profile(name: &str) -> usize {
    match name.to_ascii_uppercase().as_str() {
        "DONT_DELETE_MODIFY" => 0,
        "DEFAULT_0_5" => 2,
        "DEFAULT_1" => 3,
        "DEFAULT_1_5" => 4,
        "DEFAULT_DESTROYER" => 5,
        "DESTROYER_1_5" => 6,
        _ => MEDIUM,
    }
}

/// The network's cost of an obstacle of `class` (`set/obstacles.set`:
/// nothing 0, fly_over 1, destructable 2, no_pass 3). pp_profiles.set
/// prices destructable 1 for the two destroyer profiles, but the game's
/// seven networks of single_01 hold the same 5,770 obstacles at the same
/// costs (100000 for every entity obstacle) [R m2oracle-pnet-10548, all
/// 7 networks], so every class but `nothing` blocks in every network
/// [I: which profile prices a network's slot is not traced]. Class 0xFF
/// (no `ObstacleID`) blocks as before [I: 0x100f9fa0 skips it, but the
/// port's load counts match the game's with it inserted].
pub fn class_cost(_net: usize, class: u8) -> f32 {
    match class {
        m2_sim::pather::obstacle::NOTHING => 0.0,
        _ => BLOCKED,
    }
}

/// Per-slot costs of an obstacle of `class` in network `net` (one slot).
fn costs(net: usize, class: u8) -> [f32; 8] {
    [class_cost(net, class), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
}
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
    /// destroyed): a save stores the changes, as it can no longer be
    /// rebuilt from the map alone.
    pub edited: bool,
    /// The other networks of pp_profiles.set (NETWORKS order without
    /// "medium"), built in full: a walker searches its paths in its own
    /// profile's network ([`Nav::net_of`]). They take every obstacle and
    /// landscape change "medium" takes and rebuild their blocks from the
    /// synced generator as the game's do.
    pub shadow: Vec<Shadow>,
    /// The entity areas the passage cost meets (`xSpatial` zones), as the
    /// outlines the obstacles were inflated from, by "medium" obstacle.
    pub areas: BTreeMap<u32, Vec<V2>>,
    /// The networks as the map load left them (not saved): a save stores
    /// only what changed since ([`super::navsave`]).
    pub base: Option<std::rc::Rc<super::navsave::NavBase>>,
    /// Built as the port built networks before STATE_VERSION 37
    /// ([`legacy_grid`]): a world restored from such a save keeps that, and
    /// saves as version 36 so it is rebuilt the same way again.
    pub legacy_grid: bool,
    /// Loaded as the port loaded maps before STATE_VERSION 38
    /// ([`legacy_grass`]): a world restored from such a save keeps that,
    /// and saves as version 37 (36 with `legacy_grid`).
    pub legacy_grass: bool,
    /// Each network's landscape queue (+0xf4, [`NETWORKS`] order):
    /// `xNetwork::OnLandscapeChanged` (0x100f8000) appends a changed box
    /// to every network's, and the network's next query re-inserts its
    /// terrain regions there (0x100faa90 -> 0x100fa1c0) [O]. Saved
    /// (STATE_VERSION 51).
    pub landscape: Vec<Vec<[f32; 4]>>,
    /// The land those queues read when they run: the terrain field as the
    /// last change left it (every change queues a box) and the profile.
    pub land: Option<std::rc::Rc<(m2_sim::terrain::Field, m2_sim::pather::Profile)>>,
    /// The networks a query brought up to date during this quant
    /// ([`NETWORKS`] order) with the regions that added, put in place by
    /// [`Nav::settle`] before the next change and at the quant's end.
    pub rebuilt: std::cell::RefCell<Vec<Option<(Network, isize)>>>,
}

thread_local! {
    static LEGACY_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LEGACY_GRASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` (a map load) with the level load's grass clearing made as the
/// port made it before STATE_VERSION 38: by the map's buildings, after the
/// dummies' flattening, instead of by the buildground dummies as they
/// flatten. The load's draws differ where the two give other counts
/// (single_01: 14,338 against 19,593), and with them the networks' build a
/// save's network changes were made against.
pub fn legacy_grass<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let was = LEGACY_GRASS.with(|c| c.replace(on));
    let r = f();
    LEGACY_GRASS.with(|c| c.set(was));
    r
}

/// Whether the load running on this thread clears grass as before
/// STATE_VERSION 38 (also under [`legacy_grid`], as every save before 37
/// was made so).
pub fn legacy_grass_on() -> bool {
    LEGACY_GRASS.with(|c| c.get()) || LEGACY_GRID.with(|c| c.get())
}

/// Run `f` (a map load) with the networks built as the port built them
/// before STATE_VERSION 37: ceil((max - min) / S) blocks a side, one fewer
/// than Build's on a side of a whole number of blocks, the obstacle zones
/// through the f32 entity matrix and the polygon edge directions in f32
/// (see [`legacy`]). A save's network changes apply only to the networks
/// they were made on.
pub fn legacy_grid<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let was = LEGACY_GRID.with(|c| c.replace(on));
    let r = f();
    LEGACY_GRID.with(|c| c.set(was));
    r
}

/// Whether the load running on this thread builds as before STATE_VERSION 37.
pub fn legacy() -> bool {
    LEGACY_GRID.with(|c| c.get())
}

/// The order the map's zones come out of the path storage (`PathStorage`,
/// scene.dll), which Build's zone gathering 0x100fad50 walks with
/// `eArea::Intersect` over the whole world [O, REA decompile]: the storage
/// is a point quadtree of 7 levels over the world box (0x1010de10 ->
/// 0x1010a8e0 / 0x1010b060), each zone in the one leaf of its box's centre
/// ((min + max) * 0.5, 0x10109f80; GetLeafIndex 0x100131d0: trunc(64 * (p
/// - min) / side), clamped), the leaves walked depth first, children in
/// the order (x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1) (0x1010aa20),
/// a leaf's zones in the order they went in (0x1010ac00 appends). So the
/// outlines, in load order, sorted by their leaf's Z order [R
/// loadsteps13g-30768: 13_giant_ogre's 454 polygon obstacles come in this
/// order; anim13-13568's dump of the storage ('ps'): its root is the world
/// clipper, leaf level 6, every zone in the port's leaf and in its order
/// there, the same 454 at 0, 5.0 and 5.2 s]. Returns the outline indices in
/// that order.
pub fn storage_order(world: [f32; 4], outlines: &[Outline]) -> Vec<usize> {
    let n = 64.0f32;
    let cell = |p: f32, lo: f32, side: f32| ((n * (p - lo)) / side).trunc().clamp(0.0, n - 1.0) as u32;
    let key = |o: &Outline| {
        let (mut lo, mut hi) = (V2::new(f32::MAX, f32::MAX), V2::new(f32::MIN, f32::MIN));
        for v in &o.verts {
            lo = V2::new(lo.x.min(v.x), lo.y.min(v.y));
            hi = V2::new(hi.x.max(v.x), hi.y.max(v.y));
        }
        let (x, y) = (cell((lo.x + hi.x) * 0.5, world[0], world[2] - world[0]), cell((lo.y + hi.y) * 0.5, world[1], world[3] - world[1]));
        (0..6).fold(0u32, |k, b| k | ((x >> b) & 1) << (2 * b) | ((y >> b) & 1) << (2 * b + 1))
    };
    let mut order: Vec<usize> = (0..outlines.len()).collect();
    order.sort_by_key(|&i| key(&outlines[i]));
    order
}

/// A network other than "medium", with the index each "medium" obstacle
/// has in it. (Saves before 2026-12-26 kept obstacles and block edges
/// only; [`Nav::complete`] builds those in full.)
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
    /// The obstacle class (the def's `ObstacleID`, `m2_sim::pather::obstacle`).
    pub class: u8,
}

impl Outline {
    /// The `ePolygon2` vertex records: position and the edge's outward
    /// normal, (uy, -ux) of the edge's direction u = d / sqrt(|d|^2) with
    /// |d|^2 summed in x87 precision and stored as a float, the root and
    /// quotient kept in x87 precision and stored once [R obst13-39748: all
    /// 3,694 edge directions of 13_giant_ogre's polygons; f32 arithmetic
    /// missed 1,891]. `legacy` keeps the f32 directions of networks before
    /// STATE_VERSION 37.
    fn shape(&self, legacy: bool) -> Option<Shape> {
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
            let u = if legacy {
                V2::new(dx / l, dy / l)
            } else {
                let l = ((dx as f64 * dx as f64 + dy as f64 * dy as f64) as f32 as f64).sqrt();
                V2::new((dx as f64 / l) as f32, (dy as f64 / l) as f32)
            };
            verts.push((p, V2::new(u.y, -u.x)));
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

    fn ccw_shape(&self, legacy: bool) -> Option<Shape> {
        let mut o = Outline { name: String::new(), radius: self.radius, verts: self.verts.clone(), class: self.class };
        if o.area2() < 0.0 {
            o.verts.reverse();
        }
        o.shape(legacy)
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
    /// 0.8, 0.5, 1.0, 1.5, 1.0, 1.5 [R m2oracle-pnet]). Each obstacle has
    /// its class's cost in each network's profile ([`class_cost`]).
    /// `actors`, by outline (empty: none), marks an outline whose owner is
    /// an actor: as 0x100fad50 gathers the map's zones, 0x100f9fa0 gives its
    /// obstacle the unit bit (flag 2) in every network but
    /// "dont_delete_modify" [R loadsteps13g-30768: 13_giant_ogre's 29
    /// building obstacles carry it in the other six; I: the eHandle test
    /// that leaves the first out is not traced]. Not for a load of a save
    /// before STATE_VERSION 38.
    pub fn build(world: [f32; 4], pather: [f32; 4], outlines: &[Outline], actors: &[bool], terrain: Option<&m2_sim::terrain::Field>, rng: &mut Lcg) -> (Nav, Vec<Option<u32>>) {
        // The obstacles take no draws, so the seven networks get theirs at
        // once; the builds then draw in name order as the game's do.
        let legacy = LEGACY_GRID.with(|c| c.get());
        let old = legacy_grass_on();
        let order = if old { (0..outlines.len()).collect() } else { storage_order(world, outlines) };
        let actors = if old { &[][..] } else { actors };
        let order = &order;
        let mut nets: Vec<_> = std::thread::scope(|sc| {
            let hs: Vec<_> = NETWORKS.iter().enumerate().map(|(k, &(_, r))| sc.spawn(move || Self::network(world, k, r, outlines, order, actors, terrain, legacy))).collect();
            hs.into_iter().map(|h| h.join().expect("network obstacles")).collect()
        });
        let mut kept = None;
        let mut others = Vec::new();
        for ((name, _), (mut net, n, idx)) in NETWORKS.iter().zip(nets.drain(..)) {
            net.build(rng);
            if *name == "medium" {
                kept = Some((net, n, idx));
            } else {
                others.push((net, idx));
            }
        }
        let (net, n, idx) = kept.expect("medium network");
        let shadow = others
            .into_iter()
            .map(|(s, sidx)| Shadow { net: s, links: idx.iter().zip(&sidx).filter_map(|(a, b)| Some(((*a)?, (*b)?))).collect() })
            .collect();
        let areas = idx.iter().zip(outlines).filter_map(|(i, o)| Some(((*i)?, o.ccw_shape(false).map(|_| o.ccw_verts())?))).collect();
        (Nav { net: Some(net), rect: pather, obstacles: n, edited: false, shadow, areas, base: None, legacy_grid: legacy, legacy_grass: legacy_grass_on(), landscape: vec![Vec::new(); NETWORKS.len()], land: None, rebuilt: Default::default() }, idx)
    }

    /// One network with its obstacles, not built yet.
    fn network(world: [f32; 4], k: usize, radius: f32, outlines: &[Outline], order: &[usize], actors: &[bool], terrain: Option<&m2_sim::terrain::Field>, legacy: bool) -> (Network, usize, Vec<Option<u32>>) {
        // Build 0x100faee0 [O, REA instructions]: ftol((max - min) / S + 1)
        // in x87 precision, so a side of a whole number of blocks gets one
        // more (13_giant_ogre's 400 m: 41 blocks, not 40 [R pnet13-25476]).
        // Saves before STATE_VERSION 37 were made on ceil((max - min) / S).
        let side = |a: f32, b: f32| {
            if legacy {
                ((b - a) / GRID).ceil().max(1.0) as usize
            } else {
                ((b as f64 - a as f64) / GRID as f64 + 1.0).trunc().max(1.0) as usize
            }
        };
        let nx = side(world[0], world[2]);
        let ny = side(world[1], world[3]);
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
        let mut idx = vec![None; outlines.len()];
        for &oi in order {
            let o = &outlines[oi];
            let c = costs(k, o.class);
            let i = if c[0] == 0.0 { None } else { o.ccw_shape(legacy).and_then(|s| net.insert_shape(&s, &c, false)).map(|i| i as u32) };
            n += i.is_some() as usize;
            if let Some(i) = i.filter(|_| k != 0 && actors.get(oi) == Some(&true)) {
                net.obstacles[i as usize].flags |= 2;
            }
            idx[oi] = i;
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
        self.settle();
        let Some(net) = &mut self.net else { return Vec::new() };
        let mut out = Vec::new();
        // 0x100fab60 inserts into every network in turn [O].
        for o in outlines {
            let Some(shape) = o.ccw_shape(self.legacy_grid) else { continue };
            let c = costs(MEDIUM, o.class);
            let mine = if c[0] == 0.0 { None } else { net.insert_obstacle(&shape, &c, false) };
            for (k, sh) in self.shadow.iter_mut().enumerate() {
                let c = costs(Self::shadow_network(k), o.class);
                if c[0] == 0.0 {
                    continue;
                }
                if let Some(j) = sh.net.insert_obstacle(&shape, &c, false) {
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
        self.settle();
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

    /// `0x100faa90` on one network, run at the start of its query
    /// (`ePoint::GetPath` 0x101007a0, past its clip test) [O]: the
    /// landscape queue's boxes first (0x100fa1c0: the terrain regions
    /// there taken out and inserted again from the land as it is now),
    /// then the queued blocks rebuilt from the synced randomizer. Returns
    /// the regions inserted less those removed.
    fn update(net: &mut Network, queue: &[[f32; 4]], land: Option<&(m2_sim::terrain::Field, m2_sim::pather::Profile)>, rng: &mut Lcg) -> isize {
        let mut d = 0;
        if let (false, Some((field, profile))) = (queue.is_empty(), land) {
            d = field.relandscape(net, std::slice::from_ref(profile), queue);
        }
        net.apply_pending(rng);
        d
    }

    /// Network `k` has something queued for its next query.
    fn due(&self, k: usize) -> bool {
        self.net_of_raw(k).is_some_and(|n| !n.pending.is_empty()) || self.landscape.get(k).is_some_and(|q| !q.is_empty())
    }

    /// Queue a landscape change on every network (0x100f8000) and keep
    /// the land it changed for the queues to read.
    pub fn landscape_changed(&mut self, area: [f32; 4], field: &m2_sim::terrain::Field, profile: &m2_sim::pather::Profile) {
        self.settle();
        if self.net.is_none() {
            return;
        }
        self.landscape.resize(NETWORKS.len(), Vec::new());
        for q in &mut self.landscape {
            q.push(area);
        }
        self.land = Some(std::rc::Rc::new((field.clone(), profile.clone())));
        self.edited = true;
    }

    /// Bring network `k` up to date now (what its next query would do).
    pub fn update_net(&mut self, k: usize, rng: &mut Lcg) {
        self.settle();
        if !self.due(k) {
            return;
        }
        let queue = self.landscape.get_mut(k).map(std::mem::take).unwrap_or_default();
        let land = self.land.clone();
        let Some(net) = self.net_of_mut(k) else { return };
        let d = Self::update(net, &queue, land.as_deref(), rng);
        if k == MEDIUM {
            self.obstacles = (self.obstacles as isize + d).max(0) as usize;
        }
    }

    /// Bring every network up to date, in [`NETWORKS`] order ("medium"
    /// second).
    pub fn apply(&mut self, rng: &mut Lcg) {
        for k in 0..NETWORKS.len() {
            self.update_net(k, rng);
        }
    }

    /// Put the networks this quant's queries brought up to date in place.
    pub fn settle(&mut self) {
        let done: Vec<(usize, Network, isize)> = self.rebuilt.get_mut().iter_mut().enumerate().filter_map(|(k, s)| s.take().map(|(n, d)| (k, n, d))).collect();
        for (k, n, d) in done {
            if let Some(q) = self.landscape.get_mut(k) {
                q.clear();
            }
            if k == MEDIUM {
                self.obstacles = (self.obstacles as isize + d).max(0) as usize;
            }
            if let Some(net) = self.net_of_mut(k) {
                *net = n;
            }
        }
    }

    /// Network `k` as a query sees it: brought up to date first when
    /// something is queued and the synced randomizer is at hand.
    fn with_net<R>(&self, k: usize, rng: Option<&mut Lcg>, f: impl FnOnce(&Network) -> R) -> Option<R> {
        if let Some(rng) = rng {
            if self.rebuilt.borrow().get(k).is_none_or(|s| s.is_none()) && self.due(k) {
                let mut n = self.net_of_raw(k)?.clone();
                let queue = self.landscape.get(k).cloned().unwrap_or_default();
                let d = Self::update(&mut n, &queue, self.land.as_deref(), rng);
                let mut r = self.rebuilt.borrow_mut();
                if r.len() < NETWORKS.len() {
                    r.resize_with(NETWORKS.len(), || None);
                }
                r[k] = Some((n, d));
            }
        }
        let r = self.rebuilt.borrow();
        match r.get(k).and_then(|s| s.as_ref()) {
            Some((n, _)) => Some(f(n)),
            None => self.net_of_raw(k).map(f),
        }
    }

    /// The [`NETWORKS`] index of shadow `k`.
    pub fn shadow_network(k: usize) -> usize {
        if k < MEDIUM { k } else { k + 1 }
    }

    /// Network `k` of [`NETWORKS`] ("medium" when `k` is out of range),
    /// as the last change left it.
    fn net_of_raw(&self, k: usize) -> Option<&Network> {
        self.net_of(k)
    }

    fn net_of_mut(&mut self, k: usize) -> Option<&mut Network> {
        match k {
            MEDIUM => self.net.as_mut(),
            k if k < MEDIUM => {
                if k < self.shadow.len() {
                    self.shadow.get_mut(k).map(|s| &mut s.net)
                } else {
                    self.net.as_mut()
                }
            }
            k => {
                if k - 1 < self.shadow.len() {
                    self.shadow.get_mut(k - 1).map(|s| &mut s.net)
                } else {
                    self.net.as_mut()
                }
            }
        }
    }

    /// Network `k` of [`NETWORKS`] ("medium" when `k` is out of range).
    pub fn net_of(&self, k: usize) -> Option<&Network> {
        match k {
            MEDIUM => self.net.as_ref(),
            k if k < MEDIUM => self.shadow.get(k).map(|s| &s.net).or(self.net.as_ref()),
            k => self.shadow.get(k - 1).map(|s| &s.net).or(self.net.as_ref()),
        }
    }

    /// The radius network `k` was built for (the walker's query radius).
    pub fn radius(k: usize) -> f32 {
        NETWORKS.get(k).map_or(PROFILE_RADIUS, |n| n.1)
    }

    /// Networks restored from a save that kept their obstacles and block
    /// edges only (saves before per-profile paths): build their trees,
    /// nodes and portals. [I: from a generator of their own, so the synced
    /// one is untouched; the BSP is not the one the game would have.]
    pub fn complete(&mut self) {
        for sh in &mut self.shadow {
            if sh.net.nodes.is_empty() && !sh.net.blocks.is_empty() {
                let mut own = Lcg::new(0x5eed);
                sh.net.build(&mut own);
            }
        }
    }

    /// No network (straight paths only).
    #[cfg(test)]
    pub fn none(pather: [f32; 4]) -> Nav {
        Nav { net: None, rect: pather, obstacles: 0, edited: false, shadow: Vec::new(), areas: BTreeMap::new(), base: None, legacy_grid: false, legacy_grass: legacy_grass_on(), landscape: Vec::new(), land: None, rebuilt: Default::default() }
    }

    /// Inside an entity obstacle. The terrain regions (owned boxes) are
    /// left to [`super::World::blocked`], which reads the sample under the
    /// point instead of the block's hundreds of boxes.
    pub fn blocked(&self, p: V2) -> bool {
        self.blocked_in(MEDIUM, p)
    }

    /// [`Self::blocked`] in network `k`.
    pub fn blocked_in(&self, k: usize, p: V2) -> bool {
        let Some(net) = self.net_of(k) else { return false };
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
        self.path_in(MEDIUM, from, to, radius, None)
    }

    /// [`Self::path`] in network `k`.
    /// With `rng` (the synced randomizer) the network first runs what is
    /// queued on it ([`Nav::with_net`]).
    pub fn path_in(&self, k: usize, from: V2, to: V2, radius: f32, rng: Option<&mut Lcg>) -> Option<Vec<V2>> {
        // Recorded walk queries are all partial with the 100000 limit: the
        // unit walks as close as it can get.
        let q = Query { from, to, rect: self.rect, slot: 0, radius, partial: true, smooth: true, max_cost: MAX_COST };
        let Some(out) = self.with_net(k, rng, |net| net.get_path(&q)) else { return Some(vec![from, to]) };
        let gates = out.gates?;
        let mut pts: Vec<V2> = gates
            .iter()
            .rev()
            .map(|g| V2::new((g.t as f64 * g.d.x as f64 + g.p.x as f64) as f32, (g.p.y as f64 + g.d.y as f64 * g.t as f64) as f32))
            .collect();
        pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4);
        if pts.len() < 2 {
            // A partial search that got no nearer than its start is the
            // start itself (target = from in GetPath) [R walkpos13-14592:
            // the castle peasant's escape path ends at its escape point].
            let end = pts.first().copied().unwrap_or(out.to);
            pts = vec![out.from, end];
        }
        Some(pts)
    }
}

/// `ePointTask::GetPath` (scene 0x10103800, from the smart point tasks
/// 0x4bee00 / 0x4bed70 FindPath's 0x4bef60 uses) [O, REA decompile]: the
/// straight line is the path when the profile is linear or its
/// `eLinearPath::EvaluateCost` (0x100ef550: the areas met by the capsule
/// of the profile's radius, then the terrain in `trunc(len / 0.5) + 1`
/// steps, 100000 when blocked) is at most 1.5 times its `ExpectedCost`,
/// the length (docs/simulation.md §3.6); else the network's path. [I: the
/// dearest area met, not their sum, as in [`Nav::area_cost`].] Run
/// loadsteps13k-31476 [R]: the third elf's first protect walk on 13 is the
/// game's straight line where the network gave a corner.
fn straight_ok(nav: &Nav, p: &Passage<'_>, from: V2, to: V2, radius: f32) -> bool {
    let area = nav.swept_area_cost(p.net, from, to, radius);
    if area >= BLOCKED {
        return false;
    }
    let (c, blocked, _) = m2_sim::cost::evaluate(p.grid, &p.tabs, from, to, area, PASSAGE_STEP);
    if blocked {
        return false;
    }
    let len = ((to.x as f64 - from.x as f64).powi(2) + (to.y as f64 - from.y as f64).powi(2)).sqrt() as f32;
    c as f32 <= len * 1.5
}

/// `FindPath` (0x4bc0c0) for a walk that starts on a blocked spot, with
/// repathCount 0 (every port walk is fresh): the escape search 0x4bb910
/// with `(0, m2PathStruckCount 5)`, then `(5, 5)` when that gave no path
/// [O]. A unit standing inside a building's footprint (pushed there, or
/// spawned at a door that a later building covered) would otherwise never
/// find a path: the network locates its start in a node priced blocked.
/// A repath after a blocked step (n = repathCount > 0) runs `(2n, 5)`
/// then `(5, 5)` the same way [O, 0x4bc0c0]. A fresh walk whose normal
/// search gives no path runs `(5, 5)` alone (`ks` = [5]).
fn escape_path(nav: &Nav, p: &mut Passage<'_>, pos: V2, dest: V2, radius: f32, ks: &[u32]) -> Option<Vec<V2>> {
    for &k in ks {
        let from = escape_point(nav, p, pos, radius, k, 5);
        let tail = normal_search(nav, p, from.unwrap_or(pos), dest, radius);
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

/// The normal search 0x4bef60 [O, REA decompile]: a start within 1e-5 of
/// the destination on both axes clears the path, which FindPath then finds
/// invalid [R storage13b-29400: the peasants a house lets out at its door
/// walk to that door, and escape (5, 5) before it]. Else the point task's
/// path: the straight line when [`straight_ok`], else the network's [O;
/// R storage13b-29400: a peasant's way back from its escape point is the
/// straight line where the line is clear].
fn normal_search(nav: &Nav, p: &mut Passage<'_>, from: V2, dest: V2, radius: f32) -> Option<Vec<V2>> {
    if (dest.x - from.x).abs() <= 1e-5 && (dest.y - from.y).abs() < 1e-5 {
        return None;
    }
    if nav.net.is_some() && straight_ok(nav, p, from, dest, radius) {
        return Some(vec![from, dest]);
    }
    let net = p.net;
    nav.path_in(net, from, dest, radius, Some(&mut *p.rng))
}

/// `xPather::IsPositionBlocked` (scene 0x100efee0): with the handle's
/// flag 2 (set by 0x421490, FindPath's start test) the network's own test
/// first; then the point's zero-length linear path, blocked when its
/// `EvaluateCost` (the areas the profile radius's capsule meets, then the
/// terrain) is at least 100000 [O, REA decompile; R storage13b-29400: the
/// peasants a house lets out at its door, 0.2 m outside its obstacle,
/// escape before walking].
fn position_blocked(nav: &Nav, p: &Passage<'_>, pos: V2, radius: f32, network_test: bool) -> bool {
    if network_test && nav.blocked_in(p.net, pos) {
        return true;
    }
    if nav.net.is_none() {
        return false;
    }
    let area = nav.swept_area_cost(p.net, pos, pos, radius);
    if area >= BLOCKED {
        return true;
    }
    let (c, blocked, _) = m2_sim::cost::evaluate(p.grid, &p.tabs, pos, pos, area, PASSAGE_STEP);
    blocked || c as f32 >= BLOCKED
}

/// 0x4bae00: up to `tries` points around `pos`, two synced draws each:
/// distance `((x>>8)*2^-25 + 0.5) * 1.7^k * radius`, angle
/// `(x>>8)*2pi/2^24`; the first one `IsPositionBlocked` passes, on the
/// walk's own handle (no network test) [O].
fn escape_point(nav: &Nav, p: &mut Passage<'_>, pos: V2, radius: f32, k: u32, tries: u32) -> Option<V2> {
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
        let d = ((p.rng.next_raw() >> 8) as f32 * 2.980_232_2e-8 + 0.5) * pow * radius;
        let a = (p.rng.next_raw() >> 8) as f32 * 3.745_070_4e-7;
        let a = a as f64;
        let q = V2::new(pos.x + (libm::cos(a) as f32) * d, d * (libm::sin(a) as f32) + pos.y);
        if !position_blocked(nav, p, q, radius, false) {
            return Some(q);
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
    /// Quants left before the legs' animation lets the mover turn or step:
    /// MoveStep (0x4bbbc0) neither turns nor steps while FootAnimFoot's
    /// `can_move` (+4) is clear [O]. From idle legs that is the walk's first
    /// quant and the next; legs still in their move state turn or step at
    /// once. A turn on the spot that leaves less than one quant's turn is
    /// followed by one more such quant before the first step [R
    /// walkpos13b-42268 'mv' facings: the castle guard, taxer and peasant;
    /// the boss ogre, which starts with no turn, and turns in the quant of
    /// its next waypoint walk, 63 ms after arriving].
    #[serde(default)]
    pub wait: u8,
    /// The walk's destination (`dest` +0x6c), for the arrival test and
    /// repaths.
    #[serde(default)]
    pub dest: Option<V2>,
    /// Blocked steps in a row (`repathCount` +0x88).
    #[serde(default)]
    pub repaths: u32,
    /// `repathRequest` (+0x81): the next quant runs FindPath again.
    #[serde(default)]
    pub repath_due: bool,
    /// The path's start point was blocked (+0x1354, set by FollowPath's
    /// first call at controller (0, 0)): such a path's steps are not
    /// tested [O, 0x4baa50 assembly].
    #[serde(default)]
    pub start_blocked: bool,
    /// A pure rotation towards this point.
    pub face: Option<V2>,
    /// The obstacle lookahead's polyline and interval tables (0x41f720;
    /// STATE_VERSION 43).
    #[serde(default)]
    pub look: Option<Lookahead>,
}

/// The obstacle lookahead of a path handle (+0x8c): the polyline FindPath
/// gave and two interval tables over [0, 1] built with it (0x41f720 ->
/// 0x41f2c0, 0x41f510), one per polyline leg by length and one per curve
/// segment by length; 0x41f040 maps the controller's (segment, t) through
/// them back onto the polyline, and that point is what FollowPath tests
/// for obstacles [O, REA decompiles of 0x41f040, 0x41f2c0, 0x41f510,
/// 0x41f220, 0x4baa50].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Lookahead {
    /// The polyline from the walk's start.
    pub pts: Vec<V2>,
    /// Leg k (pts[k] to pts[k + 1]): its share of the path length.
    pub legs: Vec<[f32; 2]>,
    /// Curve segment s: its share of the curve's length.
    pub segs: Vec<[f32; 2]>,
}

const LOOK_EPS: f32 = 1.192_092_9e-7;

fn clamp01(x: f32) -> f32 {
    if 0.0 <= x {
        if x <= 1.0 {
            x
        } else {
            1.0
        }
    } else {
        0.0
    }
}

impl Lookahead {
    /// 0x41f720. The game keeps the polyline from its end (ePath +4), so
    /// 0x41f2c0 walks the legs from the destination, taking each leg's
    /// length off the path's (`ePath::Length`, here summed the same way
    /// [I]); the first leg starts at 0 and the last ends at 1. 0x41f510
    /// sums the curve's segments from its start.
    pub fn new(pts: &[V2], segs: &[Seg]) -> Lookahead {
        let n = pts.len().saturating_sub(1);
        let mut legs = vec![[0.0f32; 2]; n];
        if n > 0 {
            let back: Vec<V2> = pts.iter().rev().copied().collect();
            let len = |a: V2, b: V2| {
                let (dx, dy) = (a.x - b.x, a.y - b.y);
                ((dy * dy) as f64 + (dx * dx) as f64).sqrt()
            };
            let mut total = 0.0f32;
            for w in back.windows(2) {
                total = (total as f64 + len(w[0], w[1])) as f32;
            }
            let inv = 1.0 / if total > LOOK_EPS { total } else { LOOK_EPS };
            let mut rem = total;
            for j in 1..=n {
                let next = (rem as f64 - len(back[j - 1], back[j])) as f32;
                legs[n - j] = [clamp01((next as f64 * inv as f64) as f32), clamp01((rem as f64 * inv as f64) as f32)];
                rem = next;
            }
            legs[0][0] = 0.0;
            legs[n - 1][1] = 1.0;
        }
        let mut total = 0.0f32;
        for s in segs {
            total = (s.traj.len() as f64 + total as f64) as f32;
        }
        let total = if total > LOOK_EPS { total } else { LOOK_EPS };
        let mut acc = 0.0f32;
        let mut out = Vec::with_capacity(segs.len());
        for s in segs {
            let a = (acc as f64 * (1.0 / total as f64)) as f32;
            acc = (s.traj.len() as f64 + acc as f64) as f32;
            let b = (acc as f64 * (1.0 / total as f64)) as f32;
            out.push([clamp01(a), if b < 0.0 { 0.0 } else { b.min(1.0) }]);
        }
        if let Some(f) = out.first_mut() {
            f[0] = 0.0;
        }
        if let Some(l) = out.last_mut() {
            l[1] = 1.0;
        }
        Lookahead { pts: pts.to_vec(), legs, segs: out }
    }

    /// 0x41f040: the polyline point for controller (`seg`, `t`); the world
    /// origin when the tables do not fit the polyline.
    pub fn point(&self, seg: usize, t: f32) -> V2 {
        let n = self.legs.len();
        let Some(&[lo, hi]) = self.segs.get(seg) else { return V2::new(0.0, 0.0) };
        if n == 0 || n + 1 != self.pts.len() {
            return V2::new(0.0, 0.0);
        }
        let u = clamp01((hi - lo) * clamp01(t) + lo);
        // The binary search for the leg whose interval holds u.
        let (mut a, mut b) = (0usize, n - 1);
        let mut k = (a + b) >> 1;
        for _ in 0..64 {
            k = (a + b) >> 1;
            let [l0, l1] = self.legs[k];
            if l0 <= u && u <= l1 {
                break;
            }
            if u <= l0 {
                if u < l0 {
                    b = k.saturating_sub(1);
                }
            } else {
                a = (k + 1).min(n - 1);
            }
        }
        let [l0, l1] = self.legs[k];
        let w = l1 - l0;
        let f = clamp01((u - l0) / if w < LOOK_EPS { LOOK_EPS } else { w });
        let (p, q) = (self.pts[k], self.pts[k + 1]);
        V2::new((q.x - p.x) * f + p.x, (q.y - p.y) * f + p.y)
    }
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
    /// Seconds since the last walk ended, up to 0.3: then the legs'
    /// animation has left its move state. Negative while no end is
    /// pending: the legs were sent back to 'move' since.
    #[serde(default = "legs_idle")]
    pub idle: f32,
    /// The last step asked the legs for 'move' (notify 0x36; made and read
    /// within the mover's quant, not saved).
    #[serde(skip)]
    pub requested: bool,
}

fn legs_idle() -> f32 {
    LEGS_IDLE
}

/// `m2PathStruckCount` (0xabeed0).
pub const STRUCK_COUNT: u32 = 5;

/// FootAnimFoot's move end (0x420320): the idle request comes 300 ms after
/// a move ends [O].
const LEGS_IDLE: f32 = 0.3;

impl Motion {
    pub fn new(foot: FootMover) -> Motion {
        Motion { foot, radius: PROFILE_RADIUS, next: 1, cur: None, offset: V2::new(0.0, 0.0), moving: false, idle: LEGS_IDLE, requested: false }
    }

    fn handle(&mut self) -> u32 {
        let h = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        h
    }

    /// FindPath + BuildLocomotion: a curve from `pos` (facing `fwd`) to `dest`.
    pub fn walk(&mut self, nav: &Nav, pos: V2, fwd: V2, dest: V2, stop_dist: f32, dest_ok: bool, pass: Option<&mut Passage<'_>>) -> u32 {
        let handle = self.handle();
        let m = self.build(nav, pos, fwd, dest, stop_dist, dest_ok, pass, handle, 0);
        self.cur = Some(m);
        handle
    }

    /// The repath a blocked step asked for (`Move` 0x4bc9d0 with
    /// repathRequest): FindPath again from where the unit stands with n =
    /// repathCount (escape search `(2n, 5)`; from n = 2 the arrive radius
    /// grows to at least `1.3^(n+1)` profile radii), then BuildLocomotion
    /// without the facing as start direction, and phase 0 again [O]. The
    /// handle and its count carry over. [R walkpos13-14592: the castle
    /// peasant, stopped 0.24 m short of the door, escapes the same quant
    /// pair as the game.]
    pub fn repath(&mut self, nav: &Nav, pos: V2, fwd: V2, pass: &mut Passage<'_>) {
        let Some(old) = self.cur.take() else { return };
        let (Some(dest), n) = (old.dest, old.repaths) else {
            self.cur = Some(old);
            return;
        };
        let mut stop = old.stop_dist;
        if n > 1 {
            let r = if pass.net == MEDIUM { self.radius } else { Nav::radius(pass.net) };
            stop = stop.max(1.3f32.powi(n as i32 + 1) * r);
        }
        let mut m = self.build(nav, pos, fwd, dest, stop, true, Some(pass), old.handle, n);
        m.repaths = n;
        // A repath that finds nothing ends done (BuildLocomotion on an
        // invalid path calls Done, which clears FAILED) [O].
        if m.status & bits::NOT_FOUND != 0 {
            m.status = (m.status & !(bits::FAILED | bits::MOVING)) | bits::DONE;
        }
        // The legs keep their move state, and the handle its active state:
        // the new curve is followed (turned to) in the same Update, with no
        // arming quant [R walkpos13b-42268: the taxer and the peasant turn
        // in the quant of their repath].
        m.wait = 0;
        if m.status & bits::FOUND != 0 && m.status & bits::DONE == 0 {
            m.armed = true;
            m.status |= bits::MOVING;
        }
        self.cur = Some(m);
    }

    #[allow(clippy::too_many_arguments)]
    fn build(&mut self, nav: &Nav, pos: V2, fwd: V2, dest: V2, stop_dist: f32, dest_ok: bool, mut pass: Option<&mut Passage<'_>>, handle: u32, n: u32) -> Move {
        // The walker's network and its profile radius (the query's).
        let net = pass.as_deref().map_or(MEDIUM, |p| p.net);
        let radius = if net == MEDIUM { self.radius } else { Nav::radius(net) };
        // The new curve starts where the unit stands, avoidance offset
        // included, so the offset starts again from zero ([I]: not traced).
        self.offset = V2::new(0.0, 0.0);
        let mut m = Move { handle, status: 0, stop_dist, segs: Vec::new(), ctl: None, armed: false, wait: 0, dest: Some(dest), repaths: 0, repath_due: false, start_blocked: false, face: None, look: None };
        let inside = stop_dist > 0.0 && {
            let (dx, dy) = (dest.x - pos.x, dest.y - pos.y);
            dx * dx + dy * dy <= stop_dist * stop_dist
        };
        let pts = if !dest_ok {
            None
        } else if n == 0 && inside && !pass.as_deref().map_or_else(|| nav.blocked_in(net, pos), |p| position_blocked(nav, p, pos, radius, true)) {
            // A walk to within `stop_dist` that starts inside that circle:
            // `eAreaInside::GetPath` (scene 0x101038d0) gives the linear
            // path from the unit to itself [O, REA decompile].
            Some(vec![pos, pos])
        } else if let Some(p) = pass.as_deref_mut().filter(|p| n > 0 || position_blocked(nav, p, pos, radius, true)) {
            escape_path(nav, p, pos, dest, radius, &[2 * n, 5])
        } else if pass.is_some() && (dest.x - pos.x).abs() <= 1e-5 && (dest.y - pos.y).abs() < 1e-5 {
            // FindPath 0x4bc0c0: the normal search from the destination
            // itself gives no path, and an invalid path runs the escape
            // search (5, 5) [O].
            escape_path(nav, pass.as_deref_mut().unwrap(), pos, dest, radius, &[5])
        } else if pass.as_deref().is_some_and(|p| nav.net.is_some() && straight_ok(nav, p, pos, dest, radius)) {
            Some(vec![pos, dest])
        } else {
            nav.path_in(net, pos, dest, radius, pass.as_deref_mut().map(|p| &mut *p.rng))
        };
        match pts {
            None => m.status = bits::NOT_FOUND | bits::FAILED,
            Some(mut pts) => {
                pts[0] = pos;
                // FindPath 0x4bc0c0: a two-point path shorter than 0.1 gets
                // the destination added at its end [O, REA decompile; R
                // q15-13-33936: the castle peasant's walk to the door is
                // (unit, unit, door)].
                if pts.len() == 2 && dist(pts[0], pts[1]) < 0.1 {
                    pts.push(dest);
                }
                let len: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                if len <= 0.1 {
                    m.status = bits::FOUND | bits::DONE;
                } else {
                    let poly = pts.clone();
                    let mut b = CurveBuilder::new(pts.clone(), self.foot.r_min, self.foot.r);
                    // useDir (0x4bc460): acos(facing . unit(second point - unit))
                    // below m2PathMaxAngle (90 degrees) [O, REA assembly].
                    let leg = V2::new(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
                    if n == 0 && leg.x * fwd.x + leg.y * fwd.y > 0.0 {
                        b.start_dir = Some(fwd);
                    }
                    b.build_rotors();
                    b.clean_rotors();
                    // 0x4bc330 then checks the curve's passability.
                    if let Some(p) = pass.as_deref_mut() {
                        b.check_passability(|t| p.blocked(nav, t));
                    }
                    let mut segs = curve::create(&b);
                    curve::build(&mut segs);
                    let ctl = Controller::new(&segs);
                    if ctl.total <= 0.1 || !ctl.total.is_finite() {
                        m.status = bits::FOUND | bits::DONE;
                    } else {
                        m.status = bits::FOUND;
                        m.look = Some(Lookahead::new(&poly, &segs));
                        m.segs = segs;
                        m.ctl = Some(ctl);
                    }
                }
            }
        }
        m
    }

    pub fn rotate(&mut self, point: V2) -> u32 {
        let handle = self.handle();
        self.cur = Some(Move { handle, status: bits::FOUND, stop_dist: -1.0, segs: Vec::new(), ctl: None, armed: false, wait: 0, dest: None, repaths: 0, repath_due: false, start_blocked: false, face: Some(point), look: None });
        handle
    }

    pub fn status(&self, h: u32) -> u32 {
        match &self.cur {
            Some(m) if m.handle == h => m.status,
            _ => bits::FAILED,
        }
    }

    /// The mover's moving flag (FootMover +0x90, read by `IsMoving` vt+0x74
    /// 0x4ed620 [O]): set when a walk arms, still set while it turns on the
    /// spot or waits, cleared when it ends. Not `moving`, which is whether
    /// the unit followed its path this quant [R walkpos13-14592: the castle
    /// peasant, turning on its spawn point for 0.7 s, reports moving and is
    /// not pushed aside; the standing taxer is].
    /// The legs' animation has left its move state (or never entered it).
    pub fn legs_idle(&self) -> bool {
        self.idle >= LEGS_IDLE
    }

    pub fn is_moving(&self) -> bool {
        self.cur.as_ref().is_some_and(|m| m.status & bits::MOVING != 0 && m.status & (bits::DONE | bits::FAILED | bits::NOT_FOUND) == 0)
    }

    pub fn stop(&mut self, h: u32) {
        if self.cur.as_ref().is_some_and(|m| m.handle == h) {
            self.cur = None;
        }
    }

    /// One quant of `MoveStep`: arm, turn on the spot towards the path, or
    /// follow it. Returns the new position and facing.
    /// `can_move`: FootAnimFoot's (0x420180, 0x531020;
    /// [`super::pose::can_move`]) for a unit whose AnimationsFSM the port
    /// runs: while clear MoveStep asks for 'move' each quant (0x4203d0) and
    /// neither turns nor steps. `None` for one it does not: the legs then
    /// count as out of their move state 300 ms after a walk ends, and the
    /// request holds them the quant after.
    pub fn step(&mut self, pos: V2, fwd: V2, delta: f32, normal: (f32, f32), can_move: Option<bool>, blocked: impl Fn(V2) -> bool) -> (V2, V2) {
        let active = |m: &Motion| m.cur.as_ref().is_some_and(|m| m.status & (bits::DONE | bits::FAILED | bits::NOT_FOUND) == 0);
        let was = active(self);
        // FootAnimFoot (anim.tick at the top of the mover quant): the move
        // end (0x420320) set idle_at = end + 300 ms, and the quant that
        // reaches it requests 'idle' (0x420540); `can_move` is clear from
        // the next quant on, whether or not a new walk turns meanwhile [O;
        // R walkpos13b-42268: the boss ogre, turning on the spot for its
        // next waypoint since 63 ms after arriving, pauses two quants 311
        // ms after arriving].
        let legs_idle = can_move.map_or(self.idle >= LEGS_IDLE, |c| !c);
        self.requested = false;
        let r = self.step_legs(pos, fwd, delta, normal, blocked, legs_idle, can_move.is_some());
        if !active(self) && (was || self.idle < 0.0) {
            self.idle = 0.0;
        } else if self.idle >= 0.0 {
            self.idle = (self.idle + delta).min(LEGS_IDLE);
        }
        r
    }

    fn step_legs(&mut self, pos: V2, fwd: V2, delta: f32, normal: (f32, f32), blocked: impl Fn(V2) -> bool, legs_idle: bool, fsm: bool) -> (V2, V2) {
        self.moving = false;
        let Some(m) = self.cur.as_mut() else { return (pos, fwd) };
        if m.status & (bits::DONE | bits::FAILED | bits::NOT_FOUND) != 0 {
            return (pos, fwd);
        }
        // Update (0x4bd150): m2PathStruckCount (5) blocked steps fail.
        if m.repaths >= STRUCK_COUNT {
            m.status = (m.status & !(bits::MOVING | bits::DONE)) | bits::FAILED;
            return (pos, fwd);
        }
        let turn = self.foot.turn_step(delta);
        // A rotate (the mover's mode 1, 0x4bbfe0) [O]: its first quant arms
        // it (moving, no turn) when the facing is more than 1 degree off
        // (0x4bba00 against 0x9b5118), else it is done; then, while the
        // legs are out of their move state, it only requests 'move'; then
        // each quant turns by at most the turn step (RotateStep 0x4bbaf0)
        // until the facing is within the degree, which ends it (0x4ba7f0:
        // done, no longer moving) [R fight13-38644: the boss ogre's
        // RotateTask arms at 29092 ms, asks for its legs at 29157, turns
        // at 29218 and 29274 and ends at 29339].
        if let Some(face) = m.face {
            let want = V2::new(face.x - pos.x, face.y - pos.y);
            let err = curve::heading_change(fwd, want) as f32;
            let off = !(want.x == 0.0 && want.y == 0.0) && err.abs() > 1f32.to_radians();
            if !m.armed && off {
                m.armed = true;
                m.status |= bits::MOVING;
                // With the FSM run the request goes out in the arming quant,
                // as a walk's does, and the FSM's next quant takes it [R
                // fight13-38644: the boss ogre arms at 29092 ms,
                // `pose_to_walk` shows at 29157, `walk` and the first turn
                // at 29218; av2e-30656: 0x4203d0 asks in a walk's arming
                // quant, 128725 ms, the hero's `from_default` at 128788].
                if fsm && legs_idle {
                    self.idle = -1.0;
                    self.requested = true;
                }
                return (pos, fwd);
            }
            if m.armed && legs_idle {
                self.idle = -1.0;
                self.requested = true;
                return (pos, fwd);
            }
            if !off {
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
        }
        if m.wait > 0 {
            m.wait -= 1;
            return (pos, fwd);
        }
        // Legs out of their move state: MoveStep only requests 'move'
        // (notify 0x36) this quant, and `can_move` is back the quant after
        // next.
        if legs_idle {
            // With the FSM run, `can_move` itself holds the legs; the
            // request (0x4203d0, here in the arming quant as the game's) is
            // taken by the FSM's next quant [R av2e-30656: the panicking
            // hero asks at 128725 and 128788 ms, `from_default` 128788,
            // `coward_walk`, `can_move` and the first step 128851].
            m.wait = if fsm { 0 } else { 1 };
            self.idle = -1.0;
            self.requested = true;
            return (pos, fwd);
        }
        let tan = ctl.tangent(&m.segs);
        let err = curve::heading_change(fwd, tan) as f32;
        if ctl.seg == 0 && ctl.t == 0.0 && err.abs() > turn {
            // [I] the game decides the pause on the next quant's turn; the
            // port with this quant's (the deltas differ by a few ms).
            // The turn that ends puts the walk back to phase 0 (MoveStep
            // 0x4bbbc0 after RotateStep 0x4bbaf0), whose quant (the pause)
            // arms it without a step and clears repathCount +0x88 [O; R
            // fight13-38644: the peasant repathed at 6931 ms, blocked again
            // at (46.76, 28.07) after its turn, escapes with count 1,
            // `(2, 5)`, at 7211 ms].
            if err.abs() - turn <= turn {
                m.wait = 1;
                m.repaths = 0;
            }
            return (pos, rotate(fwd, err.clamp(-turn, turn)));
        }
        let look = |la: &Option<Lookahead>, segs: &[Seg], ctl: &Controller| la.as_ref().map_or_else(|| ctl.position(segs), |l| l.point(ctl.seg, ctl.t));
        if ctl.seg == 0 && ctl.t == 0.0 {
            m.start_blocked = blocked(look(&m.look, &m.segs, ctl));
        }
        let side = V2::new(-fwd.y, fwd.x);
        let s = curve::follow_step(ctl, &m.segs, self.foot.cur_speed, delta, normal, fwd, side, self.offset);
        // m2PathUseObstaclesCheck (0xabee70, 1): the path point the
        // controller now stands for (0x41f040) is tested with
        // IsPositionBlocked; blocked, the unit is not placed and the next
        // quant repaths (0x4baa50); not on a path that starts blocked
        // [O]. The point is the polyline's ([`Lookahead`]), not the
        // curve's.
        if !m.start_blocked && blocked(look(&m.look, &m.segs, ctl)) {
            m.repaths += 1;
            m.repath_due = true;
            return (pos, fwd);
        }
        m.repaths = 0;
        self.moving = true;
        // Arrival (0x4bbbc0): arriveRadius above 0.1 and the unit, as
        // placed, strictly inside it around `dest` [O].
        let arrived = m.stop_dist > 0.1
            && m.dest.is_some_and(|d| {
                let (dx, dy) = (s.pos.x - d.x, s.pos.y - d.y);
                dx * dx + dy * dy < m.stop_dist * m.stop_dist
            });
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
    let (s, c) = libm::sincosf(a);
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
    /// The walker's network ([`NETWORKS`] index): its profile prices the
    /// areas met.
    pub net: usize,
}

/// 0x101aed40: the passage walk's mean step (m).
pub const PASSAGE_STEP: f32 = 0.5;

impl Passage<'_> {
    /// The walker's tables (eProfile +0xa0 by the cell's class, +0x60 by its
    /// slope level).
    pub fn tables(p: &m2_sim::pather::Profile) -> CostTables {
        CostTables { a: p.terrain, b: p.slope }
    }

    /// The whole trajectory's cost reaches 100000. Each step's areas are
    /// those met by the capsule from the last point to the new one with the
    /// profile's radius (`eAreaCostIntegrator`, scene 0x100ef220 /
    /// 0x100eec10: an `eCapsuleGeneric` of the handle profile's +4) [O, REA
    /// decompile; R q15-13-33936: the castle peasant's walk to the door
    /// stops 5 cm short of it, 0.63 m from the castle's outline].
    pub fn blocked(&mut self, nav: &Nav, t: &Traj) -> bool {
        let r = Nav::radius(self.net);
        let (cost, _) = m2_sim::cost::passage(self.grid, &self.tabs, t, 0.0, 1.0, PASSAGE_STEP, self.rng, |a, b| nav.swept_area_cost(self.net, a, b, r) as f64);
        cost >= m2_sim::cost::BLOCKED
    }
}

impl Nav {
    /// The cost of the entity areas (`xSpatial::eArea::Intersect` of the
    /// step's segment, scene 0x100eec10) a step from `a` to `b` meets for a walker of
    /// network `k`: the dearest area's class cost in its profile
    /// (`eProfile::ObstacleCost` 0x1005f2a0 from PassageCost 0x100ee9f0)
    /// [O], read off the obstacle the area made in that network (100000
    /// for every class met, [`class_cost`]). [I: the areas are the outlines the obstacles came from,
    /// rounded corners left out; units' areas are not kept, and the walker
    /// is never in the handle in the shipped game (docs/simulation.md), so
    /// no area is skipped as its own; the dearest, not the sum, of several
    /// met at one step.]
    pub fn area_cost(&self, k: usize, a: V2, b: V2) -> f32 {
        self.swept_area_cost(k, a, b, 0.0)
    }

    /// [`Self::area_cost`] for a segment swept by a circle of radius `r`
    /// (the capsule `eLinearPath::EvaluateCost` 0x100ef550 intersects with
    /// the path storage's areas, r the walker profile's radius) [O, REA
    /// decompile].
    pub fn swept_area_cost(&self, k: usize, a: V2, b: V2, r: f32) -> f32 {
        let Some(net) = &self.net else { return 0.0 };
        let (lo, hi) = (V2::new(a.x.min(b.x) - r, a.y.min(b.y) - r), V2::new(a.x.max(b.x) + r, a.y.max(b.y) + r));
        let cell = |v: f32, o: f32, n: usize| (((v - o) / net.size).floor() as i64).clamp(0, n as i64 - 1) as usize;
        let mut best = 0.0f32;
        let (x0, x1) = (cell(lo.x, net.origin.x, net.nx), cell(hi.x, net.origin.x, net.nx));
        let (y0, y1) = (cell(lo.y, net.origin.y, net.ny), cell(hi.y, net.origin.y, net.ny));
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &o in &net.blocks[y * net.nx + x].obstacles {
                    if let Some(poly) = self.areas.get(&(o as u32)) {
                        if segment_meets_polygon(a, b, poly) || (r > 0.0 && segment_polygon_dist2(a, b, poly) < r as f64 * r as f64) {
                            let c = self.area_class_cost(k, o as u32);
                            if c >= BLOCKED {
                                return c;
                            }
                            best = best.max(c);
                        }
                    }
                }
            }
        }
        best
    }

    /// The cost in network `k` of the obstacle "medium" obstacle `o` made.
    fn area_class_cost(&self, k: usize, o: u32) -> f32 {
        let first = |n: &Network, i: u32| n.obstacles.get(i as usize).and_then(|ob| ob.costs.first().copied()).unwrap_or(0.0);
        if k == MEDIUM {
            return self.net.as_ref().map_or(0.0, |n| first(n, o));
        }
        let s = if k < MEDIUM { k } else { k - 1 };
        let Some(sh) = self.shadow.get(s) else { return self.net.as_ref().map_or(0.0, |n| first(n, o)) };
        sh.links.get(&o).map_or(0.0, |&j| first(&sh.net, j))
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

/// The squared distance between segment ab and a polygon's edges.
fn segment_polygon_dist2(a: V2, b: V2, poly: &[V2]) -> f64 {
    let pt_seg = |p: V2, c: V2, d: V2| {
        let (ex, ey) = (d.x as f64 - c.x as f64, d.y as f64 - c.y as f64);
        let (px, py) = (p.x as f64 - c.x as f64, p.y as f64 - c.y as f64);
        let l2 = ex * ex + ey * ey;
        let t = if l2 > 0.0 { ((px * ex + py * ey) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (qx, qy) = (px - t * ex, py - t * ey);
        qx * qx + qy * qy
    };
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (c, d) = (poly[i], poly[(i + 1) % n]);
            pt_seg(a, c, d).min(pt_seg(b, c, d)).min(pt_seg(c, a, b)).min(pt_seg(d, a, b))
        })
        .fold(f64::INFINITY, f64::min)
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
        Outline { name: String::new(), radius: 0.0, verts: vec![V2::new(cx - h, cy - h), V2::new(cx + h, cy - h), V2::new(cx + h, cy + h), V2::new(cx - h, cy + h)], class: m2_sim::pather::obstacle::NO_PASS }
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
        let (nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[square(50.0, 50.0, 10.0)], &[], None, &mut rng);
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
        Outline { name: "obstacle_l0_1".into(), radius: 0.0, verts: vec![V2::new(cx - 2.0, -5.0), V2::new(cx + 2.0, -5.0), V2::new(cx + 2.0, 80.0), V2::new(cx - 2.0, 80.0)], class: m2_sim::pather::obstacle::NO_PASS }
    }

    fn length(p: &[V2]) -> f32 {
        p.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    #[test]
    fn raised_and_removed_obstacles_change_paths() {
        let mut rng = Lcg::new(7);
        let (mut nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[], &[], None, &mut rng);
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
        let (mut nav, _) = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[], &[], None, &mut rng);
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
        assert_eq!(Outline { name: "obstacle_l12_3".into(), radius: 0.0, verts: vec![], class: 0 }.level(), Some(12));
        assert_eq!(Outline { name: "obstacle".into(), radius: 0.0, verts: vec![], class: 0 }.level(), None);
    }

    #[test]
    fn a_unit_walks_to_its_destination() {
        let nav = Nav::none([0.0, 0.0, 100.0, 100.0]);
        let mut m = Motion::new(FootMover::new([3.0, 3.0, 1.5], 300.0, 2.0, true));
        let (mut pos, mut fwd) = (V2::new(10.0, 10.0), V2::new(1.0, 0.0));
        let h = m.walk(&nav, pos, fwd, V2::new(20.0, 10.0), -1.0, true, None);
        for _ in 0..200 {
            (pos, fwd) = m.step(pos, fwd, 0.05, (0.0, 0.0), None, |_| false);
        }
        assert_ne!(m.status(h) & bits::DONE, 0);
        assert!(dist(pos, V2::new(20.0, 10.0)) < 0.01, "{pos:?}");
        let _ = fwd;
    }

    /// 0x41f040's point: the polyline's start at (0, 0), its end at the last
    /// segment's end, and on the polyline (not the curve) in between; legs
    /// share [0, 1] by length.
    #[test]
    fn the_lookahead_point_is_on_the_polyline() {
        let pts = vec![V2::new(0.0, 0.0), V2::new(10.0, 0.0), V2::new(10.0, 10.0)];
        let mut b = CurveBuilder::new(pts.clone(), 1.0, 2.0);
        b.build_rotors();
        b.clean_rotors();
        let mut segs = curve::create(&b);
        curve::build(&mut segs);
        let l = Lookahead::new(&pts, &segs);
        assert_eq!(l.legs, vec![[0.0, 0.5], [0.5, 1.0]]);
        assert_eq!(l.point(0, 0.0), pts[0]);
        assert_eq!(l.point(segs.len() - 1, 1.0), pts[2]);
        let mut ctl = Controller::new(&segs);
        let mut off = 0.0f32;
        while !ctl.is_end(&segs) {
            ctl.move_to_end(&segs, 0.25);
            let p = l.point(ctl.seg, ctl.t);
            assert!(p.y.abs() < 1e-4 || (p.x - 10.0).abs() < 1e-4, "{p:?} off the polyline");
            let c = ctl.position(&segs);
            off = off.max(dist(p, c));
        }
        assert!(off > 0.1, "the curve cuts the corner, the polyline does not");
    }

    /// A move without the tables (a save below STATE_VERSION 43) tests the
    /// curve's point and still walks to its end.
    #[test]
    fn a_move_without_the_lookahead_still_walks() {
        let nav = Nav::none([0.0, 0.0, 100.0, 100.0]);
        let mut m = Motion::new(FootMover::new([3.0, 3.0, 1.5], 300.0, 2.0, true));
        let (mut pos, mut fwd) = (V2::new(10.0, 10.0), V2::new(1.0, 0.0));
        let h = m.walk(&nav, pos, fwd, V2::new(20.0, 10.0), -1.0, true, None);
        assert!(m.cur.as_ref().unwrap().look.is_some(), "a new path has its tables");
        m.cur.as_mut().unwrap().look = None;
        for _ in 0..200 {
            (pos, fwd) = m.step(pos, fwd, 0.05, (0.0, 0.0), None, |_| false);
        }
        assert_ne!(m.status(h) & bits::DONE, 0);
        assert!(dist(pos, V2::new(20.0, 10.0)) < 0.01, "{pos:?}");
    }
}
