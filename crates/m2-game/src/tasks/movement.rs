//! Movement tasks: WalkTask, RotateTask, PursueTask. They drive the unit's
//! mover through a path handle (m2-sim owns the mover; this module only
//! needs the [`Mover`] trait).

use super::framework::Status;
use super::geom::{dist2d, P2};
use m2_sim::num::st;
use m2_sim::timers;

/// PathHandle status bits (docs/simulation.md §2): 2 found, 4 not found,
/// 8 moving, 0x10 done, 0x20 failed.
pub mod bits {
    pub const FOUND: u32 = 0x2;
    pub const NOT_FOUND: u32 = 0x4;
    pub const MOVING: u32 = 0x8;
    pub const DONE: u32 = 0x10;
    pub const FAILED: u32 = 0x20;
}

/// Opaque mover handle.
pub type MoveHandle = u32;

/// The handle value a WalkTask holds before its first walk (ctor) ...
pub const HANDLE_NONE: MoveHandle = 0x1000_1000;
/// ... after it released its walk (OnStop) ...
pub const HANDLE_RELEASED: MoveHandle = 0x2000_2000;
/// ... and in the destructor.
pub const HANDLE_DEAD: MoveHandle = 0x3000_3000;

/// The IMover calls the tasks make (IMover vtable slots: 11 Create,
/// 12 IsValid, 13 Release, 14 GetStatus, 15 GetFlags, 16 SetFlags,
/// 17 SetTarget, 18 SetDistance, 21 Move, 22 SetOrient, 23 Rotate, 24 Stop).
pub trait Mover {
    /// WalkTask OnStart 0x5243f0: (create the handle if needed,) set flag
    /// bit 1, SetTarget(point), SetDistance(distance; −1 = to the point),
    /// Move. Returns the handle.
    fn walk(&mut self, point: P2, distance: f32) -> MoveHandle;
    /// RotateTask OnStart 0x51cb10: SetOrient(point), Rotate.
    fn rotate(&mut self, point: P2) -> MoveHandle;
    /// GetStatus ([`bits`]).
    fn status(&self, h: MoveHandle) -> u32;
    /// Stop + Release.
    fn stop(&mut self, h: MoveHandle);
}

/// Status mapping shared by Walk (0x5243b0) and Rotate (0x51cad0).
pub fn handle_status(s: u32) -> Status {
    if s & bits::DONE != 0 {
        Status::Done
    } else if s & (bits::NOT_FOUND | bits::FAILED) != 0 {
        Status::Failed
    } else {
        Status::Working
    }
}

/// `WalkStaticParams` (+4/+8 point, +0xc distance, +0x10 stop flag).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct WalkParams {
    pub point: P2,
    /// Stop this far from the point; −1 = walk to the point.
    pub distance: f32,
    /// Stop the mover when the task stops (OnStop 0x524490).
    pub stop_at_end: bool,
}

impl WalkParams {
    pub fn to(point: P2) -> Self {
        WalkParams { point, distance: -1.0, stop_at_end: true }
    }
}

/// `Game::AI::WalkTask` (ctor 0x523d10, size 0x6c; vtable 0x89516c).
/// Fields: +0x40/+0x44 point, +0x48 distance, +0x4c stop flag, +0x50
/// tick timer, +0x68 handle.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct WalkTask {
    pub params: WalkParams,
    pub handle: MoveHandle,
}

impl Default for WalkTask {
    fn default() -> Self {
        WalkTask { params: WalkParams::to((0.0, 0.0)), handle: HANDLE_NONE }
    }
}

impl WalkTask {
    pub fn new(params: WalkParams) -> Self {
        WalkTask { params, handle: HANDLE_NONE }
    }
    /// OnStart 0x5243f0 (also starts a per-tick timer, see
    /// [`walk_wakes_behaviour`]).
    pub fn on_start(&mut self, mover: &mut dyn Mover) {
        self.handle = mover.walk(self.params.point, self.params.distance);
    }
    /// Process 0x5243b0.
    pub fn process(&self, mover: &dyn Mover) -> Status {
        handle_status(mover.status(self.handle))
    }
    /// OnStop 0x524490: only when the stop flag is set (PursueTask clears
    /// it so the unit keeps moving while it re-targets).
    pub fn on_stop(&mut self, mover: &mut dyn Mover) {
        if self.params.stop_at_end {
            mover.stop(self.handle);
            self.handle = HANDLE_RELEASED;
        }
    }
}

