//! Hero and tower abilities: the sensor lists in the game's gather order,
//! the target choice of AttackEntity, StationaryAttack (guard towers),
//! HealEntity, BuffEntity and Theft. The task bodies that walk and swing
//! are in `ai`; the swings themselves in `fight`.
//!
//! Majesty2.exe (docs/gameplay.md 4.3.5 and 5.1-5.6):
//!
//! * Sensor lists (0x52a750 and the visors 0x42a330 / 0x42a100): for each
//!   kingdom whose diplomacy code matches, that kingdom's units within the
//!   view radius (3-D, strict), then every building with a matching code.
//!   The fellow list is the own kingdom's units, the owner included.
//! * AttackEntity gather 0x50ceb0: the enemy list, or the ally and fellow
//!   lists for the crazy attack (`AttackEntityStaticParams` +4); the test
//!   0x50d520 keeps living entities that are not the owner, not inside a
//!   building and, for buildings, attackable. Scored by the task's target
//!   manager (Hero / HeroMonster), sorted, scores <= 0 skipped (5.1);
//!   without a manager the first candidate in gather order wins.
//! * StationaryAttack (vt 0x894b8c): the enemy list (0x51f790) through
//!   0x51fd90 (alive, outside a building, not fogged); the tower behaviour
//!   has no target manager (vt 0x890da4 slot 15 = 0x5cf8a0 returns 0), so
//!   the first candidate wins; OnStart 0x51f760 hands it to the attacker
//!   in mode 0; Process 0x51f3f0 runs until the attacker stops.
//! * HealEntity (vt 0x89346c): only `healer` owners (0x572580); the fellow
//!   list (0x5098c0) through 0x50a150: health% <= m2HealEntity_PercentHealth,
//!   no Building extender, alive, outside, not fogged, and an action of
//!   alignment 1 usable on it (0x70c000(1, cand)). Score `(Dist + Danger) +
//!   Heal`, no skip (slot 16 0x40a770). Process 0x5091a0: done at full health
//!   or dead, failed inside a building, else the attacker in mode 1.
//! * BuffEntity (vt 0x8939ac): the fellow list (0x50e750) through 0x50eaf0:
//!   no Building extender, alive, outside, an action of alignment 2 usable.
//!   Score `Dist - Danger`; attacker mode 2 (0x50e6e0).
//! * Theft (vt 0x894cb4): only `rogue` owners (0x5720e0); the ally, enemy,
//!   fellow and neutral lists (0x520b90) through 0x521160: a living enemy
//!   building (code 1) that is not a castle or a guard tower and not fogged,
//!   or a unit corpse. Score `(Dist + Danger) + Theft`. The steal 0x4d2fd0
//!   takes the victim's whole purse (both cash cards of a unit, or of a
//!   building's cash machine) and gives it to the thief (GiveMoney
//!   0x718280), with the `theft` ask.
//! * CastingTask (vt 0x893aa4) is the tavern's party casting, not spell
//!   casting: its candidates (0x50f4b0, functor 0x50f9f0) are own buildings
//!   with an active PartsBuilder (+0x18 `has_casting`), only for heroes
//!   outside a party. The port has no parties, so it never evaluates.

use m2_game::combat::{ActionDef, Alignment};
use m2_game::targets::allure::{self, HeroMonsterTargetManager, HeroTargetManager};
use m2_game::tasks::framework::BehaviourClass;
use m2_sim::num::st;

use super::ai::{attackable, sight};
use super::nav::dist;
use super::quest::{relation, View};
use super::{Ent, Id, Kind, World};

/// One of the sensor's visors (relation code to the owner's kingdom).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visor {
    /// Code 2.
    Ally,
    /// Code 1.
    Enemy,
    /// Code 0.
    Neutral,
    /// The own kingdom (code 3), units only.
    Fellow,
}

impl Visor {
    fn code(self) -> u8 {
        match self {
            Visor::Ally => 2,
            Visor::Enemy => 1,
            Visor::Neutral => 0,
            Visor::Fellow => 3,
        }
    }
}

fn dist3(a: &Ent, b: &Ent) -> f32 {
    let (dx, dy, dz) = ((b.pos.x - a.pos.x) as f64, (b.pos.y - a.pos.y) as f64, (b.z - a.z) as f64);
    ((dx * dx + dy * dy) + dz * dz).sqrt() as f32
}

