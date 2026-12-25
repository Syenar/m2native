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
//! 3. 0x41c110: the `N@name` helper zones move (the castle's raw placed
//!    near them, up to 5 tries, not into the `.mi`'s
//!    `{"randomization_manager" {prohibited_zone ...}}`). Not ported [I]:
//!    see docs/gaps.md.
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
        let flagged: Vec<(Id, u8)> = self.rnd_flags.iter().map(|(i, f)| (*i, *f)).collect();
        // 0x41b3f0 first, over the entity list in its order [I: by id].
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
    fn randomize_copies(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let (raw, k, pos, tags) = (e.def.name.clone(), e.kingdom, e.pos, e.tags.clone());
        let span = (SUPER_MAX - SUPER_MIN).unsigned_abs() + 1;
        let extra = if span == 0 { 0 } else { (self.rng.next_raw() >> 8) % span };
        let n = SUPER_MIN + extra as i32;
        for _ in 0..n.max(0) {
            let p = self.randomizer_place(id, &raw, k, pos, SUPER_NEAR, SUPER_FAR);
            // eSpawn with a position only: unturned [I: forward +x].
            if let Some(c) = self.spawn_building_at(&raw, p, V2::new(1.0, 0.0), k) {
                if let Some(c) = self.ents.get_mut(&c) {
                    c.tags = tags.clone();
                }
            }
        }
    }

    /// One randomizable entity moved (0x41bfd0, 0x41b1c0).
    fn randomize_move(&mut self, id: Id) {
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