/// WalkTask's tick timer 0x5244e0: when the behaviour is waiting for a
/// result (Behaviour ext byte +0x18) and the handle reports done, failed or
/// not found (`status & 0x34`), it sets Behaviour +0x31 so the behaviour
/// thinks on the next update instead of waiting for its period.
pub fn walk_wakes_behaviour(behaviour_waiting: bool, handle_status: u32) -> bool {
    behaviour_waiting && handle_status & (bits::NOT_FOUND | bits::DONE | bits::FAILED) != 0
}

/// `Game::AI::RotateTask` (ctor 0x51c8f0; vtable 0x894854): turn to face a
/// point. +0x40/+0x44 point, +0x60 handle.
#[derive(Debug, Clone, PartialEq)]
pub struct RotateTask {
    pub point: P2,
    pub handle: MoveHandle,
}

impl RotateTask {
    pub fn new(point: P2) -> Self {
        RotateTask { point, handle: HANDLE_NONE }
    }
    /// OnStart 0x51cb10.
    pub fn on_start(&mut self, mover: &mut dyn Mover) {
        self.handle = mover.rotate(self.point);
    }
    /// Process 0x51cad0.
    pub fn process(&self, mover: &dyn Mover) -> Status {
        handle_status(mover.status(self.handle))
    }
    /// OnStop 0x51cb60 (always stops).
    pub fn on_stop(&mut self, mover: &mut dyn Mover) {
        mover.stop(self.handle);
    }
}

/// `PathInfo` (ctor 0x4f77b0; 0x4f77e0(pos, slot, radius)): a destination
/// for buildings: point (x, y, z), door slot (−1 = none) and arrival radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathInfo {
    pub point: (f32, f32, f32),
    pub slot: i32,
    pub radius: f32,
}

impl Default for PathInfo {
    fn default() -> Self {
        PathInfo { point: (0.0, 0.0, 0.0), slot: -1, radius: 0.0 }
    }
}

/// What PursueTask sees of its target each update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PursueTarget {
    /// The soft link was cleared (target deleted).
    Gone,
    /// A unit (no Building extender) at this position.
    Unit(P2),
    /// A building: the goal is the PathInfo point.
    Building,
}

/// `PursueStaticParams` (ctor 0x504ed0): +4/+8 offset, +0xc is_infinity,
/// +0x10 PathInfo, +0x28 target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PursueParams {
    pub offset: P2,
    pub is_infinity: bool,
    pub path: PathInfo,
}

/// `Game::AI::PursueTask` (ctor 0x507d80, size 0xdc; vtable 0x8932a4):
/// follow a (moving) target, re-planning the walk when it has moved enough.
/// Fields: +0x3c offset, +0x44 PathInfo, +0x5c target, +0x64/+0x68 last
/// destination, +0x6c WalkTask, +0xd8 limit deadline.
#[derive(Debug, Clone, PartialEq)]
pub struct PursueTask {
    pub params: PursueParams,
    pub last: P2,
    /// Game ms; 0 = no limit.
    pub deadline: i64,
    pub walk: Option<WalkTask>,
}

impl PursueTask {
    /// Activate 0x507f10: copy the params; unless `is_infinity`, arm the
    /// give-up deadline now + `m2PursueTask_LimitTime` (shipped 10 s).
    pub fn activate(params: PursueParams, now: i64, limit_time: f32) -> Self {
        let deadline = if params.is_infinity { 0 } else { timers::set(now, limit_time) };
        PursueTask { params, last: (0.0, 0.0), deadline, walk: None }
    }

    fn goal(&self, target: PursueTarget) -> Option<P2> {
        match target {
            PursueTarget::Gone => None,
            PursueTarget::Unit(p) => Some((st(p.0 as f64 + self.params.offset.0 as f64), st(p.1 as f64 + self.params.offset.1 as f64))),
            PursueTarget::Building => Some((self.params.path.point.0, self.params.path.point.1)),
        }
    }

    /// StartWalk 0x507fe0: last = goal; stop the current walk; start a new
    /// WalkTask {last, distance = PathInfo radius, stop flag 0}. False if the
    /// target is gone.
    pub fn start_walk(&mut self, target: PursueTarget, mover: &mut dyn Mover) -> bool {
        let Some(g) = self.goal(target) else { return false };
        self.last = g;
        if let Some(mut w) = self.walk.take() {
            w.on_stop(mover);
        }
        let mut w = WalkTask::new(WalkParams { point: g, distance: self.params.path.radius, stop_at_end: false });
        w.on_start(mover);
        self.walk = Some(w);
        true
    }

