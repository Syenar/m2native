//! The behaviour subclasses' virtual slots: StartWork (vt+0x40),
//! StartRelaxation (vt+0x44), GoSafetyBuilding dynamic params (vt+0x48),
//! the notify-7 hook (vt+0x4c), PostInit (vt+0x50), the notify-0x4b hook
//! (vt+0x54), React (vt+0x58) and the party id (vt+0x30).
//!
//! Every StartWork/StartRelaxation is a chain of "try task X, else Y": the
//! first that starts wins. Tries call `TaskPort::try_start` then
//! `set_current`; direct starts call `init` (when the exe calls vt+0x24)
//! and `set_current`.

use super::behaviour::{Behaviour, Ctx};
use super::data::{BehaviourClass, BehaviourDef};
use super::ids::{notify, EntityId, TaskKind};
use super::num::{draw24, unit_of};
use super::ports::{Condition, DynamicParams, Env, TaskParams};
use super::settings::CRAZY_FACTOR_DEFAULT;

/// Hero fields (HeroBehaviour, 0x244 bytes).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct HeroState {
    /// +0x228 party id (-1 none); setting it toggles the 0x6ad146 handler (0x4e60c0).
    pub party_id: i32,
    /// +0x22c party rank.
    pub party_rank: i32,
    /// +0x230 crazy_factor: chance per StartWork to attack anything (default -1).
    pub crazy_factor: f32,
}

/// Subclass state.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum ClassState {
    /// HeroBehaviour.
    Hero(HeroState),
    /// HeroMonsterBehaviour.
    HeroMonster,
    /// PeasantBehaviour; `smart` is `!not_smart` (+0xa4).
    Peasant {
        /// Reacts to attackers.
        smart: bool,
    },
    /// TaxerBehaviour; `smart` is `!not_smart` (+0xa4).
    Taxer {
        /// Reacts to attackers.
        smart: bool,
    },
    /// GuardBehaviour.
    Guard,
    /// GuardTowerBehaviour; `can_attack` is +0x90, refreshed every quant.
    GuardTower {
        /// The tower is alive and built.
        can_attack: bool,
    },
    /// CaravanBehaviour.
    Caravan,
    /// SecurityGuardMonsterBehaviour.
    SecurityGuardMonster,
}

/// Hero ChooseBest candidates (ctor 0x4e6da0, vector at +0x238).
pub const HERO_CHOOSE_BEST: [TaskKind; 7] = [
    TaskKind::AttackQuest,
    TaskKind::ProtectQuest,
    TaskKind::ExploreQuest,
    TaskKind::Theft,
    TaskKind::Casting,
    TaskKind::CollectLoot,
    TaskKind::AttackEntity,
];

impl ClassState {
    /// Initial state from the def (class ctors + readers).
    pub fn new(def: &BehaviourDef) -> Self {
        match def.class {
            BehaviourClass::Hero => ClassState::Hero(HeroState {
                party_id: def.party_id.map_or(-1, |v| v as i32),
                party_rank: def.party_rank.map_or(-1, |v| v as i32),
                crazy_factor: def.crazy_factor.unwrap_or(CRAZY_FACTOR_DEFAULT),
            }),
            BehaviourClass::HeroMonster => ClassState::HeroMonster,
            BehaviourClass::Peasant => ClassState::Peasant { smart: def.smart },
            BehaviourClass::Taxer => ClassState::Taxer { smart: def.smart },
            BehaviourClass::Guard => ClassState::Guard,
            BehaviourClass::GuardTower => ClassState::GuardTower { can_attack: false },
            BehaviourClass::Caravan => ClassState::Caravan,
            BehaviourClass::SecurityGuardMonster => ClassState::SecurityGuardMonster,
        }
    }

    /// vt+0x30 GetPartyId: the hero's +0x228, else -1 (0x4ba300).
    pub fn party_id(&self) -> i32 {
        match self {
            ClassState::Hero(h) => h.party_id,
            _ => -1,
        }
    }

    /// vt+0x5c / vt+0x60 SetPartyId / SetPartyRank (no-ops but for heroes).
    pub fn set_party(&mut self, id: i32, rank: i32) {
        if let ClassState::Hero(h) = self {
            h.party_id = id;
            h.party_rank = rank;
        }
    }

