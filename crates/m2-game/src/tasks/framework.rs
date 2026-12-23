//! Task framework: status values, the task catalogue, which tasks each
//! behaviour class owns, the task lifecycle and candidate selection.
//!
//! Engine object: `Game::AI::Task` (base vtable 0x883744, 24 slots), which
//! also derives from `Game::AI::TaskManager` (vtable 0x883824): a task can run
//! one sub-task of its own (field +4, "current"). Base ctor 0x426850,
//! dtor 0x4268c0, Init 0x426930.
//!
//! Task object layout (all tasks):
//!
//! | off | field |
//! |---|---|
//! | +0x00 | vtable |
//! | +0x04 | TaskManager current sub-task |
//! | +0x08 | ISDLSerialized vtable |
//! | +0x0c | display name (std::string) |
//! | +0x28 | owner entity |
//! | +0x2c | Purchaser* (Init arg 2) |
//! | +0x30 | TargetManager* scorer (Init arg 3), may be null |
//! | +0x34 | active (u8) |
//! | +0x38 | status ([`Status`]) |

use super::sort;

/// Task status, field +0x38. Names at 0x9b0ddc ("idle", "working", "done",
/// "failed"), also the SDL save values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Status {
    Idle = 0,
    Working = 1,
    Done = 2,
    Failed = 3,
}

impl Status {
    pub fn from_u32(v: u32) -> Option<Status> {
        Some(match v {
            0 => Status::Idle,
            1 => Status::Working,
            2 => Status::Done,
            3 => Status::Failed,
            _ => return None,
        })
    }
    /// Name as stored in saves (table 0x9b0ddc).
    pub fn name(self) -> &'static str {
        ["idle", "working", "done", "failed"][self as usize]
    }
}

/// What a task does with a reaction request (vtable slot 19, called from
/// slot 15 `ReactTo`): `Handled` means the current task keeps running and
/// the behaviour does nothing more; `PassOn` lets the behaviour react.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    /// Constant 1 (0x7e1980) or a task rule.
    Handled,
    /// Constant 0 (0x493f40), the base.
    PassOn,
    /// Task-specific rule at this address (see the task's module/docs).
    Rule(u32),
}

/// Every concrete task class (`Game::AI::<name>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TaskKind {
    AttackEntityInZone,
    AttackEntity,
    AttackQuest,
    BuffEntity,
    Casting,
    CollectDuty,
    CollectLoot,
    ExploreQuest,
    GoHome,
    GoSafetyBuildingFear,
    GoSafetyBuilding,
    Guard,
    HealEntity,
    Hunting,
    Patrol,
    PayDuty,
    ProtectEntity,
    ProtectQuest,
    Purchase,
    Pursue,
    RandomWalk,
    RepairBuilding,
    Rotate,
    SearchAdventure,
    Sleep,
    StationaryAttack,
    Theft,
    UndergoTreatment,
    UseBuilding,
    Waiting,
    Walk,
    WaypointBold,
    WaypointTimid,
}

/// Static facts about one task class, from its vtable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaskInfo {
    pub kind: TaskKind,
    /// Type name returned by slots 4/5 (compared by pointer in the exe).
    pub type_name: &'static str,
    /// Primary vtable address.
    pub vtable: u32,
    /// Constructor address (0 = not traced).
    pub ctor: u32,
    /// Slots 20/21 are real (CollectCandidates/MakeOffer), so the task can
    /// be offered by [`evaluate`]. Others are started directly with params.
    pub selectable: bool,
    /// Slot 16: skip candidates whose score is <= 0 (0x6e49c0 returns 1;
    /// 0x40a770 and the task-specific ones return 0).
    pub skip_nonpositive: bool,
    /// Slot 19 (reaction handler).
    pub reaction: Reaction,
    /// This task's money rules are in `crate::economy` (duty, prices).
    pub economy: bool,
}

const fn ti(
    kind: TaskKind,
    type_name: &'static str,
    vtable: u32,
    ctor: u32,
    selectable: bool,
    skip_nonpositive: bool,
    reaction: Reaction,
) -> TaskInfo {
    TaskInfo { kind, type_name, vtable, ctor, selectable, skip_nonpositive, reaction, economy: false }
}

