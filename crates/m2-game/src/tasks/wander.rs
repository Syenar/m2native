//! Idle / roaming tasks: WaitingTask, RandomWalkTask, HuntingTask (monster
//! roaming) and SearchAdventureTask (the hero's default task: walk somewhere
//! and look for something to do on the way).

use super::framework::Status;
use super::geom::{ring_point, P2};
use super::movement::{Mover, WalkParams, WalkTask};
use m2_sim::num::Lcg;
use m2_sim::timers::{self, Periodic};

/// `Game::AI::WaitingTask` (ctor 0x5237d0, size 0x48; vtable 0x8950ac).
/// +0x3c deadline, +0x44 `WaitingStaticParams` time (s).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct WaitingTask {
    pub time: f32,
    pub deadline: i64,
}

impl WaitingTask {
    /// OnStart 0x523780: status working, deadline = now + trunc(time·1000).
    pub fn on_start(&mut self, now: i64) -> Status {
        self.deadline = timers::set(now, self.time);
        Status::Working
    }
    /// Process 0x5235d0: done once the deadline has passed (deadline
    /// cleared), else the stored status.
    pub fn process(&mut self, now: i64, status: Status) -> Status {
        if self.deadline != 0 && now >= self.deadline {
            self.deadline = 0;
            Status::Done
        } else {
            status
        }
    }
}

/// `Game::AI::RandomWalkTask` (ctor 0x506f80; vtable 0x89318c). +0xa8/+0xac
/// centre, +0xb0 min, +0xb4 max (set by the behaviour through 0x5071a0 before
/// each start; vt17 resets the centre to FLT_MIN and the radii to −1).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct RandomWalkTask {
    pub center: P2,
    pub min: f32,
    pub max: f32,
    pub walk: WalkTask,
}

impl Default for RandomWalkTask {
    fn default() -> Self {
        RandomWalkTask { center: (f32::MIN_POSITIVE, f32::MIN_POSITIVE), min: -1.0, max: -1.0, walk: WalkTask::default() }
    }
}

impl RandomWalkTask {
    /// Validate: both radii set, `min <= max`, `max > 0`.
    pub fn validate(&self) -> bool {
        self.min != -1.0 && self.max != -1.0 && self.min <= self.max && self.max > 0.0
    }
    /// OnStart: centre = owner position, walk to [`ring_point`] (2 draws).
    pub fn on_start(&mut self, owner: P2, rng: &mut Lcg, mover: &mut dyn Mover) {
        self.center = owner;
        let p = ring_point(rng, self.center, self.min, self.max);
        self.walk = WalkTask::new(WalkParams::to(p));
        self.walk.on_start(mover);
    }
    pub fn process(&self, mover: &dyn Mover) -> Status {
        self.walk.process(mover)
    }
    /// vt17.
    pub fn reset(&mut self) {
        *self = RandomWalkTask { walk: self.walk.clone(), ..Default::default() };
    }
}

/// Sub-tasks the roaming tasks try when their update timer fires while
/// they are walking. Each try is `TryStart` 0x4272f0 on the sub-task: an
/// [`evaluate`](super::framework::evaluate) of that task with param 0; the
/// first one that yields an offer is activated and becomes the current
/// sub-task (the walk is stopped first).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    Heal,
    /// With `BuffEntityStaticParams { is_infinity: false }`.
    Buff,
    AttackEntity,
    CollectLoot,
}

/// SearchAdventureTask Process 0x51db30 order.
pub const SEARCH_ADVENTURE_ORDER: [Attempt; 4] = [Attempt::Heal, Attempt::Buff, Attempt::AttackEntity, Attempt::CollectLoot];
/// HuntingTask Process 0x5157e0 order (0x515000 then 0x5150a0).
pub const HUNTING_ORDER: [Attempt; 2] = [Attempt::Buff, Attempt::AttackEntity];

/// One update of a roaming task: the periodic timer is polled first,
/// always (so its random start draw happens even when not walking); only
/// when it fires and the current sub-task is the walk are the attempts made,
/// in order. Returns the attempt that started, if any; otherwise the caller
/// returns the current sub-task's Process status.
///
/// The timer (+0x3c) is zeroed only by the constructor: when the task is
/// started again later it fires on every update until its deadline,
/// advanced by one period per fire, has caught up with the clock.
pub fn roam_update(
    timer: &mut Periodic,
    period: f32,
    now: i64,
    rng: &mut Lcg,
    walking: bool,
    order: &[Attempt],
    mut try_start: impl FnMut(Attempt) -> bool,
) -> Option<Attempt> {
    if timer.poll(now, period, rng) && walking {
        return order.iter().copied().find(|&a| try_start(a));
    }
    None
}