    /// vt+0x48: the GoSafetyBuilding dynamic params. Only the peasant has
    /// them (0x4e4470: its exit condition; the break slot stays empty).
    pub fn go_safety_dynamic(&self) -> Option<DynamicParams> {
        match self {
            ClassState::Peasant { .. } => Some(DynamicParams { exit: Some(Condition::PeasantExit), brk: None }),
            _ => None,
        }
    }
}

fn try_set<E: Env>(cx: &mut Ctx<E>, kind: TaskKind, p: TaskParams) -> bool {
    if cx.env.try_start(kind, &p) {
        cx.env.set_current(kind);
        true
    } else {
        false
    }
}

fn init_set<E: Env>(cx: &mut Ctx<E>, kind: TaskKind, p: TaskParams) {
    cx.env.init(kind, &p);
    cx.env.set_current(kind);
}

fn home_ok<E: Env>(cx: &mut Ctx<E>) -> bool {
    cx.env.home().is_some_and(|h| !cx.env.is_dead(h))
}

const GO_SAFETY: TaskParams = TaskParams::GoSafety { homeless: false, b5: false };
const GO_SAFETY_HOMELESS: TaskParams = TaskParams::GoSafety { homeless: true, b5: false };

/// Hero 0x4e6890: the hero has a living home (or 0x7172c0 says so);
/// otherwise it leaves its party and goes homeless to a safe building, or
/// is disabled (notify 0x4f).
fn hero_home_check<E: Env>(b: &mut Behaviour, cx: &mut Ctx<E>) -> bool {
    if home_ok(cx) || cx.env.home_override() {
        return true;
    }
    let p = b.party_id();
    if p != -1 {
        cx.env.leave(p);
    }
    if !try_set(cx, TaskKind::GoSafetyBuilding, GO_SAFETY_HOMELESS) {
        cx.env.notify_owner(notify::DISABLE);
    }
    false
}

