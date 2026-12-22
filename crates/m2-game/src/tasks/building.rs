//! Tasks that walk a unit into a building and keep it there for a while:
//! `UseBuildingTask` (the engine part) and its users PurchaseTask,
//! GoHomeTask, GoSafetyBuildingTask (+Fear) and UndergoTreatmentTask. Each
//! user owns a UseBuildingTask and a *movement* object (what happens inside).
//!
//! What a unit buys (PurchaseMovement's buy calls, candidate buildings of
//! PurchaseTask 0x5194f0) is in `crate::targets::purchase` and
//! `crate::economy`; this module keeps
//! the timing and the task rules.

use super::framework::{Reaction, Status};
use super::geom::health_percent;
use m2_sim::timers;

/// `Game::AI::UseBuildingTask` (vtable 0x894f3c). +0x3c abort, +0x3d
/// inside, +0x3e exit requested, +0x40 WalkTask (to the "door_p" bone, found
/// by 0x5441b0), +0xac periodic, +0xb0 abort functor, +0xb4 movement, +0xb8
/// building. Process 0x522e40 runs these phases:
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsePhase {
    /// Walking to the door. Every 0.2 s the abort functor is checked (→
    /// done). Failed when the building is gone or 0x44a1c0(building) holds.
    Walking,
    /// At the door: wait until the unit may enter (0x4c6a00), then hide it
    /// (visibility fade between `m2UseBuildingMovement_MinVisibility` 0 and
    /// `MaxVisibility` 1 over `m2Unit_DisappearanceTimeInBuilding`, shipped
    /// 0.5 s; 0x716a60/0x716c90/0x56c2f0/0x56ba80) and call movement OnEnter
    /// (slot 5).
    Entering,
    /// Inside: done when movement IsDone (slot 8) or an exit was requested.
    Inside,
    /// Leaving: movement OnLeft (slot 6), unit shown again (0x4c6ee0).
    Leaving,
}

/// UseBuildingTask OnNotify 0x522630: notify 0x49 (building attacked?) or
/// 0x5d with argument 3 request an exit unless the building is a castle;
/// 0x5d/3 while the movement state is 4 aborts instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseNotify {
    Ignore,
    RequestExit,
    Abort,
}

pub fn use_building_notify(code: u32, arg: u32, movement_state: u32, building_is_castle: bool) -> UseNotify {
    match code {
        0x49 if movement_state != 4 && !building_is_castle => UseNotify::RequestExit,
        0x5d if arg == 3 && movement_state == 4 => UseNotify::Abort,
        0x5d if arg == 3 && !building_is_castle => UseNotify::RequestExit,
        _ => UseNotify::Ignore,
    }
}

/// `PurchaseMovement` (vtable 0x88e570): OnEnter 0x4c52f0 sets the deadline
/// now + `m2PurchaseMovement_BuyingTime` (shipped 7 s) and does the buying
/// (economy); IsDone 0x4c5050 when the deadline has passed and the purchase
/// flag (+0x14) is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PurchaseMovement {
    pub deadline: i64,
    pub bought: bool,
}

impl PurchaseMovement {
    pub fn on_enter(&mut self, now: i64, buying_time: f32, bought: bool) {
        self.deadline = timers::set(now, buying_time);
        self.bought = bought;
    }
    pub fn is_done(&self, now: i64) -> bool {
        now >= self.deadline && self.bought
    }
}

/// `GoSafetyBuildingStaticParams`: +4 `to_castle`, +5 `stay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GoSafetyParams {
    /// Go to the first castle of the own kingdom (else a safe building).
    pub to_castle: bool,
    /// Copied to the task's +0x3c: ignore every reaction.
    pub stay: bool,
}

/// Where GoSafetyBuilding's CollectCandidates 0x512bc0 looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetySource {
    /// `GoSafetyBuildingTestFunctor` (built with 0x718080(owner)) over the
    /// building observer list (scene ext 0xacad98, +0x38..+0x3c), in order.
    SafeBuildings,
    /// Peasants: only their home building (0x429480(owner) +0x58).
    Home,
    /// The first castle of the own kingdom in building-observer order.
    Castle,
}

pub fn go_safety_source(p: GoSafetyParams, is_peasant: bool) -> SafetySource {
    if p.to_castle {
        SafetySource::Castle
    } else if is_peasant {
        SafetySource::Home
    } else {
        SafetySource::SafeBuildings
    }
}

/// Call sites of GoSafetyBuilding with their params (behaviour side):
/// golem order 0x4b4e40 (false, true); hero 0x4e61e0 (true, -) and 0x4e6370
/// (false, -); peasant 0x4e48f0 (true) and 0x4e4830 (false); taxer 0x4e3650
/// (false); guard 0x4e8450 (true); fear 0x4b5a90 uses GoSafetyBuildingFear
/// (false, false).
pub const GO_SAFETY_CALLERS: &[(u32, &str)] = &[
    (0x4b4e40, "golem order: to_castle 0, stay 1"),
    (0x4e61e0, "hero: to_castle 1"),
    (0x4e6370, "hero: to_castle 0"),
    (0x4e48f0, "peasant: to_castle 1"),
    (0x4e4830, "peasant: to_castle 0"),
    (0x4e3650, "taxer: to_castle 0"),
    (0x4e8450, "guard: to_castle 1"),
    (0x4b5a90, "fear: GoSafetyBuildingFearTask, 0, 0"),
];