/// Current sub-task of a roaming task.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum RoamSub {
    Walk(WalkTask),
    /// A sub-task started by [`roam_update`] or by a reaction.
    Other(Attempt),
}

/// `Game::AI::HuntingTask` (ctor 0x515620; vtable 0x8941bc): monster
/// roaming. +0x3c timer, +0x40 Walk, +0xac BuffEntity, +0x254 AttackEntity.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct HuntingTask {
    pub timer: Periodic,
    pub sub: Option<RoamSub>,
}

impl Default for HuntingTask {
    fn default() -> Self {
        HuntingTask { timer: Periodic::default(), sub: None }
    }
}

impl HuntingTask {
    /// OnStart 0x515840: walk to a ring point around the owner with
    /// `m2HuntingTask_MinDistance`/`MaxDistance` (12/20), distance −1,
    /// stop 1. Two draws.
    pub fn on_start(&mut self, owner: P2, min: f32, max: f32, rng: &mut Lcg, mover: &mut dyn Mover) {
        let p = ring_point(rng, owner, min, max);
        let mut w = WalkTask::new(WalkParams::to(p));
        w.on_start(mover);
        self.sub = Some(RoamSub::Walk(w));
    }
    /// Process 0x5157e0 with `m2HuntingTask_UpdateTime` (0.5). Returns
    /// `Some(attempt)` when a sub-task was started (status working), `None`
    /// when the caller should use the current sub-task's status.
    pub fn update(&mut self, period: f32, now: i64, rng: &mut Lcg, try_start: impl FnMut(Attempt) -> bool) -> Option<Attempt> {
        let walking = matches!(self.sub, Some(RoamSub::Walk(_)));
        let r = roam_update(&mut self.timer, period, now, rng, walking, &HUNTING_ORDER, try_start);
        if let Some(a) = r {
            self.sub = Some(RoamSub::Other(a));
        }
        r
    }
}

/// HuntingTask / SearchAdventureTask / ExploreQuest reaction (vt19
/// 0x515310, 0x51d570, 0x5040d0): ask the current sub-task first (its
/// ReactTo); if it does not handle it, look for an attack path to the entity
/// (0x4f8900 mode 0, inside a PathsFinder) and switch to AttackEntity with an
/// `AttackEntitySuccess` of score 100.0 for that target. Always "handled".
/// Returns true when the switch to AttackEntity happens. [I] for the case
/// where no path is found (taken as: no switch).
pub fn roam_reaction(sub_handles: bool, attack_path_found: bool) -> bool {
    !sub_handles && attack_path_found
}

/// `Game::AI::SearchAdventureTask` (ctor 0x51d8f0, size 0x734; vtable
/// 0x894914): the hero's default task (HeroBehaviour starts it when
/// ChooseBest finds nothing, 0x4e6150). +0x3c timer, +0x40 Walk, +0xac
/// BuffEntity, +0x254 HealEntity, +0x3dc CollectLoot, +0x580 AttackEntity.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct SearchAdventureTask {
    pub timer: Periodic,
    pub sub: Option<RoamSub>,
}

/// The elixir draw in SearchAdventure OnStart: one synced draw, drink the
/// first usable type-6 elixir when `u <= 0.5` (fcomp 0.5, `test ah,0x41`).
pub fn adventure_elixir_roll(rng: &mut Lcg) -> bool {
    rng.unit() <= 0.5
}

impl SearchAdventureTask {
    /// Walk radii from the Behaviour extender (+0x70 → +0x60/+0x64),
    /// ordered so that min <= max (a tie keeps the first as min).
    pub fn radii(a: f32, b: f32) -> (f32, f32) {
        if b < a {
            (b, a)
        } else {
            (a, b)
        }
    }