/// The sensor list of `v` for `id` (0x52a750): per kingdom in kingdom order
/// its units within the view radius, then the buildings ([I] entity id
/// order stands for the observers' order; entities without a kingdom come
/// after the kingdoms).
pub fn sensor_list(w: &World, id: Id, v: Visor) -> Vec<Id> {
    let Some(me) = w.ents.get(&id) else { return Vec::new() };
    if !me.alive {
        return Vec::new();
    }
    let r = sight(w, id);
    let code = v.code();
    let near = |e: &Ent| dist3(me, e) < r;
    let matches = |k: Option<usize>| {
        // [I] the enemy code follows `war`, which mission scripts change
        // (`diplomacy`); the others the mission's table.
        match v {
            Visor::Fellow => k == me.kingdom,
            Visor::Enemy => super::ai::at_war(w, me.kingdom, k),
            _ => !super::ai::at_war(w, me.kingdom, k) && relation(w, me.kingdom, k) == code,
        }
    };
    let mut out = Vec::new();
    let mut kingdoms: Vec<Option<usize>> = (0..w.kingdoms.list.len()).map(Some).collect();
    kingdoms.push(None);
    for k in kingdoms {
        if !matches(k) {
            continue;
        }
        out.extend(w.ents.values().filter(|e| e.kind == Kind::Unit && e.kingdom == k && near(e)).map(|e| e.id));
    }
    if v != Visor::Fellow {
        out.extend(w.ents.values().filter(|e| e.kind == Kind::Building && matches(e.kingdom) && near(e)).map(|e| e.id));
    }
    out
}

/// Score candidates with the unit's manager and pick like Evaluate (5.1):
/// sorted by allure, scores <= 0 skipped when `skip`; without a manager the
/// first in gather order (every candidate scores 100, no sort).
fn pick(w: &World, id: Id, kind: allure::TaskKind, cands: Vec<Id>, skip: bool) -> Option<Id> {
    offer(w, id, kind, cands, skip).map(|o| o.1)
}

/// `pick` with the allure the task keeps (task+4, read by ChooseBest).
fn offer(w: &World, id: Id, kind: allure::TaskKind, cands: Vec<Id>, skip: bool) -> Option<(f32, Id)> {
    let me = w.ents.get(&id)?;
    let class = me.unit.as_ref().and_then(|u| u.class);
    let view = View { w };
    let hero_default = HeroTargetManager::default();
    let monster_default = HeroMonsterTargetManager::default();
    let score: Box<dyn Fn(Id) -> f32> = match class {
        Some(BehaviourClass::Hero) => {
            let tm = me.def.target_manager.as_ref().unwrap_or(&hero_default);
            Box::new(move |c| st(tm.evaluate(&w.hero_factors, &w.target_set, &view, kind, id, c)))
        }
        Some(BehaviourClass::HeroMonster) => {
            let tm = me.def.monster_tm.as_ref().unwrap_or(&monster_default);
            Box::new(move |c| st(tm.evaluate(&w.monster_factors, &view, kind, id, c)))
        }
        _ => return cands.first().map(|&c| (100.0, c)),
    };
    let mut c: Vec<(f32, Id)> = cands.into_iter().map(|t| (score(t), t)).collect();
    allure::rank(&mut c);
    c.into_iter().find(|&(a, _)| !skip || a > 0.0)
}

/// AttackEntityInZone's target (0x50a900 -> the zone Evaluate 0x4271a0 on
/// the task at +0x1f0): the enemies within `r` of the zone's centre, ranked
/// by the unit's target manager with the AttackEntityInZoneTask allure;
/// non-positive scores are offered too (slot 16 = 0). The game's single_02
/// wolves and skeletons score the castle, the houses, a guard and a peasant
/// of the town zone this way (targets-single_02-25544: 31 AttackEntityInZone
/// allures; the best was taken, not the nearest to the centre).
pub fn zone_target(w: &World, id: Id, center: m2_sim::loco::V2, r: f32) -> Option<Id> {
    zone_target_but(w, id, center, r, None)
}

