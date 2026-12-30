//! Fighting: action choice, swings timed by the attack clips, ComputeHit /
//! ApplyHit with defence, experience and level ups, missiles, perks and
//! healing at rest. The formulas are m2_sim::combat and m2_game::combat
//! (docs/simulation.md §4); this module only sequences them.

use m2_game::combat::{choose, rest_heal, score, Alignment, Effect, Perks};
use m2_game::items::Item;
use m2_sim::combat::{compute_hit, Health, Level, Rpg, Stats};

use super::defs::DefData;
use super::{Event, Id, World};

/// `m2LevelUpSpeed` as the shipped interface/cs/m2gameconst.con sets it
/// (the code default at 0xac05cc is 1).
pub const LEVEL_UP_SPEED: f32 = 6.0;

/// BuildHits keeps at most 30 hits (StackArray<30>, 0x4a2960).
pub const MAX_HITS: usize = 30;
/// The ActionManager's pet list (StackArray<10>).
pub const MAX_PETS: usize = 10;

/// `m2Building_CanBeAttacked` (0xacb1cc; 30 in code, 12 in the shipped .con).
pub const BUILDING_CAN_BE_ATTACKED: f32 = 12.0;

/// A swing in progress: the action, when its `ATTACK` frame comes and when
/// the clip ends.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Swing {
    pub action: usize,
    pub target: Id,
    pub hit_at: i64,
    pub end_at: i64,
    /// The clip duration ComputeHit reads for the experience.
    pub duration: f64,
    pub hit_done: bool,
    /// A swing the Attacker started: its AnimationsFSM state's time, so
    /// the hit and the end are timed on the clip and not on the clock.
    /// Saved after the entities (STATE_VERSION 47, [`World::swing_extras`]).
    #[serde(skip)]
    pub fsm: Option<SwingFsm>,
}

/// The FSM time of an Attacker's swing ([`World::swing_anim`]).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct SwingFsm {
    /// The attack state's `{pose}` blend still running, its length (s):
    /// the clip is picked once `time` reaches it (`hit_at` and `end_at`
    /// are `i64::MAX` until then).
    pub blend: Option<f32>,
    /// Seconds into the blend, else into the clip: the sum of the quants'
    /// deltas, the one it started in included. The clock advances by the
    /// truncated delta, so the clip runs ahead of it [R fight13-38644: the
    /// ogre's blow at 110.67 frames (30 fps) at 33143 ms, 3678 ms after
    /// its clock origin].
    pub time: f32,
    /// The clip's `ATTACK` frame (s).
    pub hit: f32,
    /// The time of the clip's last frame, `(frames - 1) / (fps × speed)`:
    /// the animator stops a clip past it at the start of the next quant.
    pub last: f32,
}

/// A missile in flight (the `Game::Missile` extender, ctor 0x723de0,
/// setup 0x723ca0 / 0x723420, quant 0x7234d0): it flies at the action's
/// `missile_velocity` (parser 0x4a6590 +0x18, default 13) towards the
/// flight target `to`, re-aiming every quant, and its hit is applied when
/// it lands. One record per hit: the hits of one Execute share the flight.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Missile {
    pub attacker: Id,
    /// Who the hit applies to.
    pub target: Id,
    /// What the missile flies at (the action's target, 0x4a3280).
    pub to: Id,
    pub action: usize,
    pub duration: f64,
    /// The quant time it was sent (tells apart missiles of one shooter).
    pub born: i64,
    /// +0x18 start point, the entity position, +0x24 aim point.
    pub start: [f32; 3],
    pub pos: [f32; 3],
    pub aim: [f32; 3],
    /// +0x1740 velocity, m/s.
    pub speed: f32,
}

/// [I] Fitted, for shooters without a `p_missile` bone (the game would
/// spawn no missile, 0x4a3280) and for buildings (their bones, 0x4a2330,
/// are not ported): the missile starts this far from the shooter towards
/// the aim, [`MISSILE_START_HEIGHT`] up.
pub const MISSILE_START_AHEAD: f32 = 1.0;
/// The missile height limit DAT_00a0b84c (200.0; REA read_bytes
/// ev_91f290fb85bc02617a07af6b84a6a036af209955ea0fb3dee2e9a6cd942eaa2d) [O].
pub const MISSILE_MAX_Z: f32 = 200.0;
/// DAT_00a0b850 (1e-10): a shorter step vector uses the default direction [O].
pub const MISSILE_EPS: f32 = 1e-10;
/// [I] The start height above the shooter's feet and the aim height above
/// the target's (the game aims at `chest_fx_point`, 0x52b9d0).
pub const MISSILE_START_HEIGHT: f32 = 1.5;
pub const MISSILE_AIM_HEIGHT: f32 = 1.0;

impl Missile {
    /// The arc of 0x723420: `k = 0.01 · d2^0.04` and
    /// `slope = (k · d2 + Δz) / √d2`, `d2` the squared ground distance from
    /// the start to the aim.
    pub fn arc(start: [f32; 3], aim: [f32; 3]) -> (f32, f32) {
        let (dx, dy) = (aim[0] - start[0], aim[1] - start[1]);
        let d2 = dx * dx + dy * dy;
        let k = (0.01 * libm::pow(d2 as f64, 0.04)) as f32;
        let slope = if d2 > 0.0 { (k * d2 + aim[2] - start[2]) / d2.sqrt() } else { 0.0 };
        (k, slope)
    }

    /// One quant of 0x7234d0 [O]: with `step = delta · velocity` no longer
    /// than the ground distance left, the missile steps `step` along the
    /// chord to the arc point `step` further along the ground; else it
    /// lands (true). [I] The game also lands it above a height limit
    /// (DAT_00a0b84c, not read).
    pub fn fly(&mut self, delta: f32) -> bool {
        let step = delta * self.speed;
        let (dx, dy) = (self.aim[0] - self.pos[0], self.aim[1] - self.pos[1]);
        let left = (dx * dx + dy * dy).sqrt();
        // It flies on while the step fits in the ground distance left and
        // it is below the height limit (DAT_00a0b84c = 200.0, script
        // setter 0x7245a0) [O].
        if !(step <= left && self.pos[2] < MISSILE_MAX_Z) {
            return true;
        }
        let l2 = dx * dx + dy * dy;
        let (ux, uy) = if l2 <= 1e-5 { (1.0, 0.0) } else { (dx / l2.sqrt(), dy / l2.sqrt()) };
        let (nx, ny) = (self.pos[0] + ux * step, self.pos[1] + uy * step);
        let (k, slope) = Missile::arc(self.start, self.aim);
        let (sx, sy) = (nx - self.start[0], ny - self.start[1]);
        let s2 = sx * sx + sy * sy;
        let nz = s2.sqrt() * slope - k * s2 + self.start[2];
        let d = [nx - self.pos[0], ny - self.pos[1], nz - self.pos[2]];
        let n2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let u = if n2 <= MISSILE_EPS { [0.0, 0.0, 1.0] } else { let r = 1.0 / n2.sqrt(); [d[0] * r, d[1] * r, d[2] * r] };
        for i in 0..3 {
            self.pos[i] += u[i] * step;
        }
        false
    }

    /// How far along the ground from the start to the aim it is (0..1).
    pub fn progress(&self) -> f32 {
        let g = |a: [f32; 3], b: [f32; 3]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let all = g(self.start, self.aim);
        if all <= 1e-6 { 1.0 } else { (g(self.start, self.pos) / all).clamp(0.0, 1.0) }
    }
}

/// A knockback throw (`Game::Knockback`, start 0x70a9c0, end 0x70b100):
/// the unit flies from its spot raised 1 m with velocity force / mass under
/// gravity, its horizontal motion stopped by a wall, until it is back on the
/// ground; then the deferred hit applies. The game runs a rigid body in its
/// physics engine; the mass, gravity and the 1 m lift are fitted to the
/// recorded throws (record_actions.js, 6 throws of heroes, guards and a
/// peasant) [R].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Flight {
    pub vel: [f32; 3],
    pub attacker: Id,
    pub action: usize,
    pub duration: f64,
}

/// The thrown body's mass: force / initial speed of the recorded hero
/// throws (49.2..50.1) [R].
pub const KNOCK_MASS: f32 = 50.0;
/// Gravity of the throw (fitted 9.5..9.6 on heroes) [R].
pub const KNOCK_GRAVITY: f32 = 9.6;
/// The thrown unit starts 1 m above its spot (every recorded throw) [R].
pub const KNOCK_LIFT: f32 = 1.0;

/// The fighting state of an entity.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Fighter {
    pub rpg: Option<Rpg>,
    pub level: Level,
    pub perks: Perks,
    /// Per action of the def: the game ms it can be used again.
    pub ready: Vec<i64>,
    pub swing: Option<Swing>,
    pub swings: u32,
    /// Buildings: the Building extender's `can_attack` (+0x75), set once
    /// the health percent is above m2Building_CanBeAttacked and never
    /// cleared (notify 9, 0x54b0f4).
    pub can_attack: bool,
    /// Game::Mana (vt 0x89af5c): the def has one, its value and maximum
    /// (the RPG module's max mana, 0x66cac0).
    pub has_mana: bool,
    pub mana: f32,
    pub max_mana: f32,
    /// A mana cost was spent: the mana event (0x6ad121) is due.
    pub mana_dropped: bool,
    /// The M2Inventory items, in the order they were added.
    pub items: Vec<Item>,
    /// The items' EffectorParams summed (the item part of the RPG cache).
    pub item_cache: Stats,
    /// Per def action: in the ActionManager now (upgrades add and remove).
    pub active: Vec<bool>,
    /// The ActionManager's pets (+0x30 count, +0x34 StackArray<10> of soft
    /// links): the units its summons spawned, dropped once dead (Execute
    /// 0x4a3820 prunes them first).
    pub pets: Vec<Id>,
    /// The Attacker extender's force point at a building target: the
    /// building, the level it was taken at (+0x2c) and the point (+0x30),
    /// taken when the target is set (0x52bf90 → 0x5488b0) [O].
    #[serde(default)]
    pub force_point: Option<ForcePoint>,
    /// The AnimationsFSM is in the attack state (a clip was picked there
    /// and no other request has come since): the next swing restarts the
    /// state without its blend. Saved with [`Swing::fsm`].
    #[serde(skip)]
    pub in_attack: Option<Id>,
}