    /// OnStart 0x5087f0.
    pub fn on_start(&mut self, target: PursueTarget, mover: &mut dyn Mover) {
        self.start_walk(target, mover);
    }

    /// Process 0x5080e0:
    /// 1. target gone → failed;
    /// 2. deadline passed → deadline = 0 and **idle** (0) is returned: the
    ///    parent reads this as "gave up" (AttackEntity then checks
    ///    `.black_out`);
    /// 3. re-plan when `0.2f·|last − owner| + 0.5 < |goal − last|` (strict,
    ///    2-D, NaN → no), failed if that is impossible;
    /// 4. otherwise the walk's status.
    pub fn process(&mut self, now: i64, owner: P2, target: PursueTarget, mover: &mut dyn Mover) -> Status {
        let Some(goal) = self.goal(target) else { return Status::Failed };
        if self.deadline != 0 && now >= self.deadline {
            self.deadline = 0;
            return Status::Idle;
        }
        if dist2d(self.last, owner) * 0.2f32 as f64 + 0.5 < dist2d(goal, self.last) && !self.start_walk(target, mover) {
            return Status::Failed;
        }
        match &self.walk {
            Some(w) => w.process(mover),
            None => Status::Failed,
        }
    }

    /// OnStop 0x507c30: set the walk's stop flag, then stop it (the unit
    /// halts).
    pub fn on_stop(&mut self, mover: &mut dyn Mover) {
        if let Some(mut w) = self.walk.take() {
            w.params.stop_at_end = true;
            w.on_stop(mover);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A mover that records calls; status set by the test.
    #[derive(Default)]
    pub struct FakeMover {
        pub walks: Vec<(P2, f32)>,
        pub rotates: Vec<P2>,
        pub stops: Vec<MoveHandle>,
        pub next: MoveHandle,
        pub st: u32,
    }
    impl Mover for FakeMover {
        fn walk(&mut self, p: P2, d: f32) -> MoveHandle {
            self.walks.push((p, d));
            self.next += 1;
            self.next
        }
        fn rotate(&mut self, p: P2) -> MoveHandle {
            self.rotates.push(p);
            self.next += 1;
            self.next
        }
        fn status(&self, _: MoveHandle) -> u32 {
            self.st
        }
        fn stop(&mut self, h: MoveHandle) {
            self.stops.push(h);
        }
    }

    #[test]
    fn status_bits() {
        assert_eq!(handle_status(bits::MOVING | bits::FOUND), Status::Working);
        assert_eq!(handle_status(bits::DONE | bits::FAILED), Status::Done);
        assert_eq!(handle_status(bits::NOT_FOUND), Status::Failed);
        assert!(walk_wakes_behaviour(true, bits::DONE));
        assert!(!walk_wakes_behaviour(true, bits::MOVING));
    }

    #[test]
    fn pursue_replan_and_limit() {
        let mut m = FakeMover::default();
        let params = PursueParams { offset: (1.0, 0.0), is_infinity: false, path: PathInfo { radius: 2.0, ..Default::default() } };
        let mut p = PursueTask::activate(params, 1000, 10.0);
        assert_eq!(p.deadline, 11_000);
        p.on_start(PursueTarget::Unit((10.0, 0.0)), &mut m);
        assert_eq!(m.walks, [((11.0, 0.0), 2.0)]);
        m.st = bits::MOVING;
        // owner at 0,0: threshold 0.2*11 + 0.5 = 2.7; target moved 2.5 → no replan
        assert_eq!(p.process(2000, (0.0, 0.0), PursueTarget::Unit((12.5, 0.0)), &mut m), Status::Working);
        assert_eq!(m.walks.len(), 1);
        // moved 3 → replan; the old walk is not stopped (stop flag 0)
        assert_eq!(p.process(3000, (0.0, 0.0), PursueTarget::Unit((13.0, 0.0)), &mut m), Status::Working);
        assert_eq!(m.walks.len(), 2);
        assert!(m.stops.is_empty());
        assert_eq!(p.last, (14.0, 0.0));
        // limit reached → idle once, then normal again
        assert_eq!(p.process(11_000, (0.0, 0.0), PursueTarget::Unit((13.0, 0.0)), &mut m), Status::Idle);
        assert_eq!(p.deadline, 0);
        assert_eq!(p.process(11_001, (0.0, 0.0), PursueTarget::Gone, &mut m), Status::Failed);
        p.on_stop(&mut m);
        assert_eq!(m.stops.len(), 1);
    }
}