/// [`zone_target`] without `lost`, the target a pursuit just lost.
pub fn zone_target_but(w: &World, id: Id, center: m2_sim::loco::V2, r: f32, lost: Option<Id>) -> Option<Id> {
    let me = w.ents.get(&id)?;
    let cands: Vec<Id> = w
        .ents
        .values()
        .filter(|e| e.id != id && Some(e.id) != lost && attackable(e) && super::ai::at_war(w, me.kingdom, e.kingdom) && super::nav::dist(e.pos, center) <= r)
        .map(|e| e.id)
        .collect();
    pick(w, id, allure::TaskKind::AttackEntityInZoneTask, cands, false)
}

/// AttackEntity's candidates with their allure, best first (a probe for
/// `M2_SIEGE_PROBE`).
pub fn attack_offers(w: &World, id: Id) -> Vec<(f32, Id)> {
    attack_candidates(w, id, false).into_iter().filter_map(|c| offer(w, id, allure::TaskKind::AttackEntityTask, vec![c], false)).collect::<Vec<_>>()
}

/// The offer of a sensor task kind (Evaluate: allure and target), for
/// ChooseBest; `None` for kinds this module does not gather.
pub fn best_offer(w: &World, id: Id, kind: m2_game::behaviour::ids::TaskKind) -> Option<Option<(f32, Id)>> {
    use m2_game::behaviour::ids::TaskKind as K;
    Some(match kind {
        K::AttackEntity => offer(w, id, allure::TaskKind::AttackEntityTask, attack_candidates(w, id, false), true),
        K::HealEntity => offer(w, id, allure::TaskKind::HealEntityTask, heal_candidates(w, id), false),
        K::BuffEntity => offer(w, id, allure::TaskKind::BuffEntityTask, buff_candidates(w, id), false),
        K::Theft => offer(w, id, allure::TaskKind::TheftTask, theft_candidates(w, id), true),
        K::CollectLoot => offer(w, id, allure::TaskKind::CollectLootTask, w.loot_candidates(id), true),
        K::Casting => offer(w, id, allure::TaskKind::CastingTask, w.casting_candidates(id), true),
        _ => return None,
    })
}

/// AttackEntity's candidates in gather order (0x50ceb0 with 0x50d520).
pub fn attack_candidates(w: &World, id: Id, crazy: bool) -> Vec<Id> {
    let lists: &[Visor] = if crazy { &[Visor::Ally, Visor::Fellow] } else { &[Visor::Enemy] };
    lists
        .iter()
        .flat_map(|&v| sensor_list(w, id, v))
        .filter(|&c| c != id && w.ents.get(&c).is_some_and(attackable))
        .collect()
}

/// AttackEntity's Evaluate: the target it attacks (5.1 with the unit's
/// target manager).
pub fn attack_target(w: &World, id: Id, crazy: bool) -> Option<Id> {
    pick(w, id, allure::TaskKind::AttackEntityTask, attack_candidates(w, id, crazy), true)
}

/// StationaryAttack's target (0x51f790 / 0x51fd90): the first living enemy
/// outside a building in the sensor's order.
pub fn tower_target(w: &World, id: Id) -> Option<Id> {
    sensor_list(w, id, Visor::Enemy)
        .into_iter()
        .find(|c| w.ents.get(c).is_some_and(|e| e.alive && e.inside.is_none() && (e.is_unit() || e.fighter.can_attack)))
}

/// Target-group test of an action (UnitAction +4..+0x18, groups 0x4a62d0):
/// `self`, `ally_unit`, `ally_building`, `enemy_unit`, `enemy_building`.
/// [I] "ally" is the same or an allied kingdom (codes 2, 3), the owner
/// included.
fn group_ok(w: &World, a: &ActionDef, me: &Ent, t: &Ent) -> bool {
    let war = super::ai::at_war(w, me.kingdom, t.kingdom);
    let rel = if war { 1 } else { relation(w, me.kingdom, t.kingdom) };
    let ally = !war && (rel == 2 || rel == 3);
    a.targets.iter().any(|g| match g.as_str() {
        "self" => t.id == me.id,
        "ally_unit" => t.is_unit() && ally,
        "ally_building" => t.kind == Kind::Building && ally,
        "enemy_unit" => t.is_unit() && rel == 1,
        "enemy_building" => t.kind == Kind::Building && rel == 1,
        _ => false,
    })
}