/// The skipped swing state, saved after the entities (STATE_VERSION 47).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct SwingExtra {
    pub fsm: Option<SwingFsm>,
    pub in_attack: Option<Id>,
}

impl World {
    pub(super) fn swing_extras(&self) -> std::collections::BTreeMap<Id, SwingExtra> {
        self.ents
            .iter()
            .filter_map(|(&id, e)| {
                let x = SwingExtra { fsm: e.fighter.swing.as_ref().and_then(|s| s.fsm), in_attack: e.fighter.in_attack };
                (x.fsm.is_some() || x.in_attack.is_some()).then_some((id, x))
            })
            .collect()
    }

    pub(super) fn set_swing_extras(&mut self, extras: std::collections::BTreeMap<Id, SwingExtra>) {
        for (id, x) in extras {
            if let Some(e) = self.ents.get_mut(&id) {
                e.fighter.in_attack = x.in_attack;
                if let Some(s) = e.fighter.swing.as_mut() {
                    s.fsm = x.fsm;
                }
            }
        }
    }
}

/// A held building force point (Attacker +0x2c/+0x30) [O].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct ForcePoint {
    pub building: Id,
    pub level: i64,
    pub slot: u32,
}

impl Fighter {
    pub fn new(d: &DefData) -> Fighter {
        let mut rpg = d.rpg_at(d.level.level);
        if let Some(r) = rpg.as_mut() {
            r.cache = d.item_cache;
        }
        let max_mana = if d.mana { rpg.as_ref().map_or(0.0, |r| r.max_mana()) } else { 0.0 };
        Fighter {
            rpg,
            level: d.level,
            perks: Perks::default(),
            ready: vec![0; d.actions.len()],
            swing: None,
            swings: 0,
            can_attack: false,
            // [U] a new unit starts with full mana.
            has_mana: d.mana,
            mana: max_mana,
            max_mana,
            mana_dropped: false,
            items: d.items.clone(),
            item_cache: d.item_cache,
            active: d.actions_on.clone(),
            pets: Vec::new(),
            force_point: None,
            in_attack: None,
        }
    }

    /// The RPG cache block: the items' block with the perks' skill and
    /// resistance on top (both reach the same M2Inventory cache, 0x647e60).
    pub fn refresh_cache(&mut self, perks: &m2_game::combat::PerkDb) {
        let (dps, def, _stun) = self.perks.cache(perks);
        if let Some(r) = self.rpg.as_mut() {
            r.cache = self.item_cache;
            for c in 0..3 {
                if dps[c] != 0.0 {
                    r.cache.dps[c] = m2_sim::num::st(r.cache.dps[c] as f64 + dps[c] as f64);
                }
                if def[c] != 0.0 {
                    r.cache.defence[c] = m2_sim::num::st(r.cache.defence[c] as f64 + def[c] as f64);
                }
            }
        }
    }
}

/// 0x4a2190: an action with a mana cost needs a Mana extender holding at
/// least the cost [O].
pub fn mana_ok(f: &Fighter, cost: f32) -> bool {
    cost <= 1e-6 || (f.has_mana && cost <= f.mana)
}

/// RPG blocks of something without an RPG module (buildings): no defence.
fn no_rpg() -> Rpg {
    Rpg::new(Stats { movement: 1.0, frequency_factor: 1.0, ..Stats::ZERO_ADD }, false, 1)
}

/// What one strike step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strike {
    /// Swinging or waiting for the clip to end.
    Busy,
    /// No usable action.
    Idle,
    /// The target died.
    Killed,
}

impl World {
    /// The best usable action of `align` on `target` (0x52bbc0 with the
    /// CanUse subset of 0x4a2780 that the world models: cooldown, mana
    /// (0x4a2190), minimum unit level, melee/ranged by reach; for help and
    /// buff actions also the target groups, the class filter and a hurt
    /// target for heals, `ability::can_use`).
    pub(super) fn choose_action(&self, id: Id, target: Id, dist: f32, reach: (f32, f32), align: Alignment) -> Option<usize> {
        let e = self.ents.get(&id)?;
        let rpg = e.fighter.rpg.as_ref()?;
        let now = self.now();
        // A harm action's enemy group must take the target's kind: the
        // group loop of 0x4a2670 (static +0x34..+0x39, one predicate each)
        // runs for every action, so `boss_ogre_aoe_knock_attack`
        // (`enemy_unit` only) is no choice against a house [O]. [I] the
        // relation stays the caller's (a harm target is an enemy already).
        let bld = self.ents.get(&target).is_some_and(|t| t.kind == super::Kind::Building);
        let group = if bld { "enemy_building" } else { "enemy_unit" };
        let list = e.def.actions.iter().enumerate().filter_map(|(i, a)| {
            let fits = if align == Alignment::Harm {
                a.kind != "summon" && a.targets.iter().any(|t| t == group)
            } else {
                super::ability::can_use(self, id, i, target)
            };
            let usable = a.alignment == align
                && fits
                && e.fighter.active.get(i).copied().unwrap_or(true)
                && e.fighter.ready.get(i).is_none_or(|&t| now >= t)
                && a.min_unit_level <= e.fighter.level.level
                && mana_ok(&e.fighter, a.mana_cost)
                && dist <= if a.ranged { reach.1 } else { reach.0 };
            usable.then(|| (i, score(a, rpg)))
        });
        choose(list)
    }

    /// Melee and ranged reach of a unit (rpg_params `Distance` h2hDa /
    /// dstDa; reach is measured edge to edge, 0x4f7c60).
    pub fn reach(&self, id: Id) -> (f32, f32) {
        let e = &self.ents[&id];
        let r = e.def.rpg.as_ref().map(m2_game::combat::reach_of).unwrap_or(m2_def::Reach { h2h_da: 1.0, h2h_de: 2.0, dst_da: 10.0, dst_de: 15.0 });
        let ranged = e.def.actions.iter().enumerate().any(|(i, a)| a.ranged && e.fighter.active.get(i).copied().unwrap_or(true));
        (r.h2h_da.max(1.0), if ranged { r.dst_da.max(r.h2h_da) } else { 0.0 })
    }

    /// The Attacker's limits (0x52c170, docs/simulation.md 4.5): a ranged
    /// action reaches `dstDe`, a melee one the mean of both `h2hDe`
    /// (0x4f7ea0; the attacker's own against a building). Edge to edge.
    pub fn max_reach(&self, id: Id, target: Id) -> (f32, f32) {
        let de = |e: &super::Ent| e.def.rpg.as_ref().map(m2_game::combat::reach_of);
        let Some(me) = self.ents.get(&id).and_then(de) else { return (2.0, 15.0) };
        let melee = match self.ents.get(&target).filter(|t| t.kind != super::Kind::Building).and_then(de) {
            Some(t) if target != id => (me.h2h_de + t.h2h_de) * 0.5,
            _ => me.h2h_de,
        };
        (melee.max(self.reach(id).0), me.dst_de.max(self.reach(id).1))
    }

    /// One step of attacking `target` from `dist` (edge to edge). Starts a
    /// swing when idle; applies its hit at the clip's `ATTACK` frame and
    /// frees the unit at the clip's end, so the cadence is the clip.
    pub fn strike(&mut self, id: Id, target: Id, dist: f32) -> Strike {
        self.strike_as(id, target, dist, Alignment::Harm)
    }

    /// `strike` with the actions of `align` (the attacker's mode, 0x52bf90:
    /// 0 harm, 1 help, 2 buff).
    pub fn strike_as(&mut self, id: Id, target: Id, dist: f32, align: Alignment) -> Strike {
        let now = self.now();
        let Some(e) = self.ents.get(&id) else { return Strike::Idle };
        // When the clip ends this quant, the next swing starts in the same
        // quant from the clip's end time, so the cadence is the clip
        // length and not rounded up to whole quants. [R: game hit
        // intervals, single_03 16180: serpent median 2290 ms for a 2.200 s
        // clip, skeleton 2236 ms for clips averaging 2.256 s, guard 1857
        // ms for 1.730 s; the port had 2400, 2200/2600 and 1800/2000]
        let mut start = now;
        if let Some(sw) = e.fighter.swing.clone() {
            if !sw.hit_done && now >= sw.hit_at {
                if let Some(s) = self.ents.get_mut(&id).and_then(|e| e.fighter.swing.as_mut()) {
                    s.hit_done = true;
                }
                if self.release(id, sw.target, sw.action, sw.duration) {
                    self.ents.get_mut(&id).unwrap().fighter.swing = None;
                    return Strike::Killed;
                }
            }
            if now < sw.end_at {
                return Strike::Busy;
            }
            self.ents.get_mut(&id).unwrap().fighter.swing = None;
            start = sw.end_at;
        }
        let reach = self.max_reach(id, target);
        let Some(i) = self.choose_action(id, target, dist, reach, align) else { return Strike::Idle };
        let (hit, dur, _) = self.swing_clip(id, i);
        // Mana and cooldown are charged at the ATTACK frame ([`World::release`]).
        let f = &mut self.ents.get_mut(&id).unwrap().fighter;
        f.swings = f.swings.wrapping_add(1);
        f.swing = Some(Swing { action: i, target, hit_at: start + (hit * 1000.0) as i64, end_at: start + (dur * 1000.0).max(100.0) as i64, duration: dur, hit_done: false, fsm: None });
        Strike::Busy
    }