use Reaction::{Handled, PassOn, Rule};
use TaskKind as K;

/// The catalogue, one row per class (vtables from classes.json, slot
/// values read from the vtables).
pub const TASKS: &[TaskInfo] = &[
    ti(K::AttackEntityInZone, "AttackEntityInZoneTask", 0x8936d4, 0x50a3e0, true, false, Rule(0x50ac70)),
    ti(K::AttackEntity, "AttackEntityTask", 0x893844, 0x50bc50, true, true, Rule(0x50c4d0)),
    ti(K::AttackQuest, "AttackQuest", 0x893074, 0x5057e0, true, true, Rule(0x5059c0)),
    ti(K::BuffEntity, "BuffEntityTask", 0x8939ac, 0x50d850, true, false, Handled),
    ti(K::Casting, "CastingTask", 0x893aa4, 0x50ed50, true, true, Rule(0x50ef50)),
    TaskInfo { economy: true, ..ti(K::CollectDuty, "CollectDutyTask", 0x893bac, 0x50fb70, true, true, PassOn) },
    ti(K::CollectLoot, "CollectLootTask", 0x895764, 0x529070, true, true, PassOn),
    ti(K::ExploreQuest, "ExploreQuest", 0x892e44, 0x503f20, true, true, Rule(0x5040d0)),
    ti(K::GoHome, "GoHomeTask", 0x893d34, 0x510dd0, false, true, Handled),
    ti(K::GoSafetyBuildingFear, "GoSafetyBuildingFearTask", 0x893ecc, 0x511940, true, false, Handled),
    ti(K::GoSafetyBuilding, "GoSafetyBuildingTask", 0x893e34, 0x511760, true, false, Rule(0x512b70)),
    ti(K::Guard, "GuardTask", 0x89565c, 0x527b50, false, true, PassOn),
    ti(K::HealEntity, "HealEntityTask", 0x89346c, 0x508d00, true, false, Handled),
    ti(K::Hunting, "HuntingTask", 0x8941bc, 0x515620, false, true, Rule(0x515310)),
    ti(K::Patrol, "PatrolTask", 0x8954f4, 0x526a90, false, true, Rule(0x526c90)),
    TaskInfo { economy: true, ..ti(K::PayDuty, "PayDutyTask", 0x8942ec, 0x515c30, true, false, PassOn) },
    ti(K::ProtectEntity, "ProtectEntityTask", 0x89442c, 0x517ae0, false, true, Rule(0x517440)),
    ti(K::ProtectQuest, "ProtectQuest", 0x892c2c, 0x5027d0, true, true, Rule(0x502750)),
    ti(K::Purchase, "PurchaseTask", 0x8945ac, 0x518c90, true, false, PassOn),
    ti(K::Pursue, "PursueTask", 0x8932a4, 0x507d80, false, true, PassOn),
    ti(K::RandomWalk, "RandomWalkTask", 0x89318c, 0x506f80, false, true, PassOn),
    ti(K::RepairBuilding, "RepairBuildingTask", 0x8946cc, 0x51ae30, true, true, Rule(0x51b270)),
    // ctor 0x51c590 (REA: 0x51c8f0 lies inside the dtor 0x51c870).
    ti(K::Rotate, "RotateTask", 0x894854, 0x51c590, false, true, PassOn),
    ti(K::SearchAdventure, "SearchAdventureTask", 0x894914, 0x51d8f0, false, true, Rule(0x51d570)),
    ti(K::Sleep, "SleepTask", 0x894a5c, 0x51e750, false, true, Rule(0x51e630)),
    ti(K::StationaryAttack, "StationaryAttackTask", 0x894b8c, 0x51f130, true, true, PassOn),
    ti(K::Theft, "TheftTask", 0x894cb4, 0x520020, true, true, PassOn),
    ti(K::UndergoTreatment, "UndergoTreatmentTask", 0x894dd4, 0x521400, true, false, Rule(0x521cf0)),
    ti(K::UseBuilding, "UseBuildingTask", 0x894f3c, 0x5227d0, false, true, PassOn),
    ti(K::Waiting, "WaitingTask", 0x8950ac, 0x5237d0, false, true, PassOn),
    ti(K::Walk, "WalkTask", 0x89516c, 0x523d10, false, true, PassOn),
    ti(K::WaypointBold, "WaypointBoldTask", 0x895224, 0x525780, false, true, Rule(0x524db0)),
    ti(K::WaypointTimid, "WaypointTimidTask", 0x8953dc, 0x525ef0, false, true, Handled),
];