    /// OnStart 0x51dbd0: walk to a ring point around the owner (2 draws),
    /// play the start sound (0x680820), then the elixir draw (1 draw,
    /// unconditional). Returns whether to drink a type-6 elixir.
    pub fn on_start(&mut self, owner: P2, radii: (f32, f32), rng: &mut Lcg, mover: &mut dyn Mover) -> bool {
        let (min, max) = Self::radii(radii.0, radii.1);
        let p = ring_point(rng, owner, min, max);
        let mut w = WalkTask::new(WalkParams::to(p));
        w.on_start(mover);
        self.sub = Some(RoamSub::Walk(w));
        adventure_elixir_roll(rng)
    }

    /// Process 0x51db30 with `m2SearchAdventureTask_UpdateTime` (0.5).
    pub fn update(&mut self, period: f32, now: i64, rng: &mut Lcg, try_start: impl FnMut(Attempt) -> bool) -> Option<Attempt> {
        let walking = matches!(self.sub, Some(RoamSub::Walk(_)));
        let r = roam_update(&mut self.timer, period, now, rng, walking, &SEARCH_ADVENTURE_ORDER, try_start);
        if let Some(a) = r {
            self.sub = Some(RoamSub::Other(a));
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::super::movement::tests::FakeMover;
    use super::*;

    #[test]
    fn waiting() {
        let mut w = WaitingTask { time: 1.5, deadline: 0 };
        assert_eq!(w.on_start(100), Status::Working);
        assert_eq!(w.deadline, 1600);
        assert_eq!(w.process(1599, Status::Working), Status::Working);
        assert_eq!(w.process(1600, Status::Working), Status::Done);
        assert_eq!(w.deadline, 0);
    }

    #[test]
    fn random_walk_validate() {
        let mut r = RandomWalkTask::default();
        assert!(!r.validate());
        r.min = 10.0;
        r.max = 15.0;
        assert!(r.validate());
        r.min = 16.0;
        assert!(!r.validate());
        let mut m = FakeMover::default();
        let mut rng = Lcg::new(5);
        r.min = 10.0;
        r.on_start((0.0, 0.0), &mut rng, &mut m);
        assert_eq!(rng.counter, 2);
        r.reset();
        assert_eq!((r.min, r.max), (-1.0, -1.0));
    }

    #[test]
    fn roam_poll_order() {
        let mut t = Periodic::default();
        let mut rng = Lcg::new(1);
        // first poll: random start (1 draw) and fire; not walking → no tries
        let mut tried = vec![];
        assert_eq!(roam_update(&mut t, 0.5, 1000, &mut rng, false, &SEARCH_ADVENTURE_ORDER, |a| { tried.push(a); false }), None);
        assert_eq!(rng.counter, 1);
        assert!(tried.is_empty());
        // fires again only at the deadline; tries in order until one starts
        let d = t.deadline;
        assert_eq!(roam_update(&mut t, 0.5, d - 1, &mut rng, true, &SEARCH_ADVENTURE_ORDER, |_| true), None);
        let r = roam_update(&mut t, 0.5, d, &mut rng, true, &SEARCH_ADVENTURE_ORDER, |a| {
            tried.push(a);
            a == Attempt::AttackEntity
        });
        assert_eq!(r, Some(Attempt::AttackEntity));
        assert_eq!(tried, [Attempt::Heal, Attempt::Buff, Attempt::AttackEntity]);
        assert_eq!(t.deadline, d + 500);
        // stale deadline after a long pause: fires on each call
        let mut fires = 0;
        for _ in 0..3 {
            if roam_update(&mut t, 0.5, d + 10_000, &mut rng, true, &HUNTING_ORDER, |_| true).is_some() {
                fires += 1;
            }
        }
        assert_eq!(fires, 3);
        assert_eq!(rng.counter, 1);
    }

    #[test]
    fn search_adventure_start_draws() {
        let mut s = SearchAdventureTask::default();
        let mut m = FakeMover::default();
        let mut rng = Lcg::new(42);
        let mut probe = rng;
        probe.next_raw();
        probe.next_raw();
        let want = probe.unit() <= 0.5;
        assert_eq!(s.on_start((5.0, 5.0), (15.0, 10.0), &mut rng, &mut m), want);
        assert_eq!(rng.counter, 3);
        assert_eq!(SearchAdventureTask::radii(15.0, 10.0), (10.0, 15.0));
        assert!(matches!(s.sub, Some(RoamSub::Walk(_))));
    }
}