    /// The animation tag action `i` plays (`attack` when the def has no
    /// state for its own).
    pub(super) fn swing_tag(e: &super::Ent, i: usize) -> String {
        let tag = e.def.actions[i].animation.to_ascii_lowercase();
        if e.def.anims.by_tag.contains_key(&tag) { tag } else { "attack".to_owned() }
    }

    /// The hit and length (s) of the clip action `i` starts. The attack
    /// state's clip, as StartAnim 0x4c8930 starts it: a `{random}` state
    /// (most melee `attack_fight`s) draws from the synced generator
    /// (0x4c87b0, site 0x4c87b8) [O]; otherwise the clips take turns [I].
    fn swing_clip(&mut self, id: Id, i: usize) -> (f64, f64, f32) {
        let (hit, dur, last, _) = self.swing_clip_named(id, i);
        (hit, dur, last)
    }

    /// `swing_clip`, with the clip's name and frames a second.
    fn swing_clip_named(&mut self, id: Id, i: usize) -> (f64, f64, f32, Option<(String, f32)>) {
        let e = &self.ents[&id];
        let tag = Self::swing_tag(e, i);
        let of = |c: &m2_game::combat::AttackClip| (c.hit as f64, c.duration, m2_sim::num::st(c.frames.saturating_sub(1) as f64 / (c.fps as f64 * c.speed as f64)), Some((c.clip.clone(), c.fps * c.speed)));
        if e.def.anims.random.contains(&tag) {
            let anims = e.def.clone();
            match anims.anims.start_clip(&tag, &mut self.rng) {
                Some(c) => of(c),
                None => (0.5, 1.0, 1.0, None),
            }
        } else {
            match e.def.anims.by_tag.get(&tag) {
                Some(c) if !c.is_empty() => of(&c[e.fighter.swings as usize % c.len()]),
                // [I] no clip: one hit a second.
                _ => (0.5, 1.0, 1.0, None),
            }
        }
    }

    /// The Attacker's start of an action from its quant (0x52c170 status
    /// in reach and facing → 0x52bb80 → ActionManager 0x70d6f0, the 'attack'
    /// request to the AnimationsFSM) [O]. Entering the attack state from
    /// another one goes through the state's `{pose}` blend first, and the
    /// clip is picked when the blend's time reaches its length
    /// ([`World::swing_anim`]); a swing in the attack state already (the
    /// last clip ended there, no request since) restarts it at once, its
    /// pick now, with no blend [O: ogre fsm.inc, `pose_to_attack_fight` is
    /// not entered from `attack_fight`; R fight13-38644: the boss ogre's
    /// blow requested at 29465 ms with `pose_to_blow` 0.1, picked at 29525;
    /// its clip ended at 33203 and the next started, picked, at 33268 with
    /// no blend]. A state started in a quant has that quant's delta as its
    /// time when the quant ends [R the same rows: the blend at 0.062 s in
    /// its first quant, the blow at 1.8 frames (0.060 s) in its].
    pub(super) fn attacker_strike(&mut self, id: Id, target: Id, dist: f32) -> Strike {
        let reach = self.max_reach(id, target);
        let Some(i) = self.choose_action(id, target, dist, reach, Alignment::Harm) else { return Strike::Idle };
        let e = &self.ents[&id];
        let blend = if e.fighter.in_attack == Some(target) { None } else { e.def.anims.pose.get(&Self::swing_tag(e, i)).copied() };
        let f = &mut self.ents.get_mut(&id).unwrap().fighter;
        f.swing = Some(Swing { action: i, target, hit_at: i64::MAX, end_at: i64::MAX, duration: 0.0, hit_done: false, fsm: Some(SwingFsm { blend: Some(blend.unwrap_or(0.0)), time: 0.0, hit: 0.0, last: 0.0 }) });
        Strike::Busy
    }

    /// The unit's AnimationsFSM quant for its swing. A clip already past
    /// its last frame stops first (the animator's pass, ANM_STOP, before it
    /// steps: the clip plays a quant past its last frame) [R fight13-38644:
    /// the ogre's 110-frame blow last seen at frame 110.67 at 33143 ms and
    /// stopped at 33203; the guard's 58-frame blow_02 seen at 57.54 and at
    /// 59.68 (from 56.98), each stopped the quant after]. Then the time
    /// runs: a blend that reaches its length picks the attack clip, whose
    /// time starts with this quant's delta, and the clip's `ATTACK` frame
    /// is passed when the time reaches it [R the same run: the ogre's
    /// first hit on peasant_house1, frame 35 of its blow, makes the house's
    /// dust pieces fall at 30639 ms]. Before the unit's behaviour, after
    /// its Attacker. The clock times `hit_at` and `end_at` stay for
    /// [`World::unattended_swings`] [I].
    pub(super) fn swing_anim(&mut self, id: Id, now: i64, delta: f32) {
        let Some(mut sw) = self.ents.get(&id).and_then(|e| e.fighter.swing.clone()) else { return };
        let Some(mut fsm) = sw.fsm else {
            self.swing_due(id, now);
            return;
        };
        if fsm.blend.is_none() && fsm.time > fsm.last {
            let e = self.ents.get_mut(&id).unwrap();
            e.fighter.swing = None;
            // The clip's end notify (0x37 with 2, ActionManager 0x70cc70)
            // runs 0x70bf90: an executed action (state 3) is reset (+0x38
            // -1) and notify 0x30 sent to the owner, which forces its
            // behaviour's next update (0x4b7116) [O]. It comes in the
            // FSM's quant, after the Attacker's, so this quant's
            // behaviour still finds the Attacker busy (`swing_stops`)
            // and the next decides [R fight13-38644: the felled house's
            // blow stopped at 36950, the idle request at 37159 and
            // `pose_to_walk` at 37291, a quant after the new task's
            // updates at 37090 and 37227].
            if sw.hit_done {
                let alive = e.alive;
                if let Some(b) = e.unit.as_mut().and_then(|u| u.behaviour.as_mut()) {
                    if b.lock == 0 && alive {
                        b.is_force = true;
                    }
                }
                self.swing_stops.insert(id);
            }
            return;
        }
        fsm.time = m2_sim::num::st(fsm.time as f64 + delta as f64);
        if let Some(b) = fsm.blend {
            if fsm.time >= b {
                let (hit, dur, last, clip) = self.swing_clip_named(id, sw.action);
                if let Some((name, rate)) = clip {
                    self.blow_start(id, &name, rate);
                }
                let origin = now - (delta as f64 * 1000.0).round() as i64;
                fsm = SwingFsm { blend: None, time: delta, hit: hit as f32, last };
                sw.hit_at = origin + (hit * 1000.0) as i64;
                sw.end_at = origin + (dur * 1000.0).max(100.0) as i64;
                sw.duration = dur;
                let f = &mut self.ents.get_mut(&id).unwrap().fighter;
                f.swings = f.swings.wrapping_add(1);
                f.in_attack = Some(sw.target);
            }
        }
        sw.fsm = Some(fsm);
        self.ents.get_mut(&id).unwrap().fighter.swing = Some(sw.clone());
        if fsm.blend.is_none() && !sw.hit_done && fsm.time >= fsm.hit {
            if let Some(s) = self.ents.get_mut(&id).and_then(|e| e.fighter.swing.as_mut()) {
                s.hit_done = true;
            }
            // A killing blow's clip still plays to its last frame: the
            // Attacker stays busy (status 4) and its AttackEntityTask
            // holds until then [R fight13-38644: the hit at 34420 felled
            // peasant_house1, the blow clip (from 33268) ran on to
            // `pose_to_idle` at 37159].
            self.release(id, sw.target, sw.action, sw.duration);
        }
    }

    /// Swings their unit's task did not step this quant (it was blacked
    /// out, walking, or had ended or switched its fight): the ATTACK marker
    /// comes from the animation FSM (notify 0x37/0x38 to the ActionManager,
    /// docs/simulation.md 4.5), which every unit runs each quant whatever
    /// its AI does, so the hit still lands at its frame and the clip still
    /// ends [O]. Before this, a swing left pending fired late, and the
    /// swings chained from its stale end (`strike_as`) fired one per quant:
    /// single_03's giant ogres put three 80-damage hits on a guard in 0.3 s
    /// (the game's land about 3 s apart) [R siege-single_03-45140 combat3].
    /// [I] the task's end does not cancel the action.
    pub(super) fn unattended_swings(&mut self, now: i64) {
        let due: Vec<Id> = self
            .ents
            .iter()
            // An Attacker's swing is the unit's FSM's (`swing_anim`) while
            // the unit quants.
            .filter(|(_, e)| e.fighter.swing.as_ref().is_some_and(|s| !(s.fsm.is_some() && e.alive && e.inside.is_none()) && ((!s.hit_done && now >= s.hit_at) || now >= s.end_at)))
            .map(|(&i, _)| i)
            .collect();
        for id in due {
            self.swing_due(id, now);
        }
    }

    /// A swing's `ATTACK` frame and end, when due.
    fn swing_due(&mut self, id: Id, now: i64) {
        let Some(sw) = self.ents.get(&id).and_then(|e| e.fighter.swing.clone()) else { return };
        if !sw.hit_done && now >= sw.hit_at {
            if let Some(s) = self.ents.get_mut(&id).and_then(|e| e.fighter.swing.as_mut()) {
                s.hit_done = true;
            }
            if self.release(id, sw.target, sw.action, sw.duration) {
                if let Some(e) = self.ents.get_mut(&id) {
                    e.fighter.swing = None;
                }
                return;
            }
        }
        if now >= sw.end_at {
            if let Some(e) = self.ents.get_mut(&id) {
                e.fighter.swing = None;
            }
        }
    }

