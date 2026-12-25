//! Hero tasks bound to a flag or a victim: ExploreQuest, AttackQuest,
//! ProtectQuest (player reward flags, flags manager scene ext 0xacc3e4),
//! TheftTask (rogues), CollectLootTask, HealEntity/BuffEntity candidates.

use super::framework::Status;
use m2_sim::num::Lcg;
use m2_sim::timers;

/// `Game::AI::ExploreQuest` (ctor 0x503f20; vtable 0x892e44). +0x3c
/// failed-arrival counter, +0x40 PursueTask, +0x11c AttackEntityTask,
/// +0x2d0 flag. Started from a `PursueSuccess` (vtable 0x892e2c) offer:
/// Pursue {PathInfo of the offer, the flag, is_infinity 1}.
///
/// The counter is only zeroed by the constructor and never reset, so it
/// counts failed arrivals over the hero's whole life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExploreQuest {
    pub attempts: u32,
}

/// What ExploreQuest Process 0x504520 decides when its sub-task stopped
/// working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExploreStep {
    /// Explore the flag (0x504fc0(flag) → 0x59a670(owner)) and finish.
    Explore,
    /// Return the Pursue status (not close enough, fewer than 3 failures).
    PassStatus(Status),
    /// The sub-task was not the Pursue (an attack started by a reaction):
    /// pursue the flag again.
    Repursue,
}

impl ExploreQuest {
    /// `dist3d` = 3-D distance owner–flag; `radius` =
    /// `m2ExploreFlag_ActivationRadius` (10).
    pub fn after_sub(&mut self, sub_was_pursue: bool, sub_status: Status, dist3d: f64, radius: f32) -> ExploreStep {
        if !sub_was_pursue {
            return ExploreStep::Repursue;
        }
        if dist3d <= 2.0 * radius as f64 {
            return ExploreStep::Explore;
        }
        self.attempts += 1;
        if self.attempts > 2 {
            ExploreStep::Explore
        } else {
            ExploreStep::PassStatus(sub_status)
        }
    }
}

/// ExploreQuest OnStart: register as explorer (0x450900), then one synced
/// draw; drink the first usable type-6 elixir when `u <= 0.75`.
pub fn explore_elixir_roll(rng: &mut Lcg) -> bool {
    rng.unit() <= 0.75
}

/// `AttackEntityStaticParams` (ctor 0x4282d0, reset 0x4282b0): +4
/// is_crazy, +5 is_infinity, +8 mode (default 1; mode 3 = defence, display
/// key `#ai_AttackDefenceTask`). Always valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttackParams {
    pub is_crazy: bool,
    pub is_infinity: bool,
    pub mode: u32,
}

impl Default for AttackParams {
    fn default() -> Self {
        AttackParams { is_crazy: false, is_infinity: false, mode: 1 }
    }
}

/// AttackQuest (ctor 0x5057e0; vtable 0x893074) attacks its flag target
/// with these params; on OnStart it drinks a type-6 elixir unconditionally
/// (no draw). Process 0x506610: done when the target is gone, cannot be
/// targeted (inside a building: 0x415590 +0x21 == 0) or the flag no longer
/// lists the own kingdom; when the AttackEntity sub-task ends it tries
/// HealEntity, then BuffEntity, else attacks the flag target again.
pub const ATTACK_QUEST_PARAMS: AttackParams = AttackParams { is_crazy: false, is_infinity: true, mode: 1 };

/// Order AttackQuest tries after its attack ended.
pub const ATTACK_QUEST_FOLLOW_UP: [&str; 3] = ["HealEntityTask", "BuffEntityTask", "AttackEntityTask"];

/// `ProtectEntityStaticParams` as built by 0x429710(inner, outer, time).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProtectParams {
    pub inner: f32,
    pub outer: f32,
    /// −1 = no time limit.
    pub time: f32,
}

/// ProtectQuest (ctor 0x5027d0; vtable 0x892c2c): R =
/// `m2ProtectFlag_GuardRadius` (shipped 18), ×1.5 if the flag target is a
/// building; params (0.85·R, R, −1). Done when the flag no longer lists the
/// own kingdom.
pub fn protect_quest_params(guard_radius: f32, target_is_building: bool) -> ProtectParams {
    let r = if target_is_building { m2_sim::num::st(guard_radius as f64 * 1.5) } else { guard_radius };
    ProtectParams { inner: m2_sim::num::st(r as f64 * 0.85f32 as f64), outer: r, time: -1.0 }
}