impl TaskKind {
    pub fn info(self) -> &'static TaskInfo {
        TASKS.iter().find(|t| t.kind == self).expect("every kind has a row")
    }
    pub fn type_name(self) -> &'static str {
        self.info().type_name
    }
    /// Lookup by the class/type name ("AttackEntityTask"); also accepts
    /// the name without the `Task` suffix.
    pub fn from_name(name: &str) -> Option<TaskKind> {
        TASKS
            .iter()
            .find(|t| t.type_name.eq_ignore_ascii_case(name) || t.type_name.strip_suffix("Task").is_some_and(|s| s.eq_ignore_ascii_case(name)))
            .map(|t| t.kind)
    }
    /// Localisation key of the task's display name (slot 6), e.g.
    /// `#ai_AttackEntityTask`. AttackEntity in mode 3 uses
    /// `#ai_AttackDefenceTask` (OnStart 0x50c600).
    pub fn loc_key(self) -> String {
        format!("#ai_{}", self.type_name())
    }
}

/// Behaviour classes that own task sets (`Game::AI::<name>`). The sets
/// are built in the constructors and are hard-coded: no `.def` lists tasks.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BehaviourClass {
    Hero,
    HeroMonster,
    Taxer,
    SecurityGuardMonster,
    Peasant,
    GuardTower,
    Guard,
    Caravan,
}

/// Strategy ids (table 0x9b0ab0, `crate::behaviour::ids::Strategy`): group 0 runs player /
/// script orders ("golem"), group 1 the unit's own life ("everyday").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Golem = 0,
    Everyday = 1,
}

const HERO_G0: &[TaskKind] =
    &[K::WaypointBold, K::WaypointTimid, K::AttackEntity, K::AttackEntityInZone, K::GoHome, K::ProtectEntity, K::GoSafetyBuilding];

impl BehaviourClass {
    /// From the `.def` component name (`Behaviour.HeroBehaviour`, ...).
    pub fn from_component(name: &str) -> Option<Self> {
        let n = name.strip_prefix("Behaviour.").unwrap_or(name);
        Some(match n {
            "HeroBehaviour" => Self::Hero,
            "HeroMonsterBehaviour" => Self::HeroMonster,
            "TaxerBehaviour" => Self::Taxer,
            "SecurityGuardMonsterBehaviour" => Self::SecurityGuardMonster,
            "PeasantBehaviour" => Self::Peasant,
            "GuardTowerBehaviour" => Self::GuardTower,
            "GuardBehaviour" => Self::Guard,
            "CaravanBehaviour" => Self::Caravan,
            _ => return None,
        })
    }

    /// Constructor that builds the sets.
    pub fn ctor(self) -> u32 {
        match self {
            Self::Hero => 0x4e6da0,
            Self::HeroMonster => 0x4e5200,
            Self::Taxer => 0x4e36e0,
            Self::SecurityGuardMonster => 0x4e3fd0,
            Self::Peasant => 0x4e4980,
            Self::GuardTower => 0x4e79f0,
            Self::Guard => 0x4e8030,
            Self::Caravan => 0x4e8840,
        }
    }

