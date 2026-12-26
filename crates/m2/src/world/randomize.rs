//! The RandomizationManager (static info 0xa0f424, ctor 0x41ca90): with the
//! randomizer mode on (the menu's `but_random` box, the multiplayer
//! session's mode; [`World::randomization`]), RandomizeALL 0x41c960 runs
//! once as the mission starts (handler 0x41ca30 on event 0x331e, when the
//! mode is on and the game is not the editor, `the_exref +0x504`) [O]:
//!
//! 1. 0x41b3f0: every `super_randomizable` entity gets
//!    `m2SuperRandomizerMinValue + rand(|Max − Min| + 1)` copies of its raw
//!    around it ([`SUPER_NEAR`]..[`SUPER_FAR`]), with its tags.
//! 2. 0x41bfd0: every `randomizable` entity moves to a place
//!    [`MOVE_NEAR`]..[`MOVE_FAR`] from where it stood (0x41b1c0:
//!    `SetPlacement`, then the building's built handler 0x547850 again).
//! 3. 0x41c110: every helper zone named `N@name` (in the `.mi` order) is
//!    tried at up to 5 places: it stays where it is tried while it is not
//!    within [`ZONE_SPACING`] of an `@` zone (its own first place counts,
//!    so the first try always fails) and, a `@temple` zone, not within
//!    [`TEMPLE_TO_CASTLE`] of the player's castle; a failed try puts it at
//!    a new place for the raw `castle` of the player's kingdom
//!    [`ZONES_NEAR`]..[`ZONES_FAR`] from the last. Where it passes, a circle
//!    of [`NO_BUILD_PROBE`] there must not intersect a
//!    `prohibited_buildings_zones` polygon, or the zone stays; otherwise it
//!    moves (0x41b6d0), unless the `.mi` lists it as a
//!    `{"randomization_manager" {prohibited_zone ...}}`. A move carries the
//!    place markers and farm or goblin props within [`DRAG_RADIUS`] of the
//!    old centre along and deletes the trees within the zone's radius + 3
//!    of the new one. Without a castle of the player's kingdom (0x63ea50)
//!    no zone moves.
//!
//! It draws from the synced randomizer (0x41c960 points `xRnd::randomizer`
//! at `synced` around the three) and finally sets the mode flag (+0x3c) that
//! the `Randomization` term reads.
//!
//! A place (0x411cc0) is a disc point (0x411bd0 over 0x411dd0) between the
//! two radii and inside the map clipper, then the building place finder run
//! at once from there (0x685370: remoutness 5, the entity's nationality,
//! queue A, probe turned 15°).

use super::{spawn::SpawnAdapter, Id, World};
use m2_game::buildings::spawn::{exec::ExecRef, finder::PlaceArgs};
use m2_game::tasks::geom::disc_point;
use m2_sim::loco::V2;

/// `randomizable` (entity flag tag 0xa0ebb0, string 0x88185c).
pub const FLAG_MOVE: u8 = 1;
/// `super_randomizable` (0xa0ebb4, string 0x88186c).
pub const FLAG_COPY: u8 = 2;

/// `m2RandomizerNearRadius` / `m2RandomizerFarRadius` (getters 0x411720 /
/// 0x411760; interface/cs/m2gameconst.con sets 30 / 60).
pub const MOVE_NEAR: f32 = 30.0;
pub const MOVE_FAR: f32 = 60.0;
/// `m2SuperRandomizerMinValue` / `MaxValue` (0x411860 / 0x411890; 0 / 5).
pub const SUPER_MIN: i32 = 0;
pub const SUPER_MAX: i32 = 5;
/// `m2SuperRandomizerNearRadius` / `FarRadius` (0x4118c0 / 0x411900; 10 / 200).
pub const SUPER_NEAR: f32 = 10.0;
pub const SUPER_FAR: f32 = 200.0;

/// The finder arguments of 0x411cc0's call 0x685370.
const REMOUTNESS: f32 = 5.0;
const RAND_TURN: f32 = 15.0;

/// The randomizer bits of an entity's `{flags ...}` names.
pub fn flag_bits<'a>(names: impl Iterator<Item = &'a str>) -> u8 {
    names
        .map(|n| match n.to_ascii_lowercase().as_str() {
            "randomizable" => FLAG_MOVE,
            "super_randomizable" => FLAG_COPY,
            _ => 0,
        })
        .fold(0, |a, b| a | b)
}

