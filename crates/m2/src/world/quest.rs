//! Bounty flags as heroes see them: which flag quest a hero picks
//! (`ChooseBest` over the hero's quest tasks, scored by its
//! `HeroTargetManager`), the safety field that gives the danger term, and
//! the flags' own life: who runs a quest, day ticks, payouts and removal.
//! The quest tasks themselves run in `ai`.
//!
//! Majesty2.exe, docs/gameplay.md 4.3.5 and 5.4:
//!
//! * Candidates. AttackQuest / ProtectQuest CollectCandidates (0x506830 /
//!   0x503270) walk the FlagsObserver order-flag list in placement order and
//!   keep a flag's entity when it is not the hero, not inside a building and
//!   the flag holds an attack (protect) order of the hero's kingdom
//!   (0x506d20 / 0x5039c0). ExploreQuest (0x504c40) walks the explore list
//!   and keeps flags of the hero's kingdom (0x5054b0).
//! * Scores: `HeroTargetManager::evaluate` (m2-game `targets::allure`); the
//!   reward term divides the prize by `(level + 5) * (heroes on it + 1)`
//!   (0x4c4780 / 0x4c48b0 / 0x4c4670).
//! * ChooseBest 0x427c40: per task kind the candidates sorted by score
//!   (desc), scores <= 0 skipped, the first MakeOffer that succeeds; across
//!   kinds the strictly greatest score wins, ties keep the earlier kind.
//!   MakeOffer's path checks (attack path 0x4f8900 for AttackQuest, walk path
//!   0x4f88b0 for ProtectQuest) are taken as passing [I].

use m2_game::behaviour::ids::TaskKind;
use m2_game::targets::allure::{self as allure, HeroTargetManager, OrderKind, OrderView, TargetWorld};
use m2_game::targets::flags::{self as flags, FlagKind, OrderInfo};
use m2_sim::num::st;

use super::nav::dist;
use super::{Id, World};

/// The diplomacy code between two kingdoms (0x5575d0): 3 for the same
/// kingdom, else the mission's table (0 neutral, 1 enemy, 2 ally); entities
/// without a kingdom are neutral.
pub fn relation(w: &World, a: Option<usize>, b: Option<usize>) -> u8 {
    match (a, b) {
        (Some(a), Some(b)) if a == b => 3,
        (Some(a), Some(b)) => w.relation.get(a).and_then(|r| r.get(b)).copied().unwrap_or(0),
        _ => 0,
    }
}

/// The heroes present at a flagged entity (0x5975e0(target, rel)): living
/// heroes outside buildings within `m2Radius_PresentPrize` whose relation to
/// the target's kingdom is `rel`, in id order.
pub fn present_heroes(w: &World, target: Id, rel: u8) -> Vec<Id> {
    let Some(t) = w.ents.get(&target) else { return Vec::new() };
    let r = w.target_set.radius_present_prize;
    w.ents
        .values()
        .filter(|h| h.id != target && h.alive && h.inside.is_none() && h.has_class("hero"))
        .filter(|h| dist(h.pos, t.pos) <= r && relation(w, h.kingdom, t.kingdom) == rel)
        .map(|h| h.id)
        .collect()
}

/// The world as the target scorers read it. Ids are entity ids, or flag ids
/// for explore flags (flags and entities share one id space).
pub struct View<'a> {
    pub w: &'a World,
}

impl View<'_> {
    fn flag(&self, id: Id) -> Option<&super::build::Flag> {
        self.w.flags.iter().find(|f| f.id == id)
    }
}