/// vt+0x40 StartWork(prev).
pub fn start_work<E: Env>(b: &mut Behaviour, prev: Option<TaskKind>, cx: &mut Ctx<E>) {
    match b.class {
        // 0x4e6b90.
        ClassState::Hero(h) => {
            if !hero_home_check(b, cx) {
                return;
            }
            if try_set(cx, TaskKind::PayDuty, TaskParams::None) {
                return;
            }
            // 0x4e64b0: one synced draw every time; `u <= crazy_factor` attacks.
            let u = unit_of(draw24(cx.rng));
            if u <= h.crazy_factor as f64 && try_set(cx, TaskKind::AttackEntity, TaskParams::Attack { a: true, b: true, reason: 0 }) {
                return; // logs "Crazy hero"
            }
            if try_set(cx, TaskKind::HealEntity, TaskParams::None) || try_set(cx, TaskKind::BuffEntity, TaskParams::Buff) {
                return;
            }
            // 0x4e66a0(1): skipped while the hero carries a health potion.
            if !cx.env.has_health_potion() && try_set(cx, TaskKind::UndergoTreatment, TaskParams::None) {
                return;
            }
            if let Some(k) = cx.env.choose_best(&HERO_CHOOSE_BEST) {
                init_set(cx, k, TaskParams::Chosen);
                return;
            }
            init_set(cx, TaskKind::SearchAdventure, TaskParams::None);
        }
        // 0x4e59f0.
        ClassState::HeroMonster => {
            if try_set(cx, TaskKind::BuffEntity, TaskParams::Buff) || try_set(cx, TaskKind::AttackEntity, TaskParams::None) {
                return;
            }
            init_set(cx, TaskKind::Hunting, TaskParams::None);
        }
        // 0x4e4c60.
        ClassState::Peasant { .. } => {
            if !home_ok(cx) {
                if !try_set(cx, TaskKind::GoSafetyBuilding, GO_SAFETY_HOMELESS) {
                    cx.env.notify_owner(notify::DISABLE);
                }
                return;
            }
            if try_set(cx, TaskKind::RepairBuilding, TaskParams::None) {
                return;
            }
            // 0x4e4830: GoSafetyBuilding {0,0} with both peasant conditions.
            let k = TaskKind::GoSafetyBuilding;
            if cx.env.try_start(k, &GO_SAFETY) {
                cx.env.set_dynamic(k, DynamicParams { exit: Some(Condition::PeasantExit), brk: Some(Condition::PeasantBreak) });
                cx.env.set_current(k);
                return;
            }
            init_set(cx, TaskKind::RandomWalk, TaskParams::RandomWalk { min: 20.0, max: 25.0 });
        }
        // 0x4e3b70.
        ClassState::Taxer { .. } => {
            if !home_ok(cx) {
                cx.env.notify_owner(notify::DISABLE);
                return;
            }
            if prev == Some(TaskKind::Waiting)
                && (try_set(cx, TaskKind::CollectDuty, TaskParams::None) || try_set(cx, TaskKind::GoSafetyBuilding, GO_SAFETY))
            {
                return;
            }
            let pay = TaskParams::PayDuty { flag: false, tags: vec!["castle", "tower_guard"] };
            if try_set(cx, TaskKind::PayDuty, pay) || try_set(cx, TaskKind::CollectDuty, TaskParams::None) {
                return;
            }
            // 0x4e3560: WaitingTask 2.0 s, started directly; it always succeeds.
            init_set(cx, TaskKind::Waiting, TaskParams::Waiting { secs: 2.0 });
        }
        // 0x4e8560: Patrol is made current without Init.
        ClassState::Guard => {
            if home_ok(cx) {
                cx.env.set_current(TaskKind::Patrol);
            } else if !try_set(cx, TaskKind::GoSafetyBuilding, GO_SAFETY_HOMELESS) {
                cx.env.notify_owner(notify::DISABLE);
            }
        }
        // 0x4e7e50.
        ClassState::GuardTower { .. } => {
            if !try_set(cx, TaskKind::StationaryAttack, TaskParams::None) {
                init_set(cx, TaskKind::Waiting, TaskParams::Waiting { secs: f32::from_bits(0x3f4c_cccd) });
            }
        }
        // 0x4e8cf0.
        ClassState::Caravan => {
            let market = TaskParams::PayDuty { flag: true, tags: vec!["market"] };
            let castle = TaskParams::PayDuty { flag: true, tags: vec!["castle"] };
            if !try_set(cx, TaskKind::PayDuty, market) && !try_set(cx, TaskKind::PayDuty, castle) && cx.env.alive() {
                cx.env.notify_owner(notify::DEATH);
            }
        }
        // 0x4e40e0.
        ClassState::SecurityGuardMonster => cx.env.set_current(TaskKind::Patrol),
    }
}

/// vt+0x44 StartRelaxation(prev). Peasant, taxer, guard, tower, caravan
/// and security guard have empty bodies.
pub fn start_relaxation<E: Env>(b: &mut Behaviour, _prev: Option<TaskKind>, cx: &mut Ctx<E>) {
    match b.class {
        // 0x4e6c80.
        ClassState::Hero(_) => {
            if !hero_home_check(b, cx) {
                return;
            }
            let chain = try_set(cx, TaskKind::HealEntity, TaskParams::None)
                || try_set(cx, TaskKind::BuffEntity, TaskParams::Buff)
                || try_set(cx, TaskKind::UndergoTreatment, TaskParams::None)
                || try_set(cx, TaskKind::Purchase, TaskParams::None)
                || try_set(cx, TaskKind::GoSafetyBuilding, GO_SAFETY);
            if !chain {
                init_set(cx, TaskKind::RandomWalk, TaskParams::RandomWalk { min: 10.0, max: 15.0 });
            }
        }
        // 0x4e5a20.
        ClassState::HeroMonster => init_set(cx, TaskKind::Sleep, TaskParams::None),
        _ => {}
    }
}