/// 0x411bd0: a point between `near` and `far` from `pos` inside `clip`
/// ([x0, y0, x1, y1], open bounds), from disc points of radius `far`
/// (two synced draws a try); `pos` itself when the radii are equal
/// (within 1e-5).
pub fn ring_place(rng: &mut m2_sim::num::Lcg, pos: (f32, f32), near: f32, far: f32, clip: [f32; 4]) -> (f32, f32) {
    if ((near as f64) - (far as f64)).abs() < 1e-5f32 as f64 {
        return pos;
    }
    // The game tries until one fits; a cap keeps an impossible ring (a map
    // smaller than `near`) from hanging the port [I].
    for _ in 0..100_000 {
        let p = disc_point(rng, pos, far);
        if p.0 <= clip[0] || p.1 <= clip[1] || clip[2] <= p.0 || clip[3] <= p.1 {
            continue;
        }
        let (dx, dy) = (p.0 as f64 - pos.0 as f64, p.1 as f64 - pos.1 as f64);
        let d = (dx * dx + dy * dy).sqrt();
        if (near as f64) < d && d < far as f64 {
            return p;
        }
    }
    pos
}

impl World {
    /// RandomizeALL 0x41c960, once at a new mission's start when the
    /// randomizer mode is on (nothing otherwise, and not after a load).
    pub fn randomize_all(&mut self) {
        if !self.randomization {
            return;
        }
        let flagged: Vec<(Id, u8)> = self.rnd_flags.clone();
        // 0x41b3f0 first, then 0x41bfd0, each over the building observer
        // list (0xacad98 +0x38) in its order: load order [O, R obs-40308].
        for &(id, f) in &flagged {
            if f & FLAG_COPY != 0 {
                self.randomize_copies(id);
            }
        }
        // 0x41bfd0.
        for &(id, f) in &flagged {
            if f & FLAG_MOVE != 0 {
                self.randomize_move(id);
            }
        }
        // 0x41c110.
        self.randomize_zones();
    }

    /// 0x411cc0: a place for a building of `raw` of kingdom `k` between
    /// `near` and `far` from `pos`.
    fn randomizer_place(&mut self, owner: Id, raw: &str, k: Option<usize>, pos: V2, near: f32, far: f32) -> V2 {
        let clip = self.clip_world;
        let (x, y) = ring_place(&mut self.rng, (pos.x, pos.y), near, far, clip);
        let mut finder = std::mem::take(&mut self.finder);
        let fs = self.finder_settings;
        let (mut rng, mut rng_std) = (self.rng, self.rng_std);
        let p = {
            let mut sw = SpawnAdapter { w: self };
            let kingdom = super::spawn::kid(k);
            let args = PlaceArgs { raw, origin: [x, y, 1.0], remoutness: REMOUTNESS, callback: ExecRef { owner: owner as _, global: false, index: 0 }, kingdom, alt: false, rand_turn: RAND_TURN };
            finder.place_now(args, &fs, &mut rng, &mut rng_std, &mut sw)
        };
        self.rng = rng;
        self.rng_std = rng_std;
        self.finder = finder;
        V2::new(p[0], p[1])
    }

    /// One super_randomizable entity's copies (0x41b3f0).
    pub(super) fn randomize_copies(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let (raw, k, pos, tags) = (e.def.name.clone(), e.kingdom, e.pos, e.tags.clone());
        let span = (SUPER_MAX - SUPER_MIN).unsigned_abs() + 1;
        let extra = if span == 0 { 0 } else { (self.rng.next_raw() >> 8) % span };
        let n = SUPER_MIN + extra as i32;
        for _ in 0..n.max(0) {
            let p = self.randomizer_place(id, &raw, k, pos, SUPER_NEAR, SUPER_FAR);
            // The copy's creation draws around what spawn_building_at
            // makes (grass, trees) [R copyspawn run 18252, every copy]:
            // first the render side's two (eSprite::MakeInstance 0x10014db0
            // and the animation phase 0x100134f0), then after the trees one
            // per FXAttachment `defaults` effect (0x71bcc0). The two
            // Building quants around the health set 0x56d260 (0x41b5a2..
            // 0x41b627) see the copy go from its starting 10 % to full
            // health and make the piece direction's three draws (0x542f80).
            self.rng.next_raw();
            self.rng.next_raw();
            // eSpawn with a position only: unturned [I: forward +x].
            if let Some(c) = self.spawn_building_at(&raw, p, V2::new(1.0, 0.0), k) {
                let fx = self.ents.get(&c).map_or(0, |e| e.def.fx_defaults);
                for _ in 0..fx + 3 {
                    self.rng.next_raw();
                }
                if let Some(c) = self.ents.get_mut(&c) {
                    c.tags = tags.clone();
                }
            }
        }
    }