/// CastingTask (ctor 0x50ed50) Activate 0x50efd0 builds ProtectEntity params
/// (0.9f·r, r, −1) around its building, r = 0x4e3080(building +0x24).
pub fn casting_params(r: f32) -> ProtectParams {
    ProtectParams { inner: m2_sim::num::st(0.9f32 as f64 * r as f64), outer: r, time: -1.0 }
}

/// ProtectEntityTask's ring state (+0x3c side, +0x40 angle in radians).
/// Activate 0x5176e0 draws the side `(raw>>8) & 1`; OnStart 0x518190 the
/// start angle `(raw>>8) % 360` degrees (DAT_009b7b58 = π/180). Reset
/// 0x517780 zeroes the angle and the walk offset at the end, so every
/// start draws a fresh point. [O]
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct ProtectRing {
    pub side: bool,
    pub angle: f32,
}

const DEG: f64 = 0.017453292384743690; // f32 π/180 as stored at 0x9b7b58

impl ProtectRing {
    /// Activate 0x5176e0 then OnStart 0x518190: two draws.
    pub fn start(rng: &mut Lcg) -> Self {
        let side = (rng.next_raw() >> 8) & 1 == 1;
        let angle = m2_sim::num::st(((rng.next_raw() >> 8) % 360) as f64 * DEG);
        ProtectRing { side, angle }
    }

    /// 0x5177d0: the next point around `centre` (the protected entity's
    /// position +0x54, not its door): the angle steps `24 + (raw>>8) % 12`
    /// degrees, signed by the side; the distance is `0.5·inner + k`,
    /// `k = (raw>>8) % n`, `n = round(0.45·inner)` (no draw when n = 0).
    /// So the point lies in `[0.5 inner, 0.95 inner)` from the centre. [O]
    pub fn next_point(&mut self, rng: &mut Lcg, centre: (f32, f32), inner: f32) -> (f32, f32) {
        let sign = if self.side { 1.0 } else { -1.0 };
        let step = ((rng.next_raw() >> 8) % 12 + 24) as f64;
        self.angle = m2_sim::num::st(step * DEG * sign + self.angle as f64);
        let n = (inner as f64 * 0.45).round_ties_even() as i64 as u32;
        let k = if n == 0 { 0 } else { (rng.next_raw() >> 8) % n };
        let d = m2_sim::num::st(k as f64 + inner as f64 * 0.5);
        let (s, c) = (self.angle as f64).sin_cos();
        let (dx, dy) = (m2_sim::num::st(c) * d, m2_sim::num::st(s) * d);
        (centre.0 + dx, dy + centre.1)
    }
}

/// Sensor list order of TheftTask CollectCandidates 0x520b90: ally (L0),
/// enemy (L1), fellow (L3), neutral (L2). (Lists: Sensor +0x54/+0x6c/+0x84/
/// +0x9c, see `crate::targets`.)
pub const THEFT_LIST_ORDER: [SensorList; 4] = [SensorList::Ally, SensorList::Enemy, SensorList::Fellow, SensorList::Neutral];

/// The four Sensor lists (Sensor +0x50 + i·0x18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorList {
    Ally = 0,
    Enemy = 1,
    Neutral = 2,
    Fellow = 3,
}

/// TheftTask (ctor 0x520020; vtable 0x894cb4; rogues only): walk to the
/// victim (unit position or building door) within the Thief extender's
/// steal distance (0x47f810 → +0x100 → +0x4c; MakeOffer requires a path
/// 0x4f8890), turn to it, steal (0x4d2fd0(owner, victim)), done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TheftPhase {
    Walk,
    Rotate,
}

/// TheftTask Process: `victim_ok` = victim exists and 0x4d2960(victim);
/// `alive`; for a dead unit `unit_keeps` = 0x552c20(victim).
pub fn theft_step(victim_ok: bool, alive: bool, is_building: bool, unit_keeps: bool, phase: TheftPhase, sub: Status) -> (Status, Option<TheftPhase>, bool) {
    if !victim_ok {
        return (Status::Done, None, false);
    }
    if !alive {
        if is_building {
            return (Status::Failed, None, false);
        }
        if !unit_keeps {
            return (Status::Done, None, false);
        }
    }
    match (phase, sub) {
        (_, Status::Failed) => (Status::Failed, None, false),
        (TheftPhase::Walk, Status::Done) => (Status::Working, Some(TheftPhase::Rotate), false),
        (TheftPhase::Rotate, Status::Done) => (Status::Done, None, true),
        _ => (Status::Working, Some(phase), false),
    }
}