    /// The `ATTACK` frame: UnitAction::Execute (0x4a3820). The pets that
    /// died leave the list; the targets are the target itself, or with an
    /// `aoe_radius` above 0 the gather of 0x4a3440 ([`World::aoe_targets`]);
    /// BuildHits (0x4a2960) keeps at most 30 of them, living, passing the
    /// class filter (0x4a2290) and only when the action has an effect
    /// (+0x68). A ranged action's missile carries all the hits to the
    /// target (0x4a3280) and they land together, else the hits apply at
    /// once (0x4a9390). Returns true when `target` died.
    fn release(&mut self, id: Id, target: Id, action: usize, duration: f64) -> bool {
        if !self.ents.contains_key(&id) || !self.ents.contains_key(&target) {
            return false;
        }
        // Execute 0x4a3820 ends (0x4a3aec..0x4a3b83, whatever the hit list
        // held) by spending a mana cost above 1e-6 (0x4a4640 with -cost)
        // when the unit has a Mana extender and stamping the cooldown at
        // +0x2c from the current time [O]; only a missing target returns
        // before that. [R] run 43700: the stamp of each dark priest summon
        // is the summon's time + 20000 ms, so casts come cooldown + cast
        // time apart (23.5 s); the port armed both at the swing start.
        {
            let now = self.now();
            let e = self.ents.get_mut(&id).unwrap();
            let (cd, cost) = (e.def.actions[action].cool_down, e.def.actions[action].mana_cost);
            let f = &mut e.fighter;
            if cost > 1e-6 && f.has_mana {
                f.mana = (f.mana - cost).clamp(0.0, f.max_mana);
                f.mana_dropped = true;
            }
            if let Some(r) = f.ready.get_mut(action) {
                *r = now + (cd as f64 * 1000.0) as i64;
            }
        }
        self.take_force_point(id, target);
        let (a, t) = (&self.ents[&id], &self.ents[&target]);
        let act = a.def.actions[action].clone();
        let alive_target = t.alive;
        let pets: Vec<Id> = a.fighter.pets.iter().copied().filter(|p| self.ents.get(p).is_some_and(|e| e.alive)).collect();
        self.ents.get_mut(&id).unwrap().fighter.pets = pets;
        let targets = if act.aoe_radius <= 0.0 {
            if !alive_target {
                return false;
            }
            vec![target]
        } else {
            self.aoe_targets(id, target, &act)
        };
        let implicit = act.kind == "attack" || act.kind == "heal";
        if !implicit && act.effects.is_empty() {
            return false;
        }
        let mut killed = false;
        let now = self.now();
        // A ranged action's missile flies to the action's target with the
        // whole hit list (0x4a3280 gets the target and the BuildHits list),
        // so every hit lands together [O]; [R] runs 4112 and 44092: the
        // hits of one AoE execute (beastmaster heal_beast and enrage, dark
        // priest pestilence) share one landing time whatever each target's
        // distance. The port keeps one record per hit on one flight.
        // The flight, set up with the first missile hit (0x4a3280 runs only
        // with a hit list; its aim may draw from the randomizer).
        let mut flight: Option<([f32; 3], [f32; 3], f32)> = None;
        for t in targets.into_iter().take(MAX_HITS) {
            let Some(te) = self.ents.get(&t) else { continue };
            if !te.alive || !(act.filter.is_empty() || act.filter.iter().any(|c| te.has_class(c))) {
                continue;
            }
            if act.ranged {
                let (start, aim, speed) = *flight.get_or_insert_with(|| {
                    let aim = self.missile_aim(id, target);
                    (self.missile_start(id, target, aim), aim, act.missile_velocity)
                });
                self.missiles.push(Missile { attacker: id, target: t, to: target, action, duration, born: now, start, pos: start, aim, speed });
            } else if self.apply_hit(id, t, action, duration) && t == target {
                killed = true;
            }
        }
        killed
    }

    /// The building's force points for `level` (BuildingForcePoints
    /// bones, 0x433410 / 0x433840), in world space: model x along the
    /// facing, y to its left, z up, as the door and fire points.
    fn force_points(&self, b: Id, level: i64) -> Vec<[f32; 3]> {
        let Some(t) = self.ents.get(&b) else { return Vec::new() };
        let l = (t.fwd.x * t.fwd.x + t.fwd.y * t.fwd.y).sqrt();
        let f = if l > 1e-6 { (t.fwd.x / l, t.fwd.y / l) } else { (1.0, 0.0) };
        t.def
            .attack_points
            .iter()
            .filter(|p| p.0 as i64 == level)
            .map(|&(_, p)| [t.pos.x + f.0 * p[0] - f.1 * p[1], t.pos.y + f.1 * p[0] + f.0 * p[1], t.z + p[2]])
            .collect()
    }

    /// The attacker takes a force point at building `b` (0x52bf90 →
    /// 0x5488b0) [O]: the point with the fewest attackers, then the nearest
    /// in xy to the attacker; ties keep the first (the insertion sort
    /// 0x54d720 moves only on a strict less). The level is the building's
    /// current upgrade (+0x108). No point → the slot is invalid (-1, the
    /// game's "Incorrect sorting data"). [I] the port takes it at the first
    /// release at `b` (it has no Attacker target-set event) and counts
    /// occupancy from the living holders (the game's counters +0x128 go up
    /// at 0x432fa0 and down at the attacker stop 0x544210).
    pub(super) fn take_force_point(&mut self, id: Id, b: Id) {
        let Some(t) = self.ents.get(&b) else { return };
        if t.kind != super::Kind::Building {
            if let Some(e) = self.ents.get_mut(&id) {
                e.fighter.force_point = None;
            }
            return;
        }
        if self.ents.get(&id).and_then(|e| e.fighter.force_point).is_some_and(|fp| fp.building == b) {
            return;
        }
        self.assign_force_point(id, b);
    }

    /// 0x5488b0 itself: a new point at `b` for its current level.
    pub(super) fn assign_force_point(&mut self, id: Id, b: Id) {
        let Some(t) = self.ents.get(&b) else { return };
        let level = t.upgrade.unwrap_or(0);
        let points = self.force_points(b, level);
        let Some(a) = self.ents.get(&id) else { return };
        let (ax, ay) = (a.pos.x, a.pos.y);
        let mut occ = vec![0u32; points.len()];
        for (&o, e) in &self.ents {
            if o == id || !e.alive {
                continue;
            }
            if let Some(fp) = e.fighter.force_point {
                if fp.building == b && fp.level == level && (fp.slot as usize) < occ.len() {
                    occ[fp.slot as usize] += 1;
                }
            }
        }
        let mut best: Option<(u32, f32, usize)> = None;
        for (i, p) in points.iter().enumerate() {
            let d = (p[0] - ax) * (p[0] - ax) + (p[1] - ay) * (p[1] - ay);
            if best.map_or(true, |(o, bd, _)| occ[i] < o || (occ[i] == o && d < bd)) {
                best = Some((occ[i], d, i));
            }
        }
        let slot = best.map_or(u32::MAX, |b| b.2 as u32);
        if let Some(e) = self.ents.get_mut(&id) {
            e.fighter.force_point = Some(ForcePoint { building: b, level, slot });
        }
    }

    /// The xy of the force point `id` holds at `b` (0x433060 on the held
    /// slot), if it holds a valid one there.
    pub(super) fn held_force_point(&self, id: Id, b: Id) -> Option<m2_sim::loco::V2> {
        let fp = self.ents.get(&id)?.fighter.force_point.filter(|fp| fp.building == b)?;
        let p = *self.force_points(b, fp.level).get(fp.slot as usize)?;
        Some(m2_sim::loco::V2::new(p[0], p[1]))
    }

    /// Where a missile of `id` starts (0x4a3030 → 0x4a3280) [O]. A unit:
    /// its `p_missile` bone, model x along the shooter's facing ([I] bind
    /// pose, the shooter facing its aim). A building: its missile bones
    /// (0x4a2330) of a level at most the current upgrade (below it while
    /// in_build, Building +0x74), sorted by 0x4a3e20: the bone whose
    /// shooter→bone and bone→target-entity directions (xy) agree most comes first,
    /// ties keep the earlier bone; one gun (no weapon has `gunsCount`), so
    /// the first. [I] neither: 1 m towards the aim, 1.5 m up (the game
    /// sends no missile).
    fn missile_start(&self, id: Id, target: Id, aim: [f32; 3]) -> [f32; 3] {
        let a = &self.ents[&id];
        let tp = self.ents.get(&target).map_or([aim[0], aim[1]], |t| [t.pos.x, t.pos.y]);
        let (dx, dy) = (aim[0] - a.pos.x, aim[1] - a.pos.y);
        let l = (dx * dx + dy * dy).sqrt();
        let (fx, fy) = if l > 1e-6 { (dx / l, dy / l) } else { unit_xy(a.fwd.x, a.fwd.y) };
        if a.kind == super::Kind::Building {
            let (bx, by) = unit_xy(a.fwd.x, a.fwd.y);
            let up = a.upgrade.unwrap_or(0);
            let mut best: Option<(f32, [f32; 3])> = None;
            for &(lv, p) in &a.def.missile_points {
                let lv = lv as i64;
                if if a.in_build { up <= lv } else { up < lv } {
                    continue;
                }
                let w = [a.pos.x + bx * p[0] - by * p[1], a.pos.y + by * p[0] + bx * p[1], a.z + p[2]];
                let key = sort_key(w, [a.pos.x, a.pos.y], tp);
                if best.is_none_or(|(k, _)| key > k) {
                    best = Some((key, w));
                }
            }
            if let Some((_, w)) = best {
                return w;
            }
        } else if let Some(b) = a.def.missile_point {
            return [a.pos.x + fx * b[0] - fy * b[1], a.pos.y + fy * b[0] + fx * b[1], a.z + b[2]];
        }
        let ahead = if l > 1e-6 { MISSILE_START_AHEAD.min(l) / l } else { 0.0 };
        [a.pos.x + dx * ahead, a.pos.y + dy * ahead, a.z + MISSILE_START_HEIGHT]
    }