impl TargetWorld for View<'_> {
    type Id = Id;
    fn pos2(&self, e: Id) -> [f32; 2] {
        match self.w.ents.get(&e) {
            Some(e) => [e.pos.x, e.pos.y],
            None => self.flag(e).map_or([0.0, 0.0], |f| [f.pos.x, f.pos.y]),
        }
    }
    fn level(&self, e: Id) -> i32 {
        self.w.ents.get(&e).map_or(-1, |e| e.fighter.level.level as i32)
    }
    fn safety_at(&self, owner: Id, target: Id) -> f32 {
        let (Some(f), Some(k)) = (self.w.safety.as_ref(), self.w.ents.get(&owner).and_then(|e| e.kingdom)) else { return 0.0 };
        f.value_at(k, self.pos2(target))
    }
    fn prime_cost(&self, e: Id) -> f32 {
        self.w.ents.get(&e).map_or(0.0, |e| e.def.prime_cost)
    }
    fn has_class(&self, e: Id, class: &str) -> bool {
        self.w.ents.get(&e).is_some_and(|e| e.has_class(class))
    }
    fn has_gold(&self, e: Id) -> bool {
        self.w.ents.get(&e).is_some_and(|e| e.gold > 0.0)
    }
    fn same_kingdom(&self, a: Id, b: Id) -> bool {
        let k = |x: Id| self.w.ents.get(&x).and_then(|e| e.kingdom);
        k(a).is_some() && relation(self.w, k(a), k(b)) == 3
    }
    fn health(&self, e: Id) -> Option<(f32, f32)> {
        self.w.ents.get(&e).map(|e| (e.hp, e.max_hp))
    }
    fn order(&self, owner: Id, target: Id, kind: OrderKind) -> Option<OrderView> {
        let view = |f: &super::build::Flag| OrderView { prize: f.reward, assigned: f.heroes.len() };
        if kind == OrderKind::Explore {
            return self.flag(target).filter(|f| f.kind == FlagKind::Explore).map(view);
        }
        let k = self.w.ents.get(&owner)?.kingdom?;
        let fk = if kind == OrderKind::Attack { FlagKind::Attack } else { FlagKind::Protect };
        self.w.flags.iter().find(|f| f.target == Some(target) && f.kind == fk && f.kingdom == k).map(view)
    }
    fn has_statue(&self, owner: Id) -> bool {
        self.w.ents.get(&owner).and_then(|e| e.kingdom).and_then(|k| self.w.kingdoms.list.get(k)).is_some_and(|k| k.exist_statue)
    }
}

/// The flag of the hero's kingdom of `kind` on entity `target`.
pub fn order_of(w: &World, hero: Id, target: Id, kind: FlagKind) -> Option<usize> {
    let k = w.ents.get(&hero)?.kingdom?;
    w.flags.iter().position(|f| f.target == Some(target) && f.kind == kind && f.kingdom == k)
}

/// The explore flag `flag` when it is still open to the hero's kingdom.
pub fn explore_flag(w: &World, hero: Id, flag: Id) -> Option<usize> {
    let k = w.ents.get(&hero)?.kingdom?;
    w.flags.iter().position(|f| f.id == flag && f.kind == FlagKind::Explore && f.kingdom == k && !f.completed)
}

/// CollectCandidates of a quest task (or AttackEntity's sensor list), in
/// the game's gather order.
pub fn candidates(w: &World, hero: Id, kind: TaskKind) -> Vec<Id> {
    let Some(me) = w.ents.get(&hero) else { return Vec::new() };
    let Some(k) = me.kingdom else { return Vec::new() };
    let order = |fk: FlagKind| -> Vec<Id> {
        w.flags
            .iter()
            .filter(|f| f.kind == fk && f.kingdom == k)
            .filter_map(|f| f.target)
            .filter(|&t| t != hero && w.ents.get(&t).is_some_and(|t| t.alive && t.inside.is_none()))
            .collect()
    };
    match kind {
        TaskKind::AttackQuest => order(FlagKind::Attack),
        TaskKind::ProtectQuest => order(FlagKind::Protect),
        TaskKind::ExploreQuest => w.flags.iter().filter(|f| f.kind == FlagKind::Explore && f.kingdom == k && !f.completed).map(|f| f.id).collect(),
        TaskKind::AttackEntity => super::ability::attack_candidates(w, hero, false),
        _ => Vec::new(),
    }
}

fn allure_kind(kind: TaskKind) -> Option<allure::TaskKind> {
    Some(match kind {
        TaskKind::AttackQuest => allure::TaskKind::AttackQuest,
        TaskKind::ProtectQuest => allure::TaskKind::ProtectQuest,
        TaskKind::ExploreQuest => allure::TaskKind::ExploreQuest,
        TaskKind::AttackEntity => allure::TaskKind::AttackEntityTask,
        _ => return None,
    })
}