    /// One randomizable entity moved (0x41bfd0, 0x41b1c0).
    pub(super) fn randomize_move(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let (raw, k, old) = (e.def.name.clone(), e.kingdom, e.pos);
        let p = self.randomizer_place(id, &raw, k, old, MOVE_NEAR, MOVE_FAR);
        let z = self.ground(p);
        let Some(e) = self.ents.get_mut(&id) else { return };
        let d = V2::new(p.x - old.x, p.y - old.y);
        e.pos = p;
        e.z = z;
        e.door = e.door.map(|q| V2::new(q.x + d.x, q.y + d.y));
        e.approach = e.approach.map(|q| V2::new(q.x + d.x, q.y + d.y));
        // Drawn with the units from now on, its static draws hidden
        // (game::hide_ruins), like a building raised in play.
        e.spawned = true;
        self.put_down_again(id);
    }

    /// SetPlacement of a moved building (0x41b1c0): two draws, then the
    /// trees it fells and the ground and grass under its build area
    /// (0x54e8b0). [R rnd-3120: each of the 16 moves draws 2 + the grass
    /// margin at its new place + 4 per tree felled + a first-felled tree
    /// kind's trunk random points between its pick and the next.]
    pub(super) fn put_down_again(&mut self, id: Id) {
        self.rng.next_raw();
        self.rng.next_raw();
        // The trees fall before the grass margin is cleared: with the
        // falls' physics start (trunk random points) only this order gives
        // the imp move's 352 draws of rnd-3120 (the other order 355) [R].
        self.fell(id);
        self.flatten_ground(id);
        self.raise_obstacles(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_sim::num::Lcg;

    #[test]
    fn randomizer_flags() {
        assert_eq!(flag_bits(["randomizable"].into_iter()), FLAG_MOVE);
        assert_eq!(flag_bits(["Super_Randomizable", "x"].into_iter()), FLAG_COPY);
        assert_eq!(flag_bits(["randomizible_clone"].into_iter()), 0);
    }

    /// 0x411bd0: inside the ring and the clipper; equal radii keep the point.
    #[test]
    fn randomizer_ring_place() {
        let mut rng = Lcg::new(5);
        let clip = [-100.0, -100.0, 100.0, 100.0];
        for _ in 0..200 {
            let p = ring_place(&mut rng, (80.0, 0.0), 30.0, 60.0, clip);
            let d = ((p.0 - 80.0).powi(2) + p.1.powi(2)).sqrt();
            assert!(d > 30.0 && d < 60.0 && p.0 < 100.0, "{p:?} {d}");
        }
        let c = rng.counter;
        assert_eq!(ring_place(&mut rng, (1.0, 2.0), 7.0, 7.0, clip), (1.0, 2.0));
        assert_eq!(rng.counter, c);
    }
}

/// `m2ZonesRandomizerNearRadius` / `FarRadius` (0x411940 / 0x411980; 10 / 200).
pub const ZONES_NEAR: f32 = 10.0;
pub const ZONES_FAR: f32 = 200.0;
/// `m2TempleZoneMinimalDistanceToCastle` (0x4119c0 reads 0xa0eb7c; 60).
pub const TEMPLE_TO_CASTLE: f32 = 60.0;
/// An `@` zone closer than this to the tried place fails it (f32 0x882b6c).
pub const ZONE_SPACING: f32 = 50.0;
/// Radius of the circle tested against the no-build polygons (f32 0x87ff78).
pub const NO_BUILD_PROBE: f32 = 10.0;
/// 0x41b6d0: props within this of the old centre move with the zone.
pub const DRAG_RADIUS: f32 = 12.0;
/// 0x41b6d0: trees within the zone radius plus this of the new centre go.
pub const TREE_MARGIN: f32 = 3.0;
/// Tries per zone (0x41c81d `cmp edi, 5`).
pub const ZONE_TRIES: u32 = 5;
/// The raws 0x41b6d0 carries along (its 21-entry table at 0xa0f1b0).
pub const DRAGGED: [&str; 21] = [
    "farmery_fence_02",
    "farmery_barrel_01",
    "farmery_barrel_02",
    "farmery_cart_01",
    "farmery_signpost",
    "stamp_tp",
    "place_tradepost",
    "place_temple",
    "farmery_fence_01",
    "farmery_cart_02",
    "goblin_fence_10",
    "goblin_fence_09",
    "goblin_fence_08",
    "goblin_fence_07",
    "goblin_fence_06",
    "goblin_fence_05",
    "goblin_fence_04",
    "goblin_fence_03",
    "goblin_fence_02",
    "goblin_fence_01",
    "goblin_barrel_brk",
];

/// One zone the randomizer moved: centres with z, the land altitude under
/// them (ePointed::OnPosition 0x100e06e0, called on a position load and on
/// every move, sets z to `LandAltitude` (x, y) unless the scene mode
/// 0x101b1824 is 2 [O, scene.dll]).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct ZoneMove {
    pub id: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = |i: usize| a[i] as f64 - b[i] as f64;
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}

/// A circle overlaps a polygon: 0x41d170 dispatches on the two shapes'
/// types to geometry.dll's `Intersecting(ePolygon2, eSphereGeneric<Vec2>)`
/// (0x10019540): the distance from the centre to the polygon (0x1001e2c0:
/// the nearest vertex or edge by a feature walk; to an edge the signed line
/// distance, so negative inside a convex polygon) at most the circle's
/// radius plus the polygon's own (+0; 0 for the `.mi` polygons [I]) [O].
pub fn circle_hits_poly(c: V2, r: f32, poly: &[V2]) -> bool {
    let n = poly.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > c.y) != (b.y > c.y) && c.x < (b.x - a.x) * (c.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let l2 = ex * ex + ey * ey;
        let t = if l2 > 0.0 { (((c.x - a.x) * ex + (c.y - a.y) * ey) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (px, py) = (a.x + ex * t - c.x, a.y + ey * t - c.y);
        if px * px + py * py <= r * r {
            return true;
        }
    }
    inside
}

/// Two oriented boxes meet (separating axes; `ax` unit axes, half sizes
/// along the axis and across it).
pub fn obb_hits_obb(c1: V2, a1: V2, h1: [f32; 2], c2: V2, a2: V2, h2: [f32; 2]) -> bool {
    let n = |a: V2| {
        let l = (a.x * a.x + a.y * a.y).sqrt();
        if l > 1e-6 { V2::new(a.x / l, a.y / l) } else { V2::new(1.0, 0.0) }
    };
    let (a1, a2) = (n(a1), n(a2));
    let axes1 = [a1, V2::new(-a1.y, a1.x)];
    let axes2 = [a2, V2::new(-a2.y, a2.x)];
    let d = V2::new(c2.x - c1.x, c2.y - c1.y);
    let dot = |u: V2, v: V2| u.x * v.x + u.y * v.y;
    for l in axes1.iter().chain(axes2.iter()) {
        let r1 = h1[0] * dot(axes1[0], *l).abs() + h1[1] * dot(axes1[1], *l).abs();
        let r2 = h2[0] * dot(axes2[0], *l).abs() + h2[1] * dot(axes2[1], *l).abs();
        if dot(d, *l).abs() > r1 + r2 {
            return false;
        }
    }
    true
}

/// An oriented box meets a disc (the nearest box point within `r`).
pub fn obb_hits_disc(c: V2, ax: V2, half: [f32; 2], p: V2, r: f32) -> bool {
    let l = (ax.x * ax.x + ax.y * ax.y).sqrt();
    let ax = if l > 1e-6 { V2::new(ax.x / l, ax.y / l) } else { V2::new(1.0, 0.0) };
    let (dx, dy) = (p.x - c.x, p.y - c.y);
    let u = (dx * ax.x + dy * ax.y).abs() - half[0];
    let v = (-dx * ax.y + dy * ax.x).abs() - half[1];
    let (u, v) = (u.max(0.0), v.max(0.0));
    u * u + v * v < r * r
}

impl World {
    /// A zone's centre with z (the land altitude there, see [`ZoneMove`]).
    fn zone_at(&self, id: &str) -> Option<[f32; 3]> {
        if let Some(m) = self.rnd_zone_moves.iter().rev().find(|m| m.id == id) {
            return Some(m.to);
        }
        self.zones.get(id).map(|z| [z.center.x, z.center.y, self.ground(z.center)])
    }

    /// 0x41c110.
    pub(super) fn randomize_zones(&mut self) {
        let Some(pk) = self.player else { return };
        // 0x63ea50: the first castle of the kingdom in the EntityNationality
        // registry (static info 0xacad98, list +0x38..+0x3c, in the order
        // entities registered) [O], which is load order [R obs-40308]; the
        // port takes the first by id [I: the same for one castle a kingdom].
        let Some(castle) = self.ents.values().find(|e| e.alive && e.kingdom == Some(pk) && e.has_class("castle")).map(|e| (e.id, [e.pos.x, e.pos.y, e.z])) else { return };
        let order = self.zone_order.clone();
        for id in &order {
            let Some(at) = id.find('@') else { continue };
            let temple = &id[at + 1..] == "temple";
            let Some(mut pos) = self.zone_at(id) else { continue };
            let mut tries = 0;
            loop {
                tries += 1;
                let near = order.iter().filter(|o| o.contains('@')).filter_map(|o| self.zone_at(o)).any(|z| dist3(z, pos) < ZONE_SPACING as f64);
                let pass = !near && (!temple || dist3(castle.1, pos) >= TEMPLE_TO_CASTLE as f64);
                if pass {
                    let c = V2::new(pos[0], pos[1]);
                    if !self.no_build_polys.iter().any(|p| circle_hits_poly(c, NO_BUILD_PROBE, p)) {
                        self.move_zone(id, pos);
                    }
                    break;
                }
                let p = self.randomizer_place(castle.0, "castle", Some(pk), V2::new(pos[0], pos[1]), ZONES_NEAR, ZONES_FAR);
                pos = [p.x, p.y, self.ground(p)];
                if tries >= ZONE_TRIES {
                    break;
                }
            }
        }
    }

    /// 0x41b6d0: move zone `id` to `to`, its props along, trees there gone.
    fn move_zone(&mut self, id: &str, to: [f32; 3]) {
        if self.rnd_prohibited.iter().any(|p| p == id) {
            return;
        }
        let Some(from) = self.zone_at(id) else { return };
        let m = ZoneMove { id: id.to_owned(), from, to };
        self.apply_zone_move(&m, true);
        self.rnd_zone_moves.push(m);
    }

    /// A zone move on the world: the zone, the place markers' permits, and
    /// (`fresh`, not on a load, where the saved entities and trees have it)
    /// the carried entities and the deleted trees.
    pub fn apply_zone_move(&mut self, m: &ZoneMove, fresh: bool) {
        let d = [m.to[0] - m.from[0], m.to[1] - m.from[1], m.to[2] - m.from[2]];
        let Some(z) = self.zones.get_mut(&m.id) else { return };
        z.center = V2::new(m.to[0], m.to[1]);
        let radius = z.radius;
        let old = V2::new(m.from[0], m.from[1]);
        for p in &mut self.permits {
            if super::nav::dist(p.0, old) < DRAG_RADIUS {
                p.0 = V2::new(p.0.x + d[0], p.0.y + d[1]);
            }
        }
        if !fresh {
            return;
        }
        let ids: Vec<Id> = self.ents.keys().copied().collect();
        for i in ids {
            let e = &self.ents[&i];
            if !DRAGGED.iter().any(|r| e.def.name.eq_ignore_ascii_case(r)) || dist3([e.pos.x, e.pos.y, e.z], m.from) >= DRAG_RADIUS as f64 {
                continue;
            }
            let e = self.ents.get_mut(&i).unwrap();
            e.pos = V2::new(e.pos.x + d[0], e.pos.y + d[1]);
            e.z += d[2];
            e.door = e.door.map(|q| V2::new(q.x + d[0], q.y + d[1]));
            e.approach = e.approach.map(|q| V2::new(q.x + d[0], q.y + d[1]));
            e.spawned = true;
            self.raise_obstacles(i);
        }
        // xEntity::Delete of the trees: gone at once (a fall already over).
        let now = self.now();
        let c = V2::new(m.to[0], m.to[1]);
        for k in 0..self.trees.len() {
            let (t, p) = self.trees[k];
            if super::nav::dist(p, c) < radius + TREE_MARGIN {
                self.felled.insert(t, super::Fall { at_ms: now - m2_game::buildings::spawn::effects::TREE_FADE_MS, spin: [0.0, 0.0] });
            }
        }
    }
}

#[cfg(test)]
mod zone_tests {
    use super::*;

    #[test]
    fn randomizer_circle_poly() {
        let sq = [V2::new(0.0, 0.0), V2::new(10.0, 0.0), V2::new(10.0, 10.0), V2::new(0.0, 10.0)];
        assert!(circle_hits_poly(V2::new(5.0, 5.0), 1.0, &sq));
        assert!(circle_hits_poly(V2::new(-0.5, 5.0), 1.0, &sq));
        assert!(!circle_hits_poly(V2::new(-2.0, 5.0), 1.0, &sq));
    }
}