    /// The approach point at building `b` (0x52c5b0): the xy of
    /// 0x52c020(0), the held force point when its level is the building's
    /// current one, else a new one from 0x5488b0 (no draw) [O]; and the
    /// distance to stop at around it: the radii sum (0x4f7c60) plus the
    /// reach of the best action of the attacker's mode (0x52bbc0): melee
    /// 0x4f7de0 (h2hDa), ranged 0x4f7f60 (dstDa) [O]. [I] the port's radii
    /// are its mover radii (a building counts none), its best action is
    /// `choose_action` at no distance. None: not a building, or no point.
    pub(super) fn approach_point(&mut self, id: Id, b: Id, align: Alignment) -> Option<(m2_sim::loco::V2, f32)> {
        if self.ents.get(&b)?.kind != super::Kind::Building {
            return None;
        }
        self.take_force_point(id, b);
        let level = self.ents[&b].upgrade.unwrap_or(0);
        let stale = self.ents.get(&id)?.fighter.force_point.is_none_or(|fp| fp.building != b || fp.level != level);
        if stale {
            self.assign_force_point(id, b);
        }
        let fp = self.ents.get(&id)?.fighter.force_point?;
        let p = *self.force_points(b, level).get(fp.slot as usize)?;
        let reach = self.reach(id);
        let ranged = self.choose_action(id, b, 0.0, (f32::MAX, f32::MAX), align).is_some_and(|i| self.ents[&id].def.actions[i].ranged);
        let me = &self.ents[&id];
        let my_radius = me.unit.as_ref().map_or(0.0, |u| u.motion.radius);
        Some((m2_sim::loco::V2::new(p[0], p[1]), my_radius + if ranged { reach.1 } else { reach.0 }))
    }

    /// The Attacker's reach test at building `b` (0x52c170) [O]: the 2-D
    /// distance from the attacker to the xy of 0x52c020(0) (the held force
    /// point, as [`World::approach_point`] takes it) minus the radii sum
    /// 0x4f7c60, against the radii sum plus the limit of the best action's
    /// kind: melee 0x4f7ea0 (the attacker's own `h2hDe`; no mean with a
    /// `building`-class target, 0x572160), ranged 0x4f8020 (`dstDe`). The
    /// radii are the mover sizes (0x41fdc0 → 0x4213d0); a building has no
    /// mover, so the sum is the attacker's own radius and it counts on both
    /// sides. Neither the building's footprint nor its centre enters, and
    /// UnitAction's melee trim (0x4a2780) skips a target with the Building
    /// extender (0x413200). Returns `(point, edge, limit)`, in reach when
    /// `edge <= limit`; the point is also where the attacker turns to
    /// (state 3 rotates to 0x52c020(0)). None as for `approach_point`.
    pub(super) fn building_reach(&mut self, id: Id, b: Id, align: Alignment) -> Option<(m2_sim::loco::V2, f32, f32)> {
        let (p, _) = self.approach_point(id, b, align)?;
        let ranged = self.choose_action(id, b, 0.0, (f32::MAX, f32::MAX), align).is_some_and(|i| self.ents[&id].def.actions[i].ranged);
        let lim = self.max_reach(id, b);
        let me = &self.ents[&id];
        let my_radius = me.unit.as_ref().map_or(0.0, |u| u.motion.radius);
        let edge = ((me.pos.x - p.x).powi(2) + (me.pos.y - p.y).powi(2)).sqrt() - my_radius;
        Some((p, edge, my_radius + if ranged { lim.1 } else { lim.0 }))
    }

    /// The Attacker's facing test (0x52c170, after the reach test, for a
    /// target of another player, +0xa8) [O]: the point is 0x52c020(0), the
    /// held force point at a building (`held`) and a unit's chest
    /// (0x52b9d0); the unit direction to it in xy (the I vector when its
    /// squared length is at most 1e-5), its dot with the attacker's facing
    /// capped at 1, and acos of that against the attacker's rpg `Angle`
    /// (radians, 0x451460): `dstDe` (+0x44) for a melee best action,
    /// `h2hDe` (+0x3c) for a ranged one. At or above it the status is 3
    /// (not facing) and the point is returned. [I] no rpg row: facing; a
    /// building with no force point: its position.
    pub(super) fn unfaced(&mut self, id: Id, target: Id, held: Option<m2_sim::loco::V2>) -> Option<(f32, f32)> {
        let (me, t) = (self.ents.get(&id)?, self.ents.get(&target)?);
        if me.kingdom == t.kingdom {
            return None;
        }
        let angle = me.def.rpg.as_ref()?.angle;
        let ranged = self.choose_action(id, target, 0.0, (f32::MAX, f32::MAX), Alignment::Harm).is_some_and(|i| self.ents[&id].def.actions[i].ranged);
        let lim = if ranged { angle.h2h_de } else { angle.dst_de } * 0.017_453_292;
        let t = &self.ents[&target];
        let p = match held {
            Some(p) => (p.x, p.y),
            None if t.kind == super::Kind::Building => (t.pos.x, t.pos.y),
            None => {
                let a = self.missile_aim(id, target);
                (a[0], a[1])
            }
        };
        let me = &self.ents[&id];
        let (dx, dy) = (p.0 - me.pos.x, p.1 - me.pos.y);
        let l2 = dx * dx + dy * dy;
        let (ux, uy) = if l2 > 1e-5 { (dx / l2.sqrt(), dy / l2.sqrt()) } else { (1.0, 0.0) };
        let dot = (me.fwd.x * ux + me.fwd.y * uy).min(1.0);
        (lim as f64 <= libm::acos(dot as f64)).then_some(p)
    }

    /// Where a missile of `id` aims at `target` (0x723ca0). A unit: its
    /// chest (0x52b9d0; [I] [`MISSILE_AIM_HEIGHT`] above its feet). A
    /// building: 0x52c020(1) [O]: the held force point while the building's
    /// upgrade is still the one it was taken at; otherwise one synced draw
    /// `(s >> 8) % n` over the points of the current level (no draw when
    /// there are none), the held slot left as it is. [I] a building with
    /// no point at its level is aimed at its centre (the game's 0x433060
    /// has none to give).
    pub(super) fn missile_aim(&mut self, id: Id, target: Id) -> [f32; 3] {
        let Some(t) = self.ents.get(&target) else { return [0.0; 3] };
        let centre = [t.pos.x, t.pos.y, t.z + MISSILE_AIM_HEIGHT];
        if t.kind != super::Kind::Building {
            // 0x52b9d0: the `chest_fx_point` bone, else the entity's
            // position [O]; model x along the target's facing [I bind pose].
            return match t.def.chest_point {
                Some(c) => {
                    let (fx, fy) = unit_xy(t.fwd.x, t.fwd.y);
                    [t.pos.x + fx * c[0] - fy * c[1], t.pos.y + fy * c[0] + fx * c[1], t.z + c[2]]
                }
                None => [t.pos.x, t.pos.y, t.z],
            };
        }
        let level = t.upgrade.unwrap_or(0);
        let points = self.force_points(target, level);
        let held = self.ents.get(&id).and_then(|e| e.fighter.force_point).filter(|fp| fp.building == target);
        let i = match held {
            Some(fp) if fp.level == level && (fp.slot as usize) < points.len() => fp.slot as usize,
            _ if points.is_empty() => return centre,
            _ => ((self.rng.next_raw() >> 8) % points.len() as u32) as usize,
        };
        points[i]
    }

    /// The AoE gather 0x4a3440 [O]: around the user (`location "self"`)
    /// or the target, radius `aoe_radius`; per target group of the action
    /// in this order: `self` when the 3-D distance from the centre to the
    /// user is below the radius, `ally_unit` (relation 3 then 2, units
    /// 0x4a4a60), `ally_building` (buildings of relation 3 then 2),
    /// `enemy_unit` (relation 1), `enemy_building` (relation 1); units and
    /// buildings by 2-D distance strictly below the radius, each once
    /// (0x4a4940). [I] the unit and building lists in id order; units
    /// inside buildings are left out (0x4a8e30 drops their effects).
    pub fn aoe_targets(&self, id: Id, target: Id, act: &m2_game::combat::ActionDef) -> Vec<Id> {
        use super::Kind;
        let Some(me) = self.ents.get(&id) else { return Vec::new() };
        let centre = if act.location_self { me } else { self.ents.get(&target).unwrap_or(me) };
        let (c, cz, r) = (centre.pos, centre.z, act.aoe_radius);
        let has = |g: &str| act.targets.iter().any(|t| t == g);
        let rel = |e: &super::Ent| {
            if super::ai::at_war(self, me.kingdom, e.kingdom) {
                1
            } else {
                super::quest::relation(self, me.kingdom, e.kingdom)
            }
        };
        let mut out: Vec<Id> = Vec::new();
        if has("self") {
            let (dx, dy, dz) = (me.pos.x - c.x, me.pos.y - c.y, me.z - cz);
            if (dx * dx + dy * dy + dz * dz).sqrt() < r {
                out.push(id);
            }
        }
        let gather = |unit: bool, code: u8, out: &mut Vec<Id>| {
            for e in self.ents.values() {
                let kind_ok = if unit { e.is_unit() && e.inside.is_none() } else { e.kind == Kind::Building };
                if kind_ok && e.alive && rel(e) == code && super::nav::dist(e.pos, c) < r && !out.contains(&e.id) {
                    out.push(e.id);
                }
            }
        };
        if has("ally_unit") {
            gather(true, 3, &mut out);
            gather(true, 2, &mut out);
        }
        if has("ally_building") {
            gather(false, 3, &mut out);
            gather(false, 2, &mut out);
        }
        if has("enemy_unit") {
            gather(true, 1, &mut out);
        }
        if has("enemy_building") {
            gather(false, 1, &mut out);
        }
        out
    }