/// The hero's allure (the f32 the task stores) for `cand` under `kind`.
pub fn score(w: &World, hero: Id, kind: TaskKind, cand: Id) -> f32 {
    let Some(ak) = allure_kind(kind) else { return 0.0 };
    let default = HeroTargetManager::default();
    let tm = w.ents.get(&hero).and_then(|e| e.def.target_manager.as_ref()).unwrap_or(&default);
    st(tm.evaluate(&w.hero_factors, &w.target_set, &View { w }, ak, hero, cand))
}

/// One task kind's Evaluate: the best offer (allure, target), if any.
pub fn best_of(w: &World, hero: Id, kind: TaskKind) -> Option<(f32, Id)> {
    if let Some(o) = super::ability::best_offer(w, hero, kind) {
        return o;
    }
    let mut c: Vec<(f32, Id)> = candidates(w, hero, kind).into_iter().map(|t| (score(w, hero, kind, t), t)).collect();
    allure::rank(&mut c);
    // vt[16] is true for all four kinds: scores <= 0 (and NaN) are skipped.
    c.into_iter().find(|&(a, _)| a > 0.0)
}

/// ChooseBest over `list`: the kind and target with the greatest allure.
pub fn choose_best(w: &World, hero: Id, list: &[TaskKind]) -> Option<(TaskKind, Id)> {
    let offers: Vec<(TaskKind, f32, Id)> = list.iter().filter_map(|&k| best_of(w, hero, k).map(|(a, t)| (k, a, t))).collect();
    let allures: Vec<f32> = offers.iter().map(|o| o.1).collect();
    allure::choose_best(&allures).map(|i| (offers[i].0, offers[i].2))
}

/// Order::AddHero (0x450900) on the quest's OnStart.
pub fn add_hero(w: &mut World, hero: Id, kind: TaskKind, target: Id) {
    let i = match kind {
        TaskKind::AttackQuest => order_of(w, hero, target, FlagKind::Attack),
        TaskKind::ProtectQuest => order_of(w, hero, target, FlagKind::Protect),
        TaskKind::ExploreQuest => explore_flag(w, hero, target),
        _ => None,
    };
    if let Some(i) = i {
        if !w.flags[i].heroes.contains(&hero) {
            w.flags[i].heroes.push(hero);
        }
    }
}

/// Order::RemoveHero (0x4507c0) on OnStop.
pub fn remove_hero(w: &mut World, hero: Id) {
    for f in &mut w.flags {
        f.heroes.retain(|&h| h != hero);
    }
}

/// ExploreFlag completion 0x59a670: once, the hero gets `trunc(prize)` and
/// the flag's kingdom sees `m2ExploreFlag_FogRadius` around it; the flag
/// goes next quant (0x59a780).
pub fn complete_explore(w: &mut World, hero: Id, flag: Id) -> bool {
    let Some(i) = w.flags.iter().position(|f| f.id == flag && f.kind == FlagKind::Explore) else { return false };
    let f = &mut w.flags[i];
    let mut ex = flags::ExploreFlag { info: info_of(f), pos: [f.pos.x, f.pos.y], completed: f.completed };
    let Some(pay) = ex.complete() else { return false };
    f.completed = true;
    let (k, pos) = (f.kingdom, f.pos);
    if let Some(h) = w.ents.get_mut(&hero) {
        h.gold += pay;
    }
    let r = w.target_set.explore_flag_fog_radius;
    if let Some(fog) = w.fog.as_mut() {
        fog.explore(k, pos.x, pos.y, r);
    }
    true
}

fn info_of(f: &super::build::Flag) -> OrderInfo<usize> {
    OrderInfo { days: f.days, prize: f.reward, id: 0, kingdom: f.kingdom }
}

