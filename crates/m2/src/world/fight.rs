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
}

/// A missile in flight: the hit is applied when it lands.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Missile {
    pub attacker: Id,
    pub target: Id,
    pub action: usize,
    pub lands: i64,
    pub duration: f64,
}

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
    fn choose_action(&self, id: Id, target: Id, dist: f32, reach: (f32, f32), align: Alignment) -> Option<usize> {
        let e = self.ents.get(&id)?;
        let rpg = e.fighter.rpg.as_ref()?;
        let now = self.now();
        let list = e.def.actions.iter().enumerate().filter_map(|(i, a)| {
            let fits = if align == Alignment::Harm { a.hits_enemies() && a.kind != "summon" } else { super::ability::can_use(self, id, i, target) };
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
        let e = &self.ents[&id];
        let a = &e.def.actions[i];
        let clips = e.def.anims.by_tag.get(&a.animation.to_ascii_lowercase()).or_else(|| e.def.anims.by_tag.get("attack"));
        let (hit, dur) = match clips {
            Some(c) if !c.is_empty() => {
                let c = &c[e.fighter.swings as usize % c.len()];
                (c.hit as f64, c.duration)
            }
            // [I] no clip: one hit a second.
            _ => (0.5, 1.0),
        };
        let cd = (a.cool_down as f64 * 1000.0) as i64;
        let cost = a.mana_cost;
        let f = &mut self.ents.get_mut(&id).unwrap().fighter;
        // Execute 0x4a3820: a mana cost above 1e-6 is spent (0x4a4640 with
        // -cost) when the unit has a Mana extender, then the cooldown.
        if cost > 1e-6 && f.has_mana {
            f.mana = (f.mana - cost).clamp(0.0, f.max_mana);
            f.mana_dropped = true;
        }
        f.ready[i] = start + cd;
        f.swings = f.swings.wrapping_add(1);
        f.swing = Some(Swing { action: i, target, hit_at: start + (hit * 1000.0) as i64, end_at: start + (dur * 1000.0).max(100.0) as i64, duration: dur, hit_done: false });
        Strike::Busy
    }

    /// The `ATTACK` frame: a missile for ranged actions, else the hit.
    /// Returns true when the target died.
    fn release(&mut self, id: Id, target: Id, action: usize, duration: f64) -> bool {
        let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) else { return false };
        if !t.alive {
            return false;
        }
        let act = &a.def.actions[action];
        if act.ranged {
            let d = super::nav::dist(a.pos, t.pos);
            let v = act.missile_velocity.max(1.0);
            let lands = self.now() + (d / v * 1000.0) as i64;
            self.missiles.push(Missile { attacker: id, target, action, lands, duration });
            return false;
        }
        self.apply_hit(id, target, action, duration)
    }

    /// ComputeHit (0x4d2730) and ApplyHit (0x4d2d80): the attacker gains the
    /// experience first, then the target loses the damage; effects follow.
    /// Returns true when the target died.
    pub fn apply_hit(&mut self, id: Id, target: Id, action: usize, duration: f64) -> bool {
        let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) else { return false };
        if !t.alive || !a.alive {
            return false;
        }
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
            Alignment::Heal if act.kind == "heal" => h.dmg = m2_sim::combat::compute_heal(&att_l, act.channel, act.skill_mod),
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
            for e in &act.effects {
                if let Effect::AddPerk(p) = e {
                    let db = self.defs.perks.clone();
                    t.fighter.perks.add(&db, p, now);
                }
            }
            t.hp <= 0.0
        };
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
        // (0x548fc0): no piece draws unless the attacker stands on it.
        if let (Some(a), Some(t)) = (self.ents.get(&id), self.ents.get(&target)) {
            if t.kind == super::Kind::Building && !killed {
                let hit = [t.pos.x - a.pos.x, t.pos.y - a.pos.y, 0.0];
                self.building_hp_update(target, hit);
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
        let (landed, flying): (Vec<Missile>, Vec<Missile>) = std::mem::take(&mut self.missiles).into_iter().partition(|m| now >= m.lands);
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
        let mut dead = Vec::new();
        for id in ids {
            let e = self.ents.get_mut(&id).unwrap();
            if !e.fighter.perks.list.is_empty() {
                let (hp, mana) = e.fighter.perks.quant(&db, now);
                if mana != 0.0 && e.fighter.has_mana {
                    e.fighter.mana = m2_sim::num::st(e.fighter.mana as f64 + mana as f64).clamp(0.0, e.fighter.max_mana);
                }
                e.fighter.refresh_cache(&db);
                if hp != 0.0 {
                    let mut h = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
                    h.add(hp);
                    e.hp = h.value;
                    if e.hp <= 0.0 {
                        dead.push(id);
                    }
                }
            }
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
        for id in dead {
            self.kill(id, None);
        }
    }
}