/// CanUse 0x4a2780 of action `i` on `t` as the world models it: in the
/// ActionManager, off cooldown, the mana cost held (0x4a2190), the unit's
/// level, a heal only on a hurt target (0x4a21f0), the target group and the
/// class filter (0x4a2290) and the summon cap (0x4a1cc0).
pub fn can_use(w: &World, id: Id, i: usize, t: Id) -> bool {
    let (Some(me), Some(te)) = (w.ents.get(&id), w.ents.get(&t)) else { return false };
    let Some(a) = me.def.actions.get(i) else { return false };
    let now = w.now();
    me.fighter.active.get(i).copied().unwrap_or(true)
        && me.fighter.ready.get(i).is_none_or(|&r| now >= r)
        && super::fight::mana_ok(&me.fighter, a.mana_cost)
        && a.min_unit_level <= me.fighter.level.level
        && summon_ok(me, a)
        && (a.kind != "heal" || te.hp < te.max_hp)
        && group_ok(w, a, me, te)
        && (a.filter.is_empty() || a.filter.iter().any(|c| te.has_class(c)))
}

/// The summon cap (0x4a1cc0) [O]: an action with a summon effect whose
/// `cap` is above 0 is refused once the user has that many living pets
/// (all its pets count, whatever summoned them).
fn summon_ok(me: &Ent, a: &ActionDef) -> bool {
    let pets = me.fighter.pets.len() as u32;
    !a.effects.iter().any(|e| matches!(e, m2_game::combat::Effect::Summon { cap, .. } if *cap > 0 && *cap <= pets))
}

/// The best usable action of `align` on `t` (0x52bbc0 over CanUse; the
/// score 0x4a2670).
pub fn best_action(w: &World, id: Id, t: Id, align: Alignment) -> Option<usize> {
    let me = w.ents.get(&id)?;
    let rpg = me.fighter.rpg.as_ref()?;
    let list = me.def.actions.iter().enumerate().filter(|(i, a)| a.alignment == align && can_use(w, id, *i, t)).map(|(i, a)| (i, m2_game::combat::score(a, rpg)));
    m2_game::combat::choose(list)
}

/// HealEntity's Evaluate (0x5098c0 / 0x50a150, HealEntityTask allure).
pub fn heal_target(w: &World, id: Id) -> Option<Id> {
    pick(w, id, allure::TaskKind::HealEntityTask, heal_candidates(w, id), false)
}

fn heal_candidates(w: &World, id: Id) -> Vec<Id> {
    if !w.ents.get(&id).is_some_and(|me| me.has_class("healer")) {
        return Vec::new();
    }
    let limit = w.task_set.heal_entity_percent_health;
    sensor_list(w, id, Visor::Fellow)
        .into_iter()
        .filter(|c| {
            w.ents.get(c).is_some_and(|e| e.is_unit() && e.alive && e.inside.is_none() && e.hp / e.max_hp * 100.0 <= limit)
                && best_action(w, id, *c, Alignment::Heal).is_some()
        })
        .collect()
}

/// BuffEntity's Evaluate (0x50e750 / 0x50eaf0, BuffEntityTask allure).
pub fn buff_target(w: &World, id: Id) -> Option<Id> {
    pick(w, id, allure::TaskKind::BuffEntityTask, buff_candidates(w, id), false)
}

fn buff_candidates(w: &World, id: Id) -> Vec<Id> {
    sensor_list(w, id, Visor::Fellow)
        .into_iter()
        .filter(|c| w.ents.get(c).is_some_and(|e| e.is_unit() && e.alive && e.inside.is_none()) && best_action(w, id, *c, Alignment::Buff).is_some())
        .collect()
}

/// Theft's victim test 0x521160.
fn theft_victim(w: &World, id: Id, c: Id) -> bool {
    let (Some(me), Some(e)) = (w.ents.get(&id), w.ents.get(&c)) else { return false };
    if c == id {
        return false;
    }
    if e.alive {
        e.kind == Kind::Building && !e.has_class("castle") && !e.has_class("tower_guard") && super::ai::at_war(w, me.kingdom, e.kingdom)
    } else {
        // 0x552c20: a unit whose Death state is 4 (the corpse) [I: a dead
        // unit still in the world].
        e.is_unit()
    }
}