/// The new-day event for every flag: protect orders pay the guards a day's
/// share and count down (0x597d10), fear flags count down (0x599e40).
/// Expired flags go.
pub fn flags_new_day(w: &mut World) {
    let mut gone = Vec::new();
    for i in 0..w.flags.len() {
        let f = w.flags[i].clone();
        match f.kind {
            FlagKind::Protect => {
                let Some(t) = f.target else { continue };
                let tk = w.ents.get(&t).and_then(|e| e.kingdom);
                let rel = relation(w, Some(f.kingdom), tk);
                let heroes = present_heroes(w, t, rel);
                let mut info = info_of(&f);
                let tick = flags::protect_day_tick(&mut info, heroes.len());
                if let Some(share) = tick.share {
                    for h in &heroes {
                        if let Some(h) = w.ents.get_mut(h) {
                            h.gold += share;
                        }
                    }
                }
                w.flags[i].reward = info.prize;
                w.flags[i].days = info.days;
                if tick.expired {
                    gone.push(f.id);
                }
            }
            FlagKind::Fear => {
                let mut ff = flags::FearFlag { info: info_of(&f), pos: [f.pos.x, f.pos.y] };
                let expired = ff.day_tick();
                w.flags[i].days = ff.info.days;
                if expired {
                    gone.push(f.id);
                }
            }
            _ => {}
        }
    }
    remove(w, &gone);
}

fn remove(w: &mut World, ids: &[Id]) {
    if ids.is_empty() {
        return;
    }
    w.flags.retain(|f| !ids.contains(&f.id));
    w.events.extend(ids.iter().copied().map(super::Event::FlagGone));
}

/// Each quant: completed explore flags go (0x59a780 -> 0x59a540), and the
/// safety field rebuilds when its timer fires (quant 0x501160; the first
/// poll draws its phase from the synced generator).
pub fn quant(w: &mut World, now: i64) {
    let done: Vec<Id> = w.flags.iter().filter(|f| f.completed).map(|f| f.id).collect();
    remove(w, &done);
    let Some(mut field) = w.safety.take() else { return };
    let period = w.target_set.safety_field_update_period;
    w.safety_updated = false;
    if field.poll(now, period, &mut w.rng) {
        field.rebuild(|f| emit_all(w, f));
        // Event 0x6ad096 follows the rebuild: the SafetyReflexes read it.
        w.safety_updated = true;
    }
    w.safety = Some(field);
}

impl World {
    /// SafetyReflex's query 0x4ee060: safe unless the unit has a kingdom
    /// and `field + own < 0` (or NaN), `field` its kingdom's safety field
    /// at its position (0x5000d0), `own` its SafetyEmitter strength plus its
    /// level for heroes (0x5022d0; 0 without an emitter).
    pub fn is_safe(&self, id: Id) -> bool {
        let Some(e) = self.ents.get(&id) else { return true };
        let (Some(k), Some(f)) = (e.kingdom, self.safety.as_ref()) else { return true };
        let level = e.has_class("hero").then_some(e.fighter.level.level as i32);
        let own = e.def.safety_emitter.map_or(0.0, |em| em.emit_power(level));
        let v = f.value_at(k, [e.pos.x, e.pos.y]);
        let sum = m2_sim::num::st(v as f64 + own as f64);
        !(sum < 0.0 || sum.is_nan())
    }
}

/// Event 0x6ad095: every active emitter (entities in id order [I]) adds its
/// power to every grid by relation; fear flags add to their own kingdom's.
pub(super) fn emit_all(w: &World, f: &mut m2_game::targets::safety::SafetyField<usize>) {
    for e in w.ents.values() {
        let (Some(em), Some(k), true) = (e.def.safety_emitter, e.kingdom, e.alive) else { continue };
        if !em.is_active {
            continue;
        }
        let level = e.has_class("hero").then_some(e.fighter.level.level as i32);
        f.emit(k, [e.pos.x, e.pos.y], em.radius, em.emit_power(level), false, |a, b| relation(w, Some(a), Some(b)));
    }
    for fl in w.flags.iter().filter(|f| f.kind == FlagKind::Fear) {
        let ff = flags::FearFlag { info: info_of(fl), pos: [fl.pos.x, fl.pos.y] };
        let (p, r) = ff.emission(&w.target_set);
        f.emit(fl.kingdom, ff.pos, r, p, true, |_, _| 3);
    }
}