    /// ComputeHit (0x4d2730) and ApplyHit (0x4d2d80): the attacker gains the
    /// experience first, then the target loses the damage; effects follow.
    /// Returns true when the target died.
    pub fn apply_hit(&mut self, id: Id, target: Id, action: usize, duration: f64) -> bool {
        self.apply_hit_as(id, target, action, duration, true)
    }

    /// `apply_hit`; `knock` false for the hit a landing applies (the
    /// knockback effect taken out, 0x70a9c0 removes the type-5 entry).
    fn apply_hit_as(&mut self, id: Id, target: Id, action: usize, duration: f64, knock: bool) -> bool {
        let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) else { return false };
        if !t.alive || !a.alive {
            return false;
        }
        // Effects::Apply 0x4a8e30 runs a knockback first; when it throws
        // the target, the rest of the hit waits for the landing [O][R].
        if knock && t.inside.is_none() && a.def.actions[action].effects.iter().any(|e| matches!(e, Effect::Knockback)) && self.knockback(id, target, action, duration) {
            return false;
        }
        let a = &self.ents[&id];
        let t = &self.ents[&target];
        let mut act = a.def.actions[action].clone();
        // Attack enchants on the worn weapon (0x4a2010 from 0x4a3820, harm
        // actions only): each perk the action does not already add joins
        // its effects as an addPerk, at most 8 effects.
        if act.alignment == Alignment::Harm {
            for p in m2_game::items::weapon_perks(&a.fighter.items) {
                if act.effects.len() >= 8 {
                    break;
                }
                if !act.effects.iter().any(|e| matches!(e, Effect::AddPerk(x) if x.eq_ignore_ascii_case(p))) {
                    act.effects.push(Effect::AddPerk(p.to_owned()));
                }
            }
        }
        // Effects::Apply 0x4a8e30: nothing reaches a unit inside a building.
        if t.inside.is_some() {
            return false;
        }
        let Some(att) = a.fighter.rpg.clone() else { return false };
        let tgt = t.fighter.rpg.clone().unwrap_or_else(no_rpg);
        let mut tgt_l = tgt.clone();
        tgt_l.level = t.fighter.level.level;
        let mut att_l = att.clone();
        att_l.level = a.fighter.level.level;
        // Execute's divisor is ff * the weapon's timeDiff (1 without a weapon).
        let time_diff = m2_game::items::time_diff(&a.fighter.items, &self.defs.decour);
        let mut h = compute_hit(&att_l, &tgt_l, act.channel, act.skill_mod, time_diff, duration, LEVEL_UP_SPEED);
        match act.alignment {
            Alignment::Harm => {}
            // Hit test of type 2 (0x4a1c80): dmg = -raw, no defence [O].
            Alignment::Heal if act.kind == "heal" => h.dmg = m2_sim::combat::compute_heal(&h),
            // [I] other help and buff actions only carry their effects.
            _ => {
                h.dmg = 0.0;
                h.exp = 0.0;
            }
        }
        if h.dmg.abs() >= 1e-5 {
            // ApplyHit 0x4d2d80 adds the experience only for a hit that does
            // something (|dmg| >= 1e-5).
            self.add_experience(id, h.exp);
        }
        let now = self.now();
        let killed = {
            let t = self.ents.get_mut(&target).unwrap();
            // Health lock (script `Health lock`, cut-scenes' global lock).
            let mut hp = Health { value: t.hp, min: 0.0, max: t.max_hp, locked: self.script.hp_locked(target) };
            hp.add(-h.dmg);
            t.hp = hp.value;
            t.hp <= 0.0
        };
        for e in &act.effects {
            match e {
                Effect::AddPerk(p) => {
                    self.add_perk(target, p, now);
                }
                // Type 7 (0x4a9320 -> Perks 0x66d9f0).
                Effect::RemovePerk(p) => self.remove_perk(target, p),
                _ => {}
            }
        }
        if act.effects.iter().any(|e| matches!(e, Effect::AddPerk(_) | Effect::RemovePerk(_))) {
            self.perk_locks(target, now);
        }
        let mut summons = 0;
        for e in &act.effects {
            match e {
                // Type 8 (0x4a92b0): the perk on the user.
                Effect::AddPerkSelf(p) => {
                    self.add_perk(id, p, now);
                    self.perk_locks(id, now);
                }
                Effect::Taunt if !killed => self.taunt(target, id),
                // Type 3 (0x4a8e00 -> the steal 0x4d2fd0, `World::steal`).
                Effect::Theft => {
                    self.steal(id, target);
                }
                // Type 2 (0x4a94e0): at most 3 a hit.
                Effect::Summon { name, .. } if summons < 3 => {
                    if self.summon(id, target, name) {
                        summons += 1;
                    }
                }
                _ => {}
            }
        }
        for e in &act.effects {
            // HealSelf: the hit retargeted to the attacker with dmg = -|v * raw|.
            if let Effect::HealSelf(v) = e {
                let raw = m2_sim::num::st(att_l.frequency_factor() as f64 * att_l.dps(act.channel) as f64 * act.skill_mod as f64 / att_l.frequency_factor() as f64);
                if let Some(a) = self.ents.get_mut(&id) {
                    let mut hp = Health { value: a.hp, min: 0.0, max: a.max_hp, locked: false };
                    hp.add(m2_sim::num::st(*v as f64 * raw as f64).abs());
                    a.hp = hp.value;
                }
            }
        }
        // A hit building runs its health check with the hit direction
        // (0x548fc0): the attacker's +0x30, its matrix's first row (+0x54
        // is the matrix's position) [O 0x54b120]: its facing [R av2i: the
        // ogre's J (0.771, -0.637) against (0.645, -0.764) towards the
        // piece].
        if let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) {
            if t.kind == super::Kind::Building && !killed {
                let hit = [a.fwd.x, a.fwd.y, 0.0];
                // The pieces break nearest the attacker first (+0x54..+0x5c).
                let at = [a.pos.x, a.pos.y, a.z];
                self.building_hp_update(target, hit, Some(at));
            }
        }
        self.hits.push((target, id, h.dmg));
        // 0x4d2d80 raises the hit sound (0x679830, event 8) once |dmg| >= 1e-5.
        if h.dmg.abs() >= 1e-5 {
            self.events.push(Event::Hit { target, attacker: id });
        }
        if killed {
            self.kill(target, Some(id));
        }
        killed
    }

    /// Knockback, effect type 5 (0x4a9060) [O]: only a unit with a
    /// Knockback extender that is not already thrown (+0x18); [I] the Perks
    /// guard 0x66c750 passes. The direction is the 2-D one from the user to
    /// the target (a constant when they coincide; [I] the user's facing),
    /// then normalised with a z of 1; the force is `300 + (r >> 8) *
    /// 2.9802322e-05` with r a draw of the synced generator (so 300..800).
    pub(super) fn knockback(&mut self, id: Id, target: Id, action: usize, duration: f64) -> bool {
        let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) else { return false };
        if !t.def.knockback || t.unit.as_ref().is_none_or(|u| u.flight.is_some()) || !self.perk_test(target, "test_knockback") {
            return false;
        }
        let (dx, dy) = (t.pos.x - a.pos.x, t.pos.y - a.pos.y);
        let l2 = dx * dx + dy * dy;
        let (mut x, mut y) = if l2 <= 1e-6 { (a.fwd.x, a.fwd.y) } else { (dx / l2.sqrt(), dy / l2.sqrt()) };
        let n = (x * x + y * y + 1.0).sqrt();
        let z = 1.0 / n;
        x /= n;
        y /= n;
        let r = self.rng.next_raw();
        let f = (r >> 8) as f32 * 2.980_232_2e-5 + 300.0;
        let vel = [x * f / KNOCK_MASS, y * f / KNOCK_MASS, z * f / KNOCK_MASS];
        let t = self.ents.get_mut(&target).unwrap();
        t.z += KNOCK_LIFT;
        if let Some(u) = t.unit.as_mut() {
            u.flight = Some(Flight { vel, attacker: id, action, duration });
            u.motion.cur = None;
        }
        true
    }

    /// One quant of a throw; on the ground the deferred hit applies.
    pub(super) fn fly(&mut self, id: Id, delta: f32) {
        let Some(e) = self.ents.get(&id) else { return };
        let Some(mut f) = e.unit.as_ref().and_then(|u| u.flight.clone()) else { return };
        let next = m2_sim::loco::V2::new(e.pos.x + f.vel[0] * delta, e.pos.y + f.vel[1] * delta);
        let blocked = self.blocked(next);
        if blocked {
            // A wall stops the horizontal motion (the recorded guard) [R].
            f.vel[0] = 0.0;
            f.vel[1] = 0.0;
        }
        let pos = if blocked { e.pos } else { next };
        let z = e.z + f.vel[2] * delta;
        f.vel[2] -= KNOCK_GRAVITY * delta;
        let ground = self.ground(pos).max(self.water - 0.6);
        let landed = f.vel[2] < 0.0 && z <= ground;
        let e = self.ents.get_mut(&id).unwrap();
        e.pos = pos;
        e.z = if landed { ground } else { z };
        let u = e.unit.as_mut().unwrap();
        u.flight = if landed { None } else { Some(f.clone()) };
        if landed {
            // 0x70b100: placed on the land, then the stored hit.
            self.apply_hit_as(f.attacker, id, f.action, f.duration, false);
        }
    }

    /// PerkExt::Test (0x66c620) [O]: whether the unit would take the perk
    /// `name`. False without a definition or when the perk is refused on
    /// its own (0x48cdd0); else the unit's perks switch its blocks off
    /// (0x48a3f0) and the test passes unless 0x48cdd0 refuses it. The
    /// guards of taunt (0x66c780, `test_taunt`, a `Taunted` block) and
    /// knockback (0x66c750, `test_knockback`, a `Knockback` block) use it:
    /// `imunity2specials` and `imunity2knockback` refuse them, and so does
    /// an `imunity2perks` without `typeName` (`state_dwarf_magic_immunity`).
    /// [I] the def's permanent perks count with the active ones. [R] run
    /// 31532: the bearman (perk_imunity2specials) refused both warrior
    /// taunts while alive; rats, wolves, zombies and hunters took them.
    pub fn perk_test(&self, id: Id, name: &str) -> bool {
        let Some(e) = self.ents.get(&id) else { return false };
        let db = &self.defs.perks;
        db.get(name).is_some_and(|p| !e.fighter.perks.refuses(db, &e.def.default_perks, p))
    }

    /// PerkExt::Add (0x66dfc0) on one entity: the perk goes on, is
    /// refreshed or is refused ([`Perks::add`] against the def's perks);
    /// a perk new on the entity applies its mover blocks
    /// ([`World::perk_mover`]). Returns whether the perk is on it.
    /// The caller runs [`World::perk_locks`].
    pub(super) fn add_perk(&mut self, id: Id, name: &str, now: i64) -> bool {
        let db = self.defs.perks.clone();
        let Some(e) = self.ents.get_mut(&id) else { return false };
        let had = e.fighter.perks.has(name);
        let on = e.fighter.perks.add(&db, &e.def.default_perks, name, now);
        if on && !had {
            self.perk_values(id, name);
            self.perk_mover(id, name, true);
            let Some(p) = db.get(name) else { return on };
            if p.one_shot() {
                self.remove_perk(id, name);
                return false;
            }
            // 0x66dea0 after a timed perk went on: its `imunity2tags`
            // blocks take off (PerkExt::Remove 0x66d9f0) every perk on the
            // unit with a `tagname` block of an equal tag [O].
            for b in p.blocks.iter().take(10) {
                let m2_game::combat::PerkBlock::Imunity2Tags(Some(t)) = b else { continue };
                let gone: Vec<String> = self.ents[&id]
                    .fighter
                    .perks
                    .list
                    .iter()
                    .filter(|a| !a.name.eq_ignore_ascii_case(name))
                    .filter(|a| db.get(&a.name).is_some_and(|q| q.blocks.iter().take(10).any(|x| matches!(x, m2_game::combat::PerkBlock::TagName(Some(u)) if u == t))))
                    .map(|a| a.name.clone())
                    .collect();
                for g in gone {
                    self.remove_perk(id, &g);
                }
            }
        }
        on
    }

    /// The `healthchange` and `manachange` blocks of a perk being applied
    /// (0x48ac10 → 0x48a880 / 0x48a9f0) [O]: on a living unit, Health
    /// (ctx[4]) takes `value` at once, bounded (0x443010), when that moves
    /// it by more than 1e-5; at 0 or below the unit dies (0x47f790). Mana
    /// (ctx[5]) likewise (0x569580). The periodic ticks come on top
    /// ([`Perks::quant`]).
    pub(super) fn perk_values(&mut self, id: Id, name: &str) {
        let db = self.defs.perks.clone();
        let Some(p) = db.get(name) else { return };
        let Some(e) = self.ents.get_mut(&id) else { return };
        let mut dies = false;
        let mut rises = false;
        for b in p.blocks.iter().take(10) {
            match *b {
                m2_game::combat::PerkBlock::HealthChange(v) if e.alive => {
                    let mut h = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
                    h.add(v);
                    if (h.value - e.hp).abs() > 1e-5 {
                        e.hp = h.value;
                        dies |= e.hp <= 0.0;
                    }
                }
                m2_game::combat::PerkBlock::ManaChange(v) if e.fighter.has_mana => {
                    let m = m2_sim::num::st(e.fighter.mana as f64 + v as f64).clamp(0.0, e.fighter.max_mana);
                    if (m - e.fighter.mana).abs() > 1e-5 {
                        e.fighter.mana = m;
                    }
                }
                ref b if b.type_name().eq_ignore_ascii_case("Resurrect") => rises = true,
                _ => {}
            }
        }
        if dies {
            self.kill(id, None);
        }
        if rises {
            self.resurrect_in_place(id);
        }
    }

    /// PerkExt::Remove (0x66d9f0): the perk comes off and takes its mover
    /// blocks back (0x48ade0). The caller runs [`World::perk_locks`].
    pub(super) fn remove_perk(&mut self, id: Id, name: &str) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        for n in e.fighter.perks.remove(name) {
            self.perk_mover(id, &n, false);
        }
    }

    /// The `speed` and `roots` blocks of a perk that came (`on`, 0x48ac10)
    /// or went (0x48ade0) [O]: `speed` multiplies the SpeedProperty factor
    /// by its value (ApplySpeedFactor 0x4eadc0) and divides it back
    /// (0x4eae60); `roots` does the same with 0.001 (0x3a83126f). [I] the
    /// second value `speed` scales (Perks +0x28 vt+0x24, read by the HUD
    /// only) is not kept.
    ///
    /// `visor` scales the FogVisor (ctx[10]): 0x59b600 with the value on
    /// apply and with `1/value` on removal does `multi *= f` and, when
    /// that moves `multi` by more than 1e-5, redoes the disc (0x59b190)
    /// with `multi * radius`; the next explore uses it [O]. [I] the port
    /// keeps only `multi * radius`, so it scales that (equal while
    /// `multi` starts at 1; a removal can differ by a rounding).
    pub(super) fn perk_mover(&mut self, id: Id, name: &str, on: bool) {
        let db = self.defs.perks.clone();
        let Some(p) = db.get(name) else { return };
        let Some(e) = self.ents.get_mut(&id) else { return };
        for b in p.blocks.iter().take(10) {
            let f = match b {
                m2_game::combat::PerkBlock::Speed(v) => *v,
                m2_game::combat::PerkBlock::Visor(v) => {
                    if let Some(vis) = e.visor.as_mut() {
                        let f = if on { *v } else { m2_sim::num::st(1.0 / *v as f64) };
                        let r = m2_sim::num::st(vis.radius as f64 * f as f64);
                        if (vis.radius - r).abs() > 1e-5 {
                            vis.radius = r;
                        }
                    }
                    continue;
                }
                b if b.type_name() == "Roots" => f32::from_bits(0x3a83126f),
                _ => continue,
            };
            let Some(u) = e.unit.as_mut() else { continue };
            if on {
                u.motion.foot.apply_speed_factor(f);
            } else {
                u.motion.foot.remove_speed_factor(f);
            }
        }
    }

    /// The `stun`/`petrify` modifiers after a perk came or went (perks
    /// 0x66dfc0 applies a new perk's blocks, 0x48ac10; its removal takes
    /// them back, 0x48ade0) [O]: the modifier counter is the number of
    /// such blocks on the unit's perks ([`Perks::locks`]); its first count
    /// on a living unit locks the behaviour (0x48a660 → 0x4b4df0), its
    /// return to 0 unlocks it (0x4b4e30). [I] the counter is read from the
    /// perk list instead of kept: a perk added to a dead unit counts here.
    pub(super) fn perk_locks(&mut self, id: Id, now: i64) {
        let Some(e) = self.ents.get(&id) else { return };
        let n = e.fighter.perks.locks(&self.defs.perks);
        let alive = e.alive;
        let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) else { return };
        let Some(locked) = u.behaviour.as_ref().map(|b| b.lock & 2 != 0) else { return };
        if (n > 0 && (locked || !alive)) || (n == 0 && !locked) {
            return;
        }
        let Some(mut b) = u.behaviour.take() else { return };
        let mut mot = u.motivator.take();
        let mods = u.modifiers.take();
        let set = self.behaviour_set;
        let speed = self.clock.speed_target();
        {
            let mut env = super::ai::UnitEnv { w: self, id };
            let mut cx = m2_game::behaviour::behaviour::Ctx { now, speed, set: &set, motivator: mot.as_mut(), modifiers: mods.as_ref(), env: &mut env };
            if n > 0 {
                b.stun_lock(&mut cx);
            } else {
                b.stun_unlock(&mut cx);
            }
        }
        if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
            u.behaviour = Some(b);
            u.motivator = mot;
            u.modifiers = mods;
        }
    }

    /// Taunt, effect type 4 (0x4a8fe0 -> 0x4d2ab0) [O]: a living target
    /// with a Behaviour switches to the golem strategy and attacks the
    /// user (AttackEntityTask), as an attack order does. The Perks guard
    /// 0x66c780 sends `test_taunt` to the target's perks ([`World::perk_test`]).
    fn taunt(&mut self, target: Id, attacker: Id) {
        if !self.perk_test(target, "test_taunt") {
            return;
        }
        if self.ents.get(&target).is_some_and(|t| t.alive && t.unit.as_ref().is_some_and(|u| u.behaviour.is_some())) {
            super::orders::give(self, target, super::orders::Order::Attack { target: attacker });
        }
    }

    /// Summon, effect type 2 (0x4a94e0) [O]: the def is spawned 2 m short
    /// of the target on the line from the user (the target is the user for
    /// every shipped summon, so [I] along the user's facing; the game takes
    /// a constant direction then), in the user's kingdom (0x65c980), and
    /// protects the user (0x4d2bf0: golem ProtectEntityTask(user, 12,
    /// 15)); it joins the user's pets (at most 10).
    pub(super) fn summon(&mut self, id: Id, target: Id, name: &str) -> bool {
        let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) else { return false };
        // 0x4a94e0 builds its direction from the x difference (+0x54), 0
        // and the height difference (+0x5c), not the plane's y (+0x58), and
        // normalises that [O]; so the pet lands 2 m short along x only,
        // on the target's y. With the two on one spot (dist² at most
        // DAT_009b4bd0: every self-target summon) the game takes the
        // default vector at [0x87d1b4], (0, 0, 1) [R], so the pet stands on
        // the user's spot (0x421ac0 may push it aside up to ~1.1 m; the
        // port's spawn finds the nearest free spot): run 4112, 9 summons of
        // ratmen (summon_rat), beastmasters (summon_wolf, summon_bear).
        let (dx, dh) = (t.pos.x - a.pos.x, t.z - a.z);
        let l2 = dx * dx + dh * dh;
        let dir = if l2 <= 1e-6 { m2_sim::loco::V2::new(0.0, 0.0) } else { m2_sim::loco::V2::new(dx / l2.sqrt(), 0.0) };
        let pos = m2_sim::loco::V2::new(t.pos.x - dir.x * 2.0, t.pos.y - dir.y * 2.0);
        let kingdom = a.kingdom;
        if a.fighter.pets.len() >= MAX_PETS {
            return false;
        }
        let tpos = t.pos;
        let Some(pet) = self.spawn_unit_at(name, pos, kingdom, None) else { return false };
        // 0x421ac0(pet, spot, target +0x54) faces the pet along
        // normalize(spot - target) in the plane; with the two closer than
        // dist² 1e-10 (DAT_009b0c88) or 0.01 m, as for every self-target
        // summon, it draws the randomizer twice instead: y from the first
        // draw, x from the second, each (r >> 8) * 2^-24 - 0.5 [O]. It then
        // hands the spot to the engine's SetPlacement (an import, no
        // free-spot search in the game code) [O].
        let (fx, fy) = (pos.x - tpos.x, pos.y - tpos.y);
        let l2 = fx * fx + fy * fy;
        let fwd = if l2 <= 1e-10 || l2.sqrt() <= 0.01 {
            let ry = self.rng.next_raw();
            let rx = self.rng.next_raw();
            m2_sim::loco::V2::new((rx >> 8) as f32 * 5.960_464_5e-8 - 0.5, (ry >> 8) as f32 * 5.960_464_5e-8 - 0.5)
        } else {
            m2_sim::loco::V2::new(fx / l2.sqrt(), fy / l2.sqrt())
        };
        let n = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
        if n > 0.0 {
            if let Some(p) = self.ents.get_mut(&pet) {
                p.fwd = m2_sim::loco::V2::new(fwd.x / n, fwd.y / n);
            }
        }
        super::orders::give(self, pet, super::orders::Order::Protect { target: id, radius: 12.0 });
        if let Some(a) = self.ents.get_mut(&id) {
            a.fighter.pets.push(pet);
        }
        true
    }

    /// AddExperience (0x56a460); a level up re-reads the RPG blocks at the
    /// new level and sets the maximum health keeping the ratio (Health
    /// OnNotify 0x56d7a0 -> SetMax 0x56d5b0).
    pub fn add_experience(&mut self, id: Id, exp: f32) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        let Some(lvl) = e.fighter.level.add_experience(exp) else { return };
        self.level_changed(id, lvl);
    }

    /// Level::SetLevel (0x56a820, through 0x56ab00 from the unit spawn
    /// 0x681220): nothing while locked or unless `1 < level < MaxLevel`;
    /// else experience 0, the level set and notify 0x35 as for a level up.
    /// A spawn program's `level 0` keeps the def's CurrentLevel [O].
    pub fn set_level(&mut self, id: Id, level: i64) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        let l = &mut e.fighter.level;
        if l.locked || level <= 1 || level >= l.max as i64 {
            return;
        }
        l.exp = 0.0;
        l.level = level as u32;
        self.level_changed(id, level as u32);
    }

    fn level_changed(&mut self, id: Id, lvl: u32) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        e.level = lvl as i64;
        if let Some(r) = e.fighter.rpg.as_mut() {
            r.level = lvl;
            let mut hp = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
            hp.set_max(r.max_health());
            e.hp = hp.value;
            e.max_hp = hp.max;
            // Mana notify 0x35/7 (0x569630): the new maximum, the value
            // keeping its ratio.
            if e.fighter.has_mana {
                let m = r.max_mana();
                e.fighter.mana = m2_game::magic::level_up_mana(e.fighter.mana, e.fighter.max_mana, m);
                e.fighter.max_mana = m;
            }
        }
        self.events.push(Event::LevelUp(id, lvl));
    }

    /// Per quant: missiles that land, perks (periodic health changes, skill
    /// and resistance in the cache block) and healing inside buildings.
    pub fn combat_quant(&mut self, now: i64, delta: f32) {
        // 0x7234d0 per missile, then the re-aim of 0x723420 at the flight
        // target's current spot (kept while the target is gone).
        let mut landed = Vec::new();
        let mut flying = Vec::new();
        for mut m in std::mem::take(&mut self.missiles) {
            if m.fly(delta) {
                landed.push(m);
                continue;
            }
            // A building target keeps its force point (0x723420 re-aims
            // only at a target without the Building extender) [O].
            if self.ents.get(&m.to).is_some_and(|t| t.kind != super::Kind::Building) {
                m.aim = self.missile_aim(m.attacker, m.to);
            }
            flying.push(m);
        }
        self.missiles = flying;
        for m in landed {
            self.apply_hit(m.attacker, m.target, m.action, m.duration);
        }
        // Building notify 9 (0x54b0f4): attackable once above 12 %.
        for e in self.ents.values_mut() {
            if e.alive && !e.fighter.can_attack && e.kind == super::Kind::Building && e.hp / e.max_hp.max(1e-6) * 100.0 > BUILDING_CAN_BE_ATTACKED {
                e.fighter.can_attack = true;
            }
        }
        let db = self.defs.perks.clone();
        let rest = self.defs.rest_healing_time;
        let ids: Vec<Id> = self.ents.iter().filter(|(_, e)| e.alive && e.unit.is_some()).map(|(i, _)| *i).collect();
        // Units a stun or petrify perk ran out on (0x48ade0; the mover
        // blocks are taken back at once).
        let mut expired = Vec::new();
        let mut ran_out = Vec::new();
        for id in ids {
            let e = self.ents.get_mut(&id).unwrap();
            if !e.fighter.perks.list.is_empty() {
                // Period ticks first, then the liveTime ends ([`Perks::due`]).
                let ticks = e.fighter.perks.due(&db, now);
                let held = e.fighter.perks.locks(&db);
                let gone = e.fighter.perks.take_expired(now);
                ran_out.extend(gone.into_iter().map(|n| (id, n)));
                if held != e.fighter.perks.locks(&db) {
                    expired.push(id);
                }
                // A tick runs the apply again (0x66c060 → 0x48ac10): each
                // perk's health and mana blocks in order, bounded each time,
                // its skill and resistance into the cache once more and its
                // speed, roots and visor factors again; the removal takes
                // each back once, so the ticks' share stays
                // ([`Perks::tick_residue`]; `test_speed` and
                // `hand_a_p5_d_m1` are the periodic perks with such
                // blocks). [I] the stun / petrify / kicked / fearless
                // counters are not run again (no periodic perk has them).
                for n in &ticks {
                    self.perk_values(id, n);
                    self.perk_mover(id, n, true);
                    if let Some(e) = self.ents.get_mut(&id) {
                        e.fighter.perks.tick_residue(&db, n);
                    }
                }
                let e = self.ents.get_mut(&id).unwrap();
                e.fighter.refresh_cache(&db);
            }
            let e = self.ents.get_mut(&id).unwrap();
            // Mana regeneration (0x569630 notify 9, only in game mode,
            // the_exref+0x504): `delta` seconds of mana a quant while below
            // the maximum [R].
            if e.fighter.has_mana {
                e.fighter.mana = m2_game::magic::regen_mana(e.fighter.mana, e.fighter.max_mana, delta);
            }
            // Resting inside a building: CommodityRest (0x442bd0).
            if e.inside.is_some() && e.hp < e.max_hp {
                let mut h = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
                h.add(rest_heal(e.max_hp, rest, delta));
                e.hp = h.value;
            }
        }
        for (id, n) in ran_out {
            self.perk_mover(id, &n, false);
        }
        for id in expired {
            self.perk_locks(id, now);
        }
    }
}