/// Theft's Evaluate (0x520b90, TheftTask allure, scores <= 0 skipped).
pub fn theft_target(w: &World, id: Id) -> Option<Id> {
    pick(w, id, allure::TaskKind::TheftTask, theft_candidates(w, id), true)
}

fn theft_candidates(w: &World, id: Id) -> Vec<Id> {
    if !w.ents.get(&id).is_some_and(|me| me.has_class("rogue")) {
        return Vec::new();
    }
    [Visor::Ally, Visor::Enemy, Visor::Fellow, Visor::Neutral]
        .iter()
        .flat_map(|&v| sensor_list(w, id, v))
        .filter(|&c| theft_victim(w, id, c))
        .collect()
}

/// Where the thief goes (MakeOffer 0x520910): a unit's position or a
/// building's door, within the thief's melee distance (rpg row +0x4c, the
/// `Distance` block's h2hDa, 0x451700).
pub fn theft_point(w: &World, id: Id, victim: Id) -> Option<(m2_sim::loco::V2, f32)> {
    let v = w.ents.get(&victim)?;
    let at = if v.kind == Kind::Building { v.approach.or(v.door).unwrap_or(v.pos) } else { v.pos };
    let d = w.ents.get(&id)?.def.rpg.as_ref().map_or(1.0, |r| r.distance.h2h_da);
    Some((at, d))
}

impl World {
    /// The steal 0x4d2fd0: the victim's purse goes to the thief whole.
    /// Returns the amount (0 steals nothing and voices nothing).
    pub fn steal(&mut self, thief: Id, victim: Id) -> f32 {
        // Both cards of a unit (tax then personal), or the building's
        // accounts; the thief gets it through GiveMoney (half to each card).
        let p = self.purse(victim);
        let total = p.iter().flatten().fold(0.0f32, |s, g| st(s as f64 + *g as f64));
        if total <= 0.0 {
            return 0.0;
        }
        self.debit_purse(victim, p.map(|g| g.map_or(0.0, |g| -g)));
        self.give_money(thief, total);
        self.events.push(super::Event::Ask { unit: thief, event: "theft" });
        total
    }

    /// Guard towers (GuardTowerBehaviour 0x4e7e50 / 0x4e7d80): a built,
    /// living tower runs StationaryAttack on its target until the attacker
    /// stops, else waits 0.8 s (f32 0x3f4ccccd) and looks again.
    pub fn towers(&mut self) {
        let now = self.now();
        let ids: Vec<Id> = self
            .ents
            .values()
            .filter(|e| e.kind == Kind::Building && e.def.behaviour.as_ref().and_then(|b| b.behaviour.as_ref()).is_some_and(|b| b.class == m2_game::behaviour::data::BehaviourClass::GuardTower))
            .map(|e| e.id)
            .collect();
        for id in ids {
            let e = &self.ents[&id];
            // +0x90 can_attack: alive and not being built (0x544290).
            let can = e.alive && !e.in_build && e.fighter.rpg.is_some();
            let mut st = e.tower;
            if !can {
                st = Tower::default();
                self.ents.get_mut(&id).unwrap().tower = st;
                continue;
            }
            if st.target.is_none() && now >= st.wait_until {
                match tower_target(self, id) {
                    Some(t) => st.target = Some(t),
                    None => st.wait_until = now + 800,
                }
            }
            if let Some(t) = st.target {
                let done = match self.ents.get(&t) {
                    Some(te) if te.alive && te.inside.is_none() => {
                        let me = &self.ents[&id];
                        let tr = if te.is_unit() { te.unit.as_ref().map_or(0.5, |u| u.motion.radius) } else { te.def.radius };
                        let d = (dist(me.pos, te.pos) - tr - me.def.radius).max(0.0);
                        let (melee, ranged) = self.max_reach(id, t);
                        let swinging = me.fighter.swing.is_some();
                        if !swinging && d > melee.max(ranged) {
                            true
                        } else {
                            matches!(self.strike(id, t, d), super::fight::Strike::Killed)
                        }
                    }
                    _ => true,
                };
                if done && self.ents[&id].fighter.swing.is_none() {
                    st.target = None;
                }
            }
            self.ents.get_mut(&id).unwrap().tower = st;
        }
    }
}

/// A guard tower's task state (StationaryAttack target or the Waiting end).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq)]
pub struct Tower {
    pub target: Option<Id>,
    pub wait_until: i64,
}