/// GoSafetyBuilding reaction vt19 0x512b70: with `stay`, or no entity, the
/// task keeps running; otherwise it keeps running only while health% <
/// `m2GoSafetyBuilding_OnDamage_Health` (50), else the behaviour reacts.
pub fn go_safety_reaction(stay: bool, entity: bool, hp: (f32, f32), on_damage_health: f32) -> Reaction {
    if stay || !entity || health_percent(hp.0, hp.1) < on_damage_health as f64 {
        Reaction::Handled
    } else {
        Reaction::PassOn
    }
}

/// GoSafetyBuildingMovement (vtable 0x894064) OnEnter 0x514340, normal mode
/// (+0x14, +0x16, +0x17 clear): a hero stays `time` seconds of its
/// `.sleep_in_guild {time}` component (`Game::SleepInGuild`, getter
/// 0x514e50), 10.0 s (0x87ff78) when the entity has none; the deadline is at
/// movement +0x20. Other units get no deadline here.
pub fn safety_stay_deadline(now: i64, is_hero: bool, sleep_in_guild: Option<f32>) -> Option<i64> {
    is_hero.then(|| timers::set(now, sleep_in_guild.unwrap_or(10.0)))
}

/// GoSafetyBuildingMovement OnEnter in the +0x14 mode: a hero is healed to
/// full (0x56d260(max)) and +0x24 = now + `m2GoSafetyBuildingMovement_DeleteTime`
/// (shipped 450 s); non-heroes go to 0x513fa0. What sets +0x14 and what the
/// +0x24 deadline does in IsDone 0x514450 (it looks up the home building and a
/// tag) is not traced. [U]
pub fn safety_delete_deadline(now: i64, delete_time: f32) -> i64 {
    timers::set(now, delete_time)
}

/// `Game::AI::UndergoTreatmentTask` (ctor 0x521400; vtable 0x894dd4).
pub mod undergo {
    use super::*;

    /// CollectCandidates 0x521d30: only when health% <=
    /// `m2UndergoTreatmentTask_PercentHealth` (default 80, **shipped 0**, so
    /// a stock game never offers it), then UndergoTreatmentTestFunctor over
    /// the building observer list.
    pub fn wants_treatment(hp: (f32, f32), percent_health: f32) -> bool {
        health_percent(hp.0, hp.1) <= percent_health as f64
    }
    /// Process 0x521c90: the UseBuilding status, except that when the task
    /// may be interrupted and health% >= 95 it is done.
    pub fn process(use_status: Status, can_interrupt: bool, hp: (f32, f32)) -> Status {
        if can_interrupt && 95.0 <= health_percent(hp.0, hp.1) {
            Status::Done
        } else {
            use_status
        }
    }
    /// vt19 0x521cf0: below 50 % health the task ignores reactions.
    pub fn reaction(hp: (f32, f32)) -> Reaction {
        if health_percent(hp.0, hp.1) < 50.0 {
            Reaction::Handled
        } else {
            Reaction::PassOn
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purchase_timing() {
        let mut m = PurchaseMovement::default();
        m.on_enter(1000, 7.0, true);
        assert!(!m.is_done(7999));
        assert!(m.is_done(8000));
        m.on_enter(1000, 7.0, false);
        assert!(!m.is_done(9000));
    }

    #[test]
    fn safety_rules() {
        assert_eq!(go_safety_source(GoSafetyParams { to_castle: false, stay: false }, true), SafetySource::Home);
        assert_eq!(go_safety_source(GoSafetyParams { to_castle: true, stay: false }, true), SafetySource::Castle);
        assert_eq!(go_safety_reaction(false, true, (40.0, 100.0), 50.0), Reaction::Handled);
        assert_eq!(go_safety_reaction(false, true, (50.0, 100.0), 50.0), Reaction::PassOn);
        assert_eq!(go_safety_reaction(true, true, (90.0, 100.0), 50.0), Reaction::Handled);
        assert_eq!(safety_stay_deadline(100, true, None), Some(10_100));
        assert_eq!(safety_stay_deadline(100, true, Some(7.0)), Some(7_100));
        assert_eq!(safety_stay_deadline(100, false, Some(7.0)), None);
    }

    #[test]
    fn undergo_rules() {
        assert!(!undergo::wants_treatment((1.0, 100.0), 0.0));
        assert!(undergo::wants_treatment((80.0, 100.0), 80.0));
        assert_eq!(undergo::process(Status::Working, true, (95.0, 100.0)), Status::Done);
        assert_eq!(undergo::process(Status::Working, false, (95.0, 100.0)), Status::Working);
        assert_eq!(undergo::reaction((49.0, 100.0)), Reaction::Handled);
    }

    #[test]
    fn use_notify() {
        assert_eq!(use_building_notify(0x49, 0, 1, false), UseNotify::RequestExit);
        assert_eq!(use_building_notify(0x49, 0, 1, true), UseNotify::Ignore);
        assert_eq!(use_building_notify(0x5d, 3, 4, true), UseNotify::Abort);
        assert_eq!(use_building_notify(0x5d, 2, 1, false), UseNotify::Ignore);
    }
}