    /// Tasks of a strategy group, in insertion order (Behaviour +0x58 for
    /// group 0, +0x5c for group 1; AddTask 0x4b88b0 skips duplicates by
    /// type name, FindTask 0x4b3f90 looks them up by type name).
    pub fn group(self, s: Strategy) -> &'static [TaskKind] {
        match (self, s) {
            (Self::Hero | Self::HeroMonster, Strategy::Golem) => HERO_G0,
            (Self::Hero, Strategy::Everyday) => &[
                K::AttackQuest,
                K::ProtectQuest,
                K::ExploreQuest,
                K::Theft,
                K::Casting,
                K::BuffEntity,
                K::HealEntity,
                K::AttackEntity,
                K::SearchAdventure,
                K::RandomWalk,
                K::CollectLoot,
                K::PayDuty,
                K::Purchase,
                K::UndergoTreatment,
                K::GoSafetyBuilding,
                K::GoSafetyBuildingFear,
            ],
            (Self::HeroMonster, Strategy::Everyday) => &[K::Hunting, K::BuffEntity, K::AttackEntity, K::Sleep],
            (Self::Taxer, Strategy::Everyday) => {
                &[K::PayDuty, K::CollectDuty, K::AttackEntity, K::Waiting, K::RandomWalk, K::GoSafetyBuilding, K::GoSafetyBuildingFear]
            }
            (Self::SecurityGuardMonster, Strategy::Everyday) => &[K::Patrol],
            (Self::Peasant, Strategy::Everyday) => {
                &[K::RandomWalk, K::RepairBuilding, K::AttackEntity, K::GoSafetyBuilding, K::GoSafetyBuildingFear]
            }
            (Self::GuardTower, Strategy::Everyday) => &[K::Waiting, K::StationaryAttack],
            (Self::Guard, Strategy::Everyday) => &[K::AttackEntity, K::Patrol, K::GoSafetyBuilding],
            (Self::Caravan, Strategy::Golem) => &[K::WaypointTimid],
            (Self::Caravan, Strategy::Everyday) => &[K::PayDuty],
            _ => &[],
        }
    }

    /// The hero "choose list" (HeroBehaviour +0x234, pairs {param 0, task}),
    /// in order; ChooseBest 0x427c40 runs over it. Empty for other classes.
    pub fn choose_list(self) -> &'static [TaskKind] {
        match self {
            Self::Hero => &[K::AttackQuest, K::ProtectQuest, K::ExploreQuest, K::Theft, K::Casting, K::CollectLoot, K::AttackEntity],
            _ => &[],
        }
    }

    /// RandomWalk radii (min, max) set by the behaviour ctor via
    /// RandomWalk 0x5071a0(&min, &max). `None` if the class does not walk.
    pub fn random_walk_radii(self) -> Option<(f32, f32)> {
        match self {
            Self::Hero => Some((10.0, 15.0)),                 // 0x4e5e30
            Self::Taxer | Self::Peasant => Some((20.0, 25.0)), // 0x4e3250, 0x4e44c0
            _ => None,
        }
    }
}

/// Lifecycle state shared by every task (+0x34 active, +0x38 status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskBase {
    pub active: bool,
    pub status: Status,
}

impl Default for TaskBase {
    fn default() -> Self {
        TaskBase { active: false, status: Status::Idle }
    }
}

/// The hooks the lifecycle calls (vtable slots 8, 17, 22, 23).
pub trait Lifecycle<C: ?Sized> {
    fn base(&mut self) -> &mut TaskBase;
    /// Slot 8.
    fn validate(&self, ctx: &C) -> bool;
    /// Slot 22.
    fn on_start(&mut self, ctx: &mut C);
    /// Slot 23.
    fn on_stop(&mut self, ctx: &mut C);
    /// Slot 17, called after every stop (most tasks reset their static
    /// params here, so a stopped task forgets its target).
    fn reset(&mut self) {}
}

/// `Task::Start` 0x426bf0. If the task is already active it is stopped
/// first (logged as "(task active)"). A failed Validate is only logged:
/// the task starts anyway. Returns the validate result.
pub fn start<C: ?Sized, T: Lifecycle<C> + ?Sized>(t: &mut T, ctx: &mut C) -> bool {
    if t.base().active {
        stop(t, ctx);
    }
    let valid = t.validate(ctx);
    t.base().active = true;
    t.on_start(ctx);
    valid
}

/// `Task::Stop` 0x426a60: if active, OnStop, then active = 0, status =
/// idle, then the reset hook.
pub fn stop<C: ?Sized, T: Lifecycle<C> + ?Sized>(t: &mut T, ctx: &mut C) {
    if t.base().active {
        t.on_stop(ctx);
        let b = t.base();
        b.active = false;
        b.status = Status::Idle;
        t.reset();
    }
}