#[cfg(test)]
mod missile_tests {
    use super::Missile;

    /// Run 44092: priest_mass_heal (no velocity: 13 m/s) at a warrior
    /// 8.88 m away landed 626 and 736 ms after Execute, 5 and 6 quants of
    /// about 123 ms [R]; the port's flight lands in the 5th.
    #[test]
    fn missile_lands_when_a_step_passes_the_aim() {
        let start = [1.0, 0.0, 1.5];
        let mut m = Missile { attacker: 1, target: 2, to: 2, action: 0, duration: 0.0, born: 0, start, pos: start, aim: [8.88, 0.0, 1.39], speed: 13.0 };
        let mut n = 0;
        while !m.fly(0.1233) {
            n += 1;
            assert!(n < 50);
        }
        assert_eq!(n + 1, 5);
        assert!(m.progress() > 0.75 && m.progress() <= 1.0);
    }
}

/// A facing as a unit xy vector (+x when it has no length).
fn unit_xy(x: f32, y: f32) -> (f32, f32) {
    let l = (x * x + y * y).sqrt();
    if l > 1e-6 { (x / l, y / l) } else { (1.0, 0.0) }
}

/// 0x4a3e20's key of a missile bone at `b`: the dot of the unit xy
/// directions shooter→bone and bone→target; a direction shorter than
/// DAT_009b4bc0 is K (0, 0, 1) [O].
fn sort_key(b: [f32; 3], shooter: [f32; 2], target: [f32; 2]) -> f32 {
    let dir = |x: f32, y: f32| {
        let n = x * x + y * y;
        if n <= SORT_EPS { [0.0, 0.0, 1.0] } else { let r = 1.0 / n.sqrt(); [x * r, y * r, 0.0] }
    };
    let u = dir(b[0] - shooter[0], b[1] - shooter[1]);
    let v = dir(target[0] - b[0], target[1] - b[1]);
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

/// DAT_009b4bc0 = 1e-10, the zero-length threshold of 0x4a3e20 (REA
/// read_bytes ev_01719db4a87e45e76f33175757873a25d1a893d401cad17311ef3088b99c5088) [O].
const SORT_EPS: f32 = 1e-10;