/// vt+0x58 React(reason, e): attack `e` when the class reacts to it.
pub fn react<E: Env>(b: &mut Behaviour, reason: u32, e: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
    let willing = match b.class {
        ClassState::Hero(_) => true,                       // 0x4e5ee0
        ClassState::HeroMonster => true,                   // 0x4e56b0
        ClassState::Peasant { smart } | ClassState::Taxer { smart } => smart, // 0x4e4610 / 0x4e3390
        ClassState::Guard => !b.is_dummy,                  // 0x4e8280
        _ => return false,                                 // base 0x806d10, tower 0x4e7b40
    };
    let Some(t) = e else {
        // HeroMonster: woken without a target stops its sleep.
        if matches!(b.class, ClassState::HeroMonster) && cx.env.current() == Some(TaskKind::Sleep) {
            cx.env.stop();
        }
        return false;
    };
    if !willing || !cx.env.can_attack(t) {
        return false;
    }
    cx.env.stop();
    init_set(cx, TaskKind::AttackEntity, TaskParams::ReactAttack { reason, target: t });
    true
}

/// vt+0x4c, notify 7: the guard tower sets up its sensor (0x4e7c80).
pub fn on_spawn<E: Env>(b: &mut Behaviour, cx: &mut Ctx<E>) {
    if matches!(b.class, ClassState::GuardTower { .. }) {
        cx.env.tower_sensor_setup();
    }
}

/// vt+0x50 PostInit: the taxer gives its GoSafetyBuildingTask the exit
/// condition (0x4e3310); the others only cache their owner.
pub fn post_init<E: Env>(b: &mut Behaviour, cx: &mut Ctx<E>) {
    if matches!(b.class, ClassState::Taxer { .. }) {
        cx.env.set_dynamic(TaskKind::GoSafetyBuilding, DynamicParams { exit: Some(Condition::TaxerExit), brk: None });
    }
}

/// GuardTower OnNotify 0x4e7d80 after the base quant: `can_attack` follows
/// `tower_active`; an inactive tower drops its task.
pub fn after_quant<E: Env>(b: &mut Behaviour, cx: &mut Ctx<E>) {
    if let ClassState::GuardTower { can_attack } = &mut b.class {
        if cx.env.tower_active() {
            *can_attack = true;
        } else {
            if cx.env.current().is_some() {
                cx.env.stop();
            }
            *can_attack = false;
        }
    }
}

/// What the caravan's arrival hook (0x4e8d70) hands to the economy code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaravanArrival;

/// vt+0x54, notify 0x4b: only the caravan does something (0x4e8d70, in
/// game mode): find the market (or castle) it trades with, pay
/// `data::caravan_income(dist)` through 0x718280 and send a notify. That is
/// economy scope; this returns a marker so the caller runs it.
pub fn on_arrived<E: Env>(b: &mut Behaviour, cx: &mut Ctx<E>) -> Option<CaravanArrival> {
    (matches!(b.class, ClassState::Caravan) && cx.env.game_mode()).then_some(CaravanArrival)
}