/// An offer (`Game::AI::Success` base, vtable 0x88cebc; ctor 0x4b91c0):
/// score at +4 (f32) and the task type name at +8; subclasses add the
/// target / path. Returned by slot 21 MakeOffer, consumed by slot 9
/// Activate.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer<P> {
    pub score: f32,
    pub payload: P,
}

/// Score used for every candidate when the task has no scorer (+0x30 null).
pub const UNSCORED: f32 = 100.0;

/// `Task::Evaluate` 0x4271a0 → 0x426f90, after CollectCandidates (slot 20)
/// filled `cands`.
///
/// * No candidates: no offer.
/// * No scorer: candidates are tried in collection order with score 100.0;
///   the first non-null offer wins.
/// * With a scorer: each candidate is scored once, in collection order
///   (`TargetManager` vtable slot 3, called with the task's type name; the
///   float result is stored as f32), the (score, candidate) pairs are
///   sorted by score descending with the exe's `std::sort` ([`sort`]; not
///   stable for more than 32 candidates), then tried in that order: when
///   `skip_nonpositive` (slot 16) is set, a score that is not strictly
///   above 0 (including NaN) is skipped; the first non-null offer wins.
///
/// The engine also builds a `PathsFinder` (0x4f7a40) around the loop, so
/// path searches inside MakeOffer share one finder (no visible effect).
pub fn evaluate<C, P>(
    cands: &[C],
    mut scorer: Option<&mut dyn FnMut(&C) -> f64>,
    skip_nonpositive: bool,
    mut make_offer: impl FnMut(f32, &C) -> Option<P>,
) -> Option<Offer<P>> {
    if cands.is_empty() {
        return None;
    }
    let Some(score) = scorer.as_mut() else {
        return cands.iter().find_map(|c| make_offer(UNSCORED, c).map(|p| Offer { score: UNSCORED, payload: p }));
    };
    let mut pairs: Vec<(f32, usize)> = cands.iter().enumerate().map(|(i, c)| (score(c) as f32, i)).collect();
    sort::msvc_sort_desc(&mut pairs);
    for &(s, i) in &pairs {
        // 0x4270ef: fldz; fcomp score; test ah,5; jp skip -> only a score
        // strictly above 0 is offered (NaN is skipped too).
        if skip_nonpositive && !(s > 0.0) {
            continue;
        }
        if let Some(p) = make_offer(s, &cands[i]) {
            return Some(Offer { score: s, payload: p });
        }
    }
    None
}