/// CollectLootTask (ctor 0x529070; vtable 0x895764): pursue the loot,
/// face it, and 1.0 s after the pickup started (+0x1a0) move the inventory
/// (0x648770) and delete the loot. Returns the pickup deadline.
pub fn loot_pickup_deadline(now: i64) -> i64 {
    timers::set(now, 1.0)
}

/// HealEntity candidates (functor 0x50a150, over the fellow list L3, only
/// for owners of class "healer" 0x572580): health% <=
/// `m2HealEntity_PercentHealth` (shipped 90), not a building, active
/// (0x43b6e0), not inside a building, not excluded by 0x59bf20, and
/// 0x70c000(1, cand). MakeOffer 0x508ed0 needs an attack path (0x4f8900
/// mode 1) unless the candidate is the healer itself. Process 0x5091a0 ends
/// when the target is at full health or dead.
pub fn heal_candidate(hp: (f32, f32), percent_health: f32) -> bool {
    super::geom::health_percent(hp.0, hp.1) <= percent_health as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explore_counter_persists() {
        let mut q = ExploreQuest::default();
        assert_eq!(q.after_sub(true, Status::Done, 19.0, 10.0), ExploreStep::Explore);
        assert_eq!(q.after_sub(true, Status::Failed, 25.0, 10.0), ExploreStep::PassStatus(Status::Failed));
        assert_eq!(q.after_sub(true, Status::Failed, 25.0, 10.0), ExploreStep::PassStatus(Status::Failed));
        assert_eq!(q.after_sub(true, Status::Failed, 25.0, 10.0), ExploreStep::Explore);
        assert_eq!(q.after_sub(true, Status::Failed, 25.0, 10.0), ExploreStep::Explore);
        assert_eq!(q.after_sub(false, Status::Done, 25.0, 10.0), ExploreStep::Repursue);
    }

    #[test]
    fn protect_radii() {
        let p = protect_quest_params(18.0, false);
        assert_eq!((p.inner, p.outer, p.time), ((18.0f64 * 0.85f32 as f64) as f32, 18.0, -1.0));
        assert_eq!(protect_quest_params(18.0, true).outer, 27.0);
        assert_eq!(casting_params(10.0).inner, (0.9f32 as f64 * 10.0) as f32);
    }

    #[test]
    fn protect_ring_point() {
        // Draws by hand: side, start angle, step, radius.
        let mut rng = Lcg::new(77);
        let mut probe = rng;
        let side = (probe.next_raw() >> 8) & 1 == 1;
        let a0 = ((probe.next_raw() >> 8) % 360) as f64;
        let step = ((probe.next_raw() >> 8) % 12 + 24) as f64;
        let inner = casting_params(17.0).inner; // 15.3: n = round(6.885) = 7
        let k = (probe.next_raw() >> 8) % 7;
        let mut ring = ProtectRing::start(&mut rng);
        assert_eq!(ring.side, side);
        let p = ring.next_point(&mut rng, (100.0, -50.0), inner);
        assert_eq!(rng, probe);
        let a = (a0 + if side { step } else { -step }).to_radians();
        let d = k as f64 + inner as f64 * 0.5;
        assert!((p.0 as f64 - (100.0 + a.cos() * d)).abs() < 1e-3);
        assert!((p.1 as f64 - (-50.0 + a.sin() * d)).abs() < 1e-3);
        // Always inside [0.5 inner, 0.95 inner).
        for seed in 0..200 {
            let mut r = Lcg::new(seed);
            let mut ring = ProtectRing::start(&mut r);
            let p = ring.next_point(&mut r, (0.0, 0.0), inner);
            let d = (p.0 * p.0 + p.1 * p.1).sqrt();
            assert!(d >= 0.5 * inner - 1e-3 && d < 0.95 * inner, "{d}");
        }
    }

    #[test]
    fn theft() {
        assert_eq!(theft_step(true, true, false, false, TheftPhase::Walk, Status::Done), (Status::Working, Some(TheftPhase::Rotate), false));
        assert_eq!(theft_step(true, true, false, false, TheftPhase::Rotate, Status::Done), (Status::Done, None, true));
        assert_eq!(theft_step(true, false, true, false, TheftPhase::Walk, Status::Working).0, Status::Failed);
        assert_eq!(loot_pickup_deadline(500), 1500);
        assert!(heal_candidate((90.0, 100.0), 90.0));
        assert!(!heal_candidate((91.0, 100.0), 90.0));
    }
}