/// A GoSafetyBuilding condition, polled by the task (tasks scope calls in).
/// Peasant exit 0x4e4cf0: a RepairBuilding candidate with a target makes
/// the peasant adopt and claim it. Peasant break 0x4e4dd0: the same with
/// `RepairBuildingStaticParams {0}`, adopting only. Taxer exit 0x4e39f0:
/// any CollectDuty candidate.
pub fn condition<E: Env>(c: Condition, cx: &mut Ctx<E>) -> bool {
    match c {
        Condition::PeasantExit | Condition::PeasantBreak => {
            let params = if c == Condition::PeasantBreak { TaskParams::Repair } else { TaskParams::None };
            match cx.env.evaluate(TaskKind::RepairBuilding, &params) {
                Some(Some(t)) => {
                    cx.env.adopt_home(t);
                    if c == Condition::PeasantExit {
                        cx.env.claim_repair(t);
                    }
                    true
                }
                _ => false,
            }
        }
        Condition::TaxerExit => cx.env.evaluate(TaskKind::CollectDuty, &TaskParams::None).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::behaviour::tests::{def, Mock};
    use super::super::behaviour::{Behaviour, Ctx};
    use super::super::settings::Settings;
    use super::*;
    use m2_sim::num::Lcg;

    fn run(class: BehaviourClass, env: &mut Mock, rng: &mut Lcg, f: impl FnOnce(&mut Behaviour, &mut Ctx<Mock>)) {
        let set = Settings::default();
        let mut b = Behaviour::new(&def(class));
        let mut cx = Ctx { now: 0, speed: 1.0, rng, set: &set, motivator: None, modifiers: None, env };
        f(&mut b, &mut cx);
    }

    #[test]
    fn hero_work_chain_draws_once() {
        let mut env = Mock::new();
        env.home = Some(EntityId(1));
        env.startable = vec![TaskKind::ExploreQuest];
        let mut rng = Lcg::new(99);
        run(BehaviourClass::Hero, &mut env, &mut rng, |b, cx| start_work(b, None, cx));
        assert_eq!(rng.counter, 1);
        assert_eq!(env.task, Some(TaskKind::ExploreQuest));
        let tries: Vec<&String> = env.log.iter().filter(|l| l.starts_with("try")).collect();
        assert_eq!(tries.len(), 4); // PayDuty, HealEntity, BuffEntity, UndergoTreatment
    }

    #[test]
    fn hero_crazy() {
        let mut env = Mock::new();
        env.home = Some(EntityId(1));
        env.startable = vec![TaskKind::AttackEntity];
        let mut rng = Lcg::new(5);
        run(BehaviourClass::Hero, &mut env, &mut rng, |b, cx| {
            if let ClassState::Hero(h) = &mut b.class {
                h.crazy_factor = 1.0;
            }
            start_work(b, None, cx)
        });
        assert!(env.log.iter().any(|l| l == "try AttackEntity Attack { a: true, b: true, reason: 0 }"));
        assert_eq!(env.task, Some(TaskKind::AttackEntity));
    }

    #[test]
    fn hero_homeless_goes_to_safety_or_disables() {
        let mut env = Mock::new();
        let mut rng = Lcg::new(5);
        run(BehaviourClass::Hero, &mut env, &mut rng, |b, cx| start_work(b, None, cx));
        assert!(env.log.iter().any(|l| l == "try GoSafetyBuilding GoSafety { homeless: true, b5: false }"));
        assert!(env.log.iter().any(|l| l == "notify 0x4f"));
        assert_eq!(rng.counter, 0);
    }

    #[test]
    fn taxer_after_waiting_and_caravan() {
        let mut env = Mock::new();
        env.home = Some(EntityId(1));
        let mut rng = Lcg::new(5);
        run(BehaviourClass::Taxer, &mut env, &mut rng, |b, cx| start_work(b, Some(TaskKind::Waiting), cx));
        let tries: Vec<&String> = env.log.iter().filter(|l| l.starts_with("try")).collect();
        assert_eq!(tries.len(), 4);
        assert_eq!(env.task, Some(TaskKind::Waiting));
        let mut env = Mock::new();
        run(BehaviourClass::Caravan, &mut env, &mut rng, |b, cx| start_work(b, None, cx));
        assert!(env.log.iter().any(|l| l == "notify 0x4d"));
    }

    #[test]
    fn react_rules() {
        let mut env = Mock::new();
        let mut rng = Lcg::new(5);
        run(BehaviourClass::Peasant, &mut env, &mut rng, |b, cx| {
            b.class = ClassState::Peasant { smart: false };
            assert!(!react(b, 1, Some(EntityId(3)), cx));
            b.class = ClassState::Peasant { smart: true };
            assert!(react(b, 3, Some(EntityId(3)), cx));
            b.class = ClassState::GuardTower { can_attack: true };
            assert!(!react(b, 1, Some(EntityId(3)), cx));
        });
        assert!(env.log.iter().any(|l| l == "init AttackEntity ReactAttack { reason: 3, target: EntityId(3) }"));
    }

    #[test]
    fn peasant_conditions() {
        let mut env = Mock::new();
        env.startable = vec![TaskKind::RepairBuilding];
        let mut rng = Lcg::new(5);
        run(BehaviourClass::Peasant, &mut env, &mut rng, |_b, cx| {
            assert!(condition(Condition::PeasantExit, cx));
            assert!(!condition(Condition::TaxerExit, cx));
        });
    }
}