/// `ChooseBest` 0x427c40: evaluate every (param, task) entry in order and
/// keep the offer with the strictly highest score; ties (and NaN) keep the
/// earlier entry. Returns the winning entry index and its offer.
pub fn choose_best<P>(offers: impl IntoIterator<Item = Option<Offer<P>>>) -> Option<(usize, Offer<P>)> {
    let mut best: Option<(usize, Offer<P>)> = None;
    for (i, o) in offers.into_iter().enumerate() {
        let Some(o) = o else { continue };
        match &best {
            Some((_, b)) if !(o.score > b.score) => {}
            _ => best = Some((i, o)),
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_complete() {
        assert_eq!(TASKS.len(), 33);
        for t in TASKS {
            assert_eq!(t.kind.info().type_name, t.type_name);
            assert_eq!(TaskKind::from_name(t.type_name), Some(t.kind));
        }
        assert_eq!(TaskKind::from_name("Sleep"), Some(TaskKind::Sleep));
        assert!(!TaskKind::Purchase.info().skip_nonpositive);
        assert!(TaskKind::AttackEntity.info().skip_nonpositive);
        assert_eq!(TaskKind::AttackEntity.loc_key(), "#ai_AttackEntityTask");
        // every selectable task has candidates
        assert!(TASKS.iter().filter(|t| t.selectable).count() == 18);
    }

    /// Ctors checked with REA decompile-all: each calls the base ctor
    /// 0x426850 and stores the class vtable.
    #[test]
    fn catalogue_ctors_rea() {
        assert_eq!(TaskKind::Rotate.info().ctor, 0x51c590);
        assert_eq!(TaskKind::UseBuilding.info().ctor, 0x5227d0);
        assert!(TASKS.iter().all(|t| t.ctor != 0));
    }

    #[test]
    fn hero_sets() {
        let h = BehaviourClass::Hero;
        assert_eq!(h.group(Strategy::Everyday).len(), 16);
        assert_eq!(h.group(Strategy::Golem).len(), 7);
        assert_eq!(h.choose_list().len(), 7);
        for k in h.choose_list() {
            assert!(k.info().selectable);
        }
        assert_eq!(BehaviourClass::from_component("Behaviour.GuardTowerBehaviour"), Some(BehaviourClass::GuardTower));
    }

    struct T {
        b: TaskBase,
        log: Vec<&'static str>,
        valid: bool,
    }
    impl Lifecycle<()> for T {
        fn base(&mut self) -> &mut TaskBase {
            &mut self.b
        }
        fn validate(&self, _: &()) -> bool {
            self.valid
        }
        fn on_start(&mut self, _: &mut ()) {
            self.log.push("start");
            self.b.status = Status::Working;
        }
        fn on_stop(&mut self, _: &mut ()) {
            self.log.push("stop");
        }
        fn reset(&mut self) {
            self.log.push("reset");
        }
    }

    #[test]
    fn lifecycle_order() {
        let mut t = T { b: TaskBase::default(), log: vec![], valid: false };
        assert!(!start(&mut t, &mut ()));
        assert!(t.b.active);
        t.valid = true;
        assert!(start(&mut t, &mut ()));
        assert_eq!(t.log, ["start", "stop", "reset", "start"]);
        stop(&mut t, &mut ());
        stop(&mut t, &mut ());
        assert_eq!(t.log.len(), 6);
        assert_eq!(t.b, TaskBase { active: false, status: Status::Idle });
    }

    #[test]
    fn evaluate_rules() {
        let c = [10u32, 20, 30, 40];
        // no scorer: first acceptable in collection order, score 100
        let o = evaluate(&c, None, true, |_, &x| (x >= 20).then_some(x)).unwrap();
        assert_eq!((o.score, o.payload), (100.0, 20));
        // scorer: highest score first; non-positive skipped when asked
        let mut sc = |x: &u32| match *x {
            10 => 5.0,
            20 => -1.0,
            30 => 7.5,
            _ => 0.0,
        };
        let o = evaluate(&c, Some(&mut sc), true, |_, &x| (x != 30).then_some(x)).unwrap();
        assert_eq!((o.score, o.payload), (5.0, 10));
        let mut tried = vec![];
        let none: Option<Offer<u32>> = evaluate(&c, Some(&mut sc), false, |s, &x| {
            tried.push((s, x));
            None
        });
        assert!(none.is_none());
        assert_eq!(tried, [(7.5, 30), (5.0, 10), (0.0, 40), (-1.0, 20)]);
        // the score is rounded to f32 before use
        let mut sc2 = |_: &u32| 0.1f64;
        let o = evaluate(&c[..1], Some(&mut sc2), true, |_, &x| Some(x)).unwrap();
        assert_eq!(o.score, 0.1f32);
        // NaN is skipped when slot 16 is set, offered otherwise
        let mut nan = |_: &u32| f64::NAN;
        assert!(evaluate(&c[..1], Some(&mut nan), true, |_, &x| Some(x)).is_none());
        assert!(evaluate(&c[..1], Some(&mut nan), false, |_, &x| Some(x)).is_some());
    }

    #[test]
    fn choose_best_ties_keep_first() {
        let r = choose_best([None, Some(Offer { score: 3.0, payload: 'a' }), Some(Offer { score: 3.0, payload: 'b' }), Some(Offer { score: 2.0, payload: 'c' })]);
        assert_eq!(r.map(|(i, o)| (i, o.payload)), Some((1, 'a')));
        let r = choose_best([Some(Offer { score: 1.0, payload: 'a' }), Some(Offer { score: 4.0, payload: 'b' })]);
        assert_eq!(r.map(|(i, _)| i), Some(1));
        assert!(choose_best::<u8>([None, None]).is_none());
    }
}
