//! Script and spawner orders: the "golem" strategy tasks a mission gives a
//! unit (`Waypoint`, `Protect entity`, `Attack entity`, and the spawn
//! programs' `AI task` blocks).
//!
//! How the game does it (Majesty2.exe, REA decompile-all
//! ev_9aafb6b4…2f97, the order helpers re-read live in REA batch
//! ev_47131e7c…1e17):
//!
//! * Every order helper (`AI/Tasks/Utils/Functional.cpp`: attack 0x4c7970,
//!   attack in zone 0x4c7e30, protect 0x4c7f20, go safety 0x4c7c30,
//!   waypoint 0x4c8050) needs a Behaviour extender ("Trying to set attack
//!   mode for entity with out behaviour" otherwise), switches the
//!   behaviour to strategy 0, "golem" (0x4b6100(0)), and executes the order
//!   at once (ExecuteOrder 0x4b4e40): the task named by the order replaces
//!   the current one. [O]
//! * The golem update (0x4b5950) runs that task; when it ends the
//!   behaviour goes back to "everyday" (m2-game `Behaviour::update`). [O]
//! * `Waypoint` (0x4c8050): mode 0 (`pacific`) gives WaypointTimidTask,
//!   modes 1..3 WaypointBoldTask with `is_agressive = mode == 2` and
//!   `is_berserk_agressive = mode == 3` [O]. The mode names are the enum
//!   pacific, aggressive, ultra_agressive, berserk_agressive in that order
//!   [I: `ultra_agressive` and `berserk_agressive` sit last in the string
//!   table, REA search_strings ev_92834520…909c].
//! * WaypointBoldTask (ctor 0x525780): Init 0x525890 finds the group's
//!   first waypoint (0x5255a0); Process 0x5259a0 walks to the current
//!   waypoint (0x524f70, WalkTask to its position) and, every
//!   `m2WaypointBoldTask_UpdateTime` (1 s), looks for enemies in a zone
//!   around the waypoint (or around itself when berserk) with radii
//!   `InternalRadius` 15 / `ExternalRadius` 20 (0x525040,
//!   AttackEntityInZone); when the sub-task ends it moves on to the next
//!   waypoint (0x525400, the first transition; after a zone fight the
//!   closer of the current and the next one), and ends when the waypoint
//!   has no transition. Its reaction (0x524db0) attacks an attacker when
//!   berserk, aggressive, or when the attacker stands within the external
//!   radius of the waypoint. [O]
//! * WaypointTimidTask: the same walk without fights [I: its reaction and
//!   zone check were not read].
//! * AttackEntityInZoneTask (Process 0x50aa30): attacks enemies of the
//!   zone one after another; a target that leaves the external radius is
//!   dropped; it ends when no enemy is left. The script's zone variant uses
//!   the zone's circle with internal r and external 1.25 r (0x4c7d10). [O]
//! * `Protect entity` (0x681d..., 0x4c7f20): each protector protects the
//!   nearest (3-D) entity with the protected tag, with radius r and
//!   1.25 r (0x4c7940) [O]. ProtectEntityTask circles the protected
//!   entity on 0x5177d0's ring points and attacks enemies within r of it
//!   ([`protect_step`]).
//! * `Attack entity` by raw or tag (0x682ae0): the targets are matched to
//!   the attackers in turn (attacker i takes target i mod n) [O]; by zone,
//!   AttackEntityInZone on the zone (0x6d…, 0x4c7d10/0x4c7e30) [O].

use std::collections::HashMap;

use m2_game::behaviour::ids::{Strategy, TaskKind};
use m2_game::tasks::framework::Status;
use m2_game::tasks::movement::{WalkParams, WalkTask};
use m2_sdl::{Node, Value};
use m2_sim::loco::V2;

use super::ai::{self, attackable, Body, Fight, Task};
use super::nav::dist;
use super::{Id, World};

/// One waypoint of `helper/waypoints`.
#[derive(Debug, Clone)]
pub struct Waypoint {
    pub pos: V2,
    pub next: Vec<String>,
}

/// The mission's waypoints by id, and the groups in file order.
#[derive(Debug, Clone, Default)]
pub struct Waypoints {
    pub points: HashMap<String, Waypoint>,
    /// (group, ids in file order).
    pub groups: Vec<(String, Vec<String>)>,
}

impl Waypoints {
    /// `{"helper/waypoints" {group "g"} {"0" {transition "1"} {position x y}} ...}`.
    pub fn load(n: &Node) -> Waypoints {
        let mut w = Waypoints::default();
        for c in n.children() {
            if c.name.eq_ignore_ascii_case("group") {
                let group = c.value(0).and_then(Value::as_str).unwrap_or("").trim().to_owned();
                w.groups.push((group, Vec::new()));
                continue;
            }
            let p: Vec<f32> = c.child("position").map(|p| p.values().filter_map(|v| v.as_f64()).map(|f| f as f32).collect()).unwrap_or_default();
            if p.len() < 2 {
                continue;
            }
            let next = c
                .children()
                .filter(|t| t.name.eq_ignore_ascii_case("transition"))
                .flat_map(|t| t.values().filter_map(|v| v.as_str().map(|s| s.trim().to_owned())).collect::<Vec<_>>())
                .collect();
            let id = c.name.trim().to_owned();
            if w.groups.is_empty() {
                w.groups.push((String::new(), Vec::new()));
            }
            w.groups.last_mut().unwrap().1.push(id.clone());
            w.points.insert(id, Waypoint { pos: V2::new(p[0], p[1]), next });
        }
        w
    }

    /// The group's first waypoint (0x5255a0): the first entry of the
    /// waypoint map (keyed by eRemapableId) whose group matches, which is
    /// not the head of the chain: single_01's `ogre_path` lists 10..13
    /// then 7..9 (9 leads to 10) and the game's ogre walks 10 → 13, reaching
    /// `ogre_appear` 16 s after the order (oracle record_quests.js) [O]. The
    /// map's key order is taken as the file order [I].
    pub fn start(&self, group: &str) -> Option<String> {
        let (_, ids) = self.groups.iter().find(|(g, _)| g.eq_ignore_ascii_case(group.trim()))?;
        ids.first().cloned()
    }
}

/// An order given to a unit.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Order {
    /// `mode`: 0 pacific (timid), 1 aggressive, 2 ultra aggressive, 3 berserk.
    Waypoint { path: String, mode: u8 },
    Protect { target: Id, radius: f32 },
    Attack { target: Id },
    AttackZone { center: V2, internal: f32, external: f32 },
    /// `Go safety building` (0x4c7c30): GoSafetyBuildingTask with static
    /// params {b4 0, b5 1}: walk into `building` and stay there.
    GoSafety { building: Id },
}

impl Order {
    fn kind(&self) -> TaskKind {
        match self {
            Order::Waypoint { mode: 0, .. } => TaskKind::WaypointTimid,
            Order::Waypoint { .. } => TaskKind::WaypointBold,
            Order::Protect { .. } => TaskKind::ProtectEntity,
            Order::Attack { .. } => TaskKind::AttackEntity,
            Order::AttackZone { .. } => TaskKind::AttackEntityInZone,
            Order::GoSafety { .. } => TaskKind::GoSafetyBuilding,
        }
    }
}

/// `Mode` of `Waypoint` (and a spawn program's waypoint `type`).
pub fn waypoint_mode(s: &str) -> u8 {
    match s.trim().to_ascii_lowercase().as_str() {
        "pacific" => 0,
        "aggressive" | "agressive" => 1,
        "ultra_agressive" | "ultra_aggressive" => 2,
        "berserk_agressive" | "berserk_aggressive" => 3,
        _ => 1,
    }
}

/// A running order task (the body of a golem task).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Run {
    Waypoint {
        mode: u8,
        /// The waypoint walked to.
        cur: String,
        walk: Option<WalkTask>,
        next_check: i64,
        /// The sub-task is a zone fight (AttackEntityInZone).
        zone_fight: bool,
        /// The first waypoint: pick the closer of it and the next.
        first: bool,
    },
    Protect { target: Id, radius: f32, walk: Option<WalkTask>, pe: ProtectState },
    Attack { target: Id },
    AttackZone { center: V2, internal: f32, external: f32 },
    /// GoSafetyBuildingTask from an order: `stay` is the static param b5
    /// (task +0x117), cleared by notify 0x57 when a new order arrives.
    GoSafety { building: Id, walk: Option<WalkTask>, inside: bool, stay: bool },
}

/// Give `id` an order (0x4b6100(0) + ExecuteOrder 0x4b4e40). Units
/// without a behaviour ignore it.
pub fn give(w: &mut World, id: Id, order: Order) -> bool {
    // `M2_TRACE_ORDERS`: print each script order with the game time, as
    // tools/oracle/record_quests.js records the game's (output only).
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *TRACE.get_or_init(|| std::env::var_os("M2_TRACE_ORDERS").is_some()) {
        let kind = match &order {
            Order::Waypoint { .. } => "waypoint",
            Order::AttackZone { .. } => "attack_zone",
            Order::Protect { .. } => "protect",
            Order::Attack { .. } => "attack",
            Order::GoSafety { .. } => "go_safety",
        };
        eprintln!("order {kind} at {} ms", w.now());
    }
    let Some(u) = w.ents.get_mut(&id).filter(|e| e.alive).and_then(|e| e.unit.as_deref_mut()) else { return false };
    let Some(b) = u.behaviour.as_mut() else { return false };
    if !b.is_start {
        // Not quanted yet: its first quant switches to golem and runs it
        // (Behaviour::base_quant → switch_strategy → execute_order).
        b.new_strategy = Strategy::Golem;
        b.has_order = true;
        w.script.orders.insert(id, order);
        return true;
    }
    // ExecuteOrder 0x4b4e40: notify 0x57 first (GoSafetyBuildingTask's
    // OnNotify 0x511d00 clears its stay flag +0x117); a current task that
    // cannot stop (vt+0x30) keeps running and the order waits at +0x28
    // until the golem update (0x4b5950) sees the task end [O]. Recorded:
    // the ogre's waypoint order at 135.363 s, its task switch 1.11 s
    // later, at a behaviour update (record_ogre.js) [R].
    if b.current_strategy == Strategy::Golem {
        if let Some(t) = u.task.as_mut() {
            if let ai::Body::Scripted(Run::GoSafety { stay, inside, .. }) = &mut t.body {
                *stay = false;
                if *inside {
                    b.has_order = true;
                    w.script.orders.insert(id, order);
                    return true;
                }
            }
        }
    }
    b.current_strategy = Strategy::Golem;
    b.new_strategy = Strategy::None;
    b.has_order = false;
    if let Some(m) = u.motivator.as_mut() {
        m.set_refresh(false);
    }
    w.script.orders.insert(id, order);
    execute(w, id);
    true
}

/// ExecuteOrder: replace the unit's task with the order's.
pub fn execute(w: &mut World, id: Id) {
    let Some(order) = w.script.orders.remove(&id) else { return };
    let run = match &order {
        Order::Waypoint { path, mode } => {
            let Some(cur) = w.script.waypoints.start(path) else {
                // "WaypointBoldTask: waypoint group \"%1%\" not found."
                return;
            };
            Run::Waypoint { mode: *mode, cur, walk: None, next_check: 0, zone_fight: false, first: true }
        }
        Order::Protect { target, radius } => Run::Protect { target: *target, radius: *radius, walk: None, pe: ProtectState::default() },
        Order::Attack { target } => Run::Attack { target: *target },
        Order::AttackZone { center, internal, external } => Run::AttackZone { center: *center, internal: *internal, external: *external },
        Order::GoSafety { building } => Run::GoSafety { building: *building, walk: None, inside: false, stay: true },
    };
    ai::replace_task(w, id, Task::scripted(order.kind(), Body::Scripted(run)));
}

/// ProtectEntityTask's own state (ctor 0x517ae0): the ring (+0x3c side,
/// +0x40 angle; `None` until OnStart), the building offset +0x44/+0x48
/// (fixed once by 0x5179c0) and the WaitingTask's end (5 s, 0x517120).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct ProtectState {
    pub ring: Option<m2_game::tasks::quests::ProtectRing>,
    pub offset: Option<(f32, f32)>,
    /// > 0 while waiting: the WaitingTask's end.
    pub wait_until: i64,
}

/// One ProtectEntityTask step (Activate 0x5176e0, OnStart 0x518190, Process
/// 0x518300) around `target` with ring radius `inner` (+0x5c) [O]:
/// * the sub-task offers, tried while walking or waiting and when the
///   sub-task ended: Theft (0x5171a0, only after it ended), HealEntity
///   (0x517280), BuffEntity (0x5171e0), then AttackEntityInZone (0x5175d0:
///   centre the target's position, internal `inner`, external `outer`,
///   aggressive 0);
/// * a unit target (0x572040 = 0x571fe0(target, eTag "unit"), tag set at
///   0x865aa0): 0x5179c0 walks to the target's position plus one offset
///   point (0x5177d0, fixed once) when 5 m (`m2ProtectEntityTask_DeltaDistance`)
///   or more from it, else waits 5 s, so the protector keeps its place
///   beside a moving unit;
/// * any other target (buildings, a casting tavern): after a walk wait 5 s
///   (0x517120), after anything else walk to the next ring point (0x517910
///   → 0x5177d0; the angle steps 24..35 degrees each time), so the
///   protector circles it. Game run tp-27536 [R]: 385 ring points around
///   the casting tavern, all at `[0.5, 0.95)·inner` with the recorded angle,
///   steps of 24..35 degrees, median 9.5 s apart (walk + 5 s).
///
/// [I: Theft, HealEntity and BuffEntity offers and 0x518270's check are not
/// ported; the fight keeps its target past the external radius.]
pub(super) fn protect_step(w: &mut World, id: Id, target: Id, inner: f32, pe: &mut ProtectState, walk: &mut Option<WalkTask>, fight: &mut Option<Fight>) -> Status {
    let Some(te) = w.ents.get(&target).filter(|e| e.alive) else { return Status::Done };
    let (tp, unit) = (te.pos, te.is_unit());
    let now = w.now();
    if pe.ring.is_none() {
        pe.ring = Some(m2_game::tasks::quests::ProtectRing::start(&mut w.task_rng));
    }
    // 0x5175d0: AttackEntityInZone's offer.
    if let Some(e) = super::ability::zone_target(w, id, tp, inner) {
        if let Some(mut wk) = walk.take() {
            ai::stop_walk(w, id, &mut wk);
        }
        pe.wait_until = 0;
        *fight = Some(fight_on(w, e, false));
        return Status::Working;
    }
    let walked = match walk {
        Some(wk) => {
            if ai::walk_status(w, id, wk) == Status::Working {
                return Status::Working;
            }
            ai::stop_walk(w, id, wk);
            *walk = None;
            true
        }
        None => false,
    };
    let waiting = pe.wait_until > 0 && now < pe.wait_until;
    if unit {
        // 0x5179c0, also while waiting.
        let off = pe.offset.unwrap_or((0.0, 0.0));
        let me = w.ents.get(&id).map_or(tp, |e| e.pos);
        let delta = m2_game::tasks::consts::PROTECT_ENTITY_DELTA_DISTANCE.stock();
        if dist(me, V2::new(tp.x + off.0, tp.y + off.1)) >= delta {
            let off = *pe.offset.get_or_insert_with(|| {
                let p = pe.ring.as_mut().unwrap().next_point(&mut w.task_rng, (tp.x, tp.y), inner);
                (p.0 - tp.x, p.1 - tp.y)
            });
            pe.wait_until = 0;
            *walk = walk_to(w, id, V2::new(tp.x + off.0, tp.y + off.1), -1.0);
            return Status::Working;
        }
        if !waiting {
            pe.wait_until = now + 5_000;
        }
        return Status::Working;
    }
    if waiting {
        return Status::Working;
    }
    if walked {
        pe.wait_until = now + 5_000;
    } else {
        // 0x517910: the next ring point.
        let p = pe.ring.as_mut().unwrap().next_point(&mut w.task_rng, (tp.x, tp.y), inner);
        pe.wait_until = 0;
        *walk = walk_to(w, id, V2::new(p.0, p.1), -1.0);
    }
    Status::Working
}

fn walk_to(w: &mut World, id: Id, p: V2, distance: f32) -> Option<WalkTask> {
    let mut wk = WalkTask::new(WalkParams { point: (p.x, p.y), distance, stop_at_end: true });
    ai::with_mover(w, id, |mv, _| wk.on_start(mv))?;
    Some(wk)
}

pub(super) fn fight_on(w: &World, target: Id, chase: bool) -> Fight {
    Fight { target, walk: None, repath: 0, give_up: w.now() + 30_000, chase, pursue_until: 0 }
}

/// The task's reaction to an attacker (vt+0x3c): true when it took it.
pub fn react(w: &mut World, id: Id, fight: &mut Option<Fight>, run: &mut Run, attacker: Option<Id>) -> bool {
    let Some(a) = attacker.filter(|a| w.ents.get(a).is_some_and(attackable)) else { return true };
    // AttackEntityInZone's reaction 0x50ac70 [O]: an attacker within the
    // zone's radius r (task +0x200) is asked of the running AttackEntity
    // first (0x50c4d0), and taken as the new target when that lets go.
    // +0x200 is r and +0x204 (Process 0x50aa30 drops a target beyond it)
    // 1.25 r: the order 0x4b8f60 keeps r at +0x54 and 1.25 r at +0x50
    // (from 0x4c7d10 via 0x4c7e30), the static params 0x427fc0 take
    // (+0x54, +0x50) into +0x10, +0x14, and 0x50a9d0 copies those to
    // +0x200, +0x204.
    if let Run::AttackZone { center, internal, .. } = run {
        let near = w.ents.get(&a).is_some_and(|e| dist(e.pos, *center) < *internal);
        // Its AttackEntity (+0x3c, ctor 0x50bc50, no static params given:
        // 0x4282b0's +5 = 0) pursues for m2PursueTask_LimitTime only, then
        // waits `.black_out` (ai::fight) [O].
        if near && !fight.as_ref().is_some_and(|f| ai::attack_keeps(w, id, f.target, a)) {
            *fight = Some(fight_on(w, a, true));
        }
        return true;
    }
    if fight.is_some() {
        return true;
    }
    match run {
        // 0x524db0.
        Run::Waypoint { mode, cur, walk, zone_fight, .. } if *mode > 0 => {
            let wp = w.script.waypoints.points.get(cur.as_str()).map(|p| p.pos);
            let near = wp.zip(w.ents.get(&a).map(|e| e.pos)).is_some_and(|(p, q)| dist(p, q) <= w.task_set.waypoint_bold_external_radius);
            if *mode >= 2 || near {
                if let Some(mut wk) = walk.take() {
                    ai::stop_walk(w, id, &mut wk);
                }
                *zone_fight = false;
                *fight = Some(fight_on(w, a, false));
            }
        }
        Run::Protect { .. } => {
            *fight = Some(fight_on(w, a, false));
        }
        _ => {}
    }
    true
}

/// Stop the task's walk.
pub fn halt(w: &mut World, id: Id, run: &mut Run) {
    if let Run::Waypoint { walk: Some(wk), .. } | Run::Protect { walk: Some(wk), .. } | Run::GoSafety { walk: Some(wk), .. } = run {
        ai::stop_walk(w, id, wk);
    }
}

/// One Process step. `fight` is the task's fight sub-task (run by ai.rs
/// before this, which returns here once it is over).
pub fn process(w: &mut World, id: Id, fight: &mut Option<Fight>, run: &mut Run) -> Status {
    let now = w.now();
    match run {
        // GoSafetyBuildingTask (Process 0x5118b0 -> UseBuildingTask with
        // GoSafetyBuildingMovement, IsDone 0x514450): walk to the door,
        // go in, stay while the stay flag is set; then come out [O].
        Run::GoSafety { building, walk, inside, stay } => {
            let b = *building;
            if !w.ents.get(&b).is_some_and(|e| e.alive) {
                ai::leave(w, id);
                return Status::Failed;
            }
            if *inside {
                if *stay {
                    return Status::Working;
                }
                ai::leave(w, id);
                return Status::Done;
            }
            if let Some(wk) = walk {
                if ai::walk_status(w, id, wk) == Status::Working {
                    return Status::Working;
                }
                ai::stop_walk(w, id, wk);
                *walk = None;
                ai::enter(w, id, b);
                *inside = true;
                return Status::Working;
            }
            let Some(door) = w.ents.get(&b).map(|e| e.approach.or(e.door).unwrap_or(e.pos)) else { return Status::Failed };
            *walk = walk_to(w, id, door, 1.0);
            if walk.is_none() {
                return Status::Failed;
            }
            Status::Working
        }
        Run::Attack { target } => {
            if !w.ents.get(target).is_some_and(attackable) {
                return Status::Done;
            }
            *fight = Some(fight_on(w, *target, true));
            Status::Working
        }
        Run::AttackZone { center, internal, .. } => match super::ability::zone_target(w, id, *center, *internal) {
            Some(e) => {
                *fight = Some(fight_on(w, e, true));
                Status::Working
            }
            None => Status::Done,
        },
        Run::Protect { target, radius, walk, pe } => protect_step(w, id, *target, *radius, pe, walk, fight),
        Run::Waypoint { mode, cur, walk, next_check, zone_fight, first } => {
            let bold = *mode > 0;
            let (upd, internal) = (w.task_set.waypoint_bold_update_time, w.task_set.waypoint_bold_internal_radius);
            // A zone fight goes on while the zone holds enemies (0x50aa30).
            if *zone_fight {
                let c = zone_center(w, id, cur, *mode);
                if let Some(e) = c.and_then(|c| super::ability::zone_target(w, id, c, internal)) {
                    *fight = Some(fight_on(w, e, false));
                    return Status::Working;
                }
            }
            if let Some(wk) = walk {
                // 0x5259a0: the zone check every UpdateTime while walking.
                if bold && now >= *next_check {
                    *next_check = now + (upd * 1000.0) as i64;
                    let c = zone_center(w, id, cur, *mode);
                    if let Some(e) = c.and_then(|c| super::ability::zone_target(w, id, c, internal)) {
                        ai::stop_walk(w, id, wk);
                        *walk = None;
                        *zone_fight = true;
                        *fight = Some(fight_on(w, e, false));
                        return Status::Working;
                    }
                }
                if ai::walk_status(w, id, wk) == Status::Working {
                    return Status::Working;
                }
                ai::stop_walk(w, id, wk);
                *walk = None;
                // 0x525400: on to the next waypoint.
                if !advance(w, id, cur, *zone_fight) {
                    return Status::Done;
                }
                *zone_fight = false;
            } else if *first {
                *first = false;
                advance_first(w, id, cur);
            } else if *zone_fight {
                // The zone is clear: the closer of this waypoint and the next.
                *zone_fight = false;
                if !advance(w, id, cur, true) {
                    return Status::Done;
                }
            }
            // (after a reaction fight the walk to the same waypoint goes on)
            let Some(p) = w.script.waypoints.points.get(cur.as_str()).map(|p| p.pos) else { return Status::Failed };
            *next_check = now + (upd * 1000.0) as i64;
            *walk = walk_to(w, id, p, -1.0);
            if walk.is_none() {
                return Status::Failed;
            }
            Status::Working
        }
    }
}

fn zone_center(w: &World, id: Id, cur: &str, mode: u8) -> Option<V2> {
    if mode == 3 {
        w.ents.get(&id).map(|e| e.pos)
    } else {
        w.script.waypoints.points.get(cur).map(|p| p.pos)
    }
}

/// 0x525400 with `param_1` false: the first transition, or the end.
fn advance(w: &World, id: Id, cur: &mut String, closer: bool) -> bool {
    let Some(next) = w.script.waypoints.points.get(cur.as_str()).and_then(|p| p.next.first()).cloned() else { return false };
    if !w.script.waypoints.points.contains_key(&next) {
        return false;
    }
    if closer {
        // After a zone fight: stay with the current one when it is closer.
        let me = w.ents.get(&id).map(|e| e.pos);
        let pc = w.script.waypoints.points[cur.as_str()].pos;
        let pn = w.script.waypoints.points[&next].pos;
        if let Some(m) = me {
            if dist(m, pc) < dist(m, pn) {
                return true;
            }
        }
    }
    *cur = next;
    true
}

/// The start: the closer of the first waypoint and its next [I].
fn advance_first(w: &World, id: Id, cur: &mut String) {
    let Some(next) = w.script.waypoints.points.get(cur.as_str()).and_then(|p| p.next.first()).cloned() else { return };
    let (Some(pn), Some(pc), Some(m)) = (w.script.waypoints.points.get(&next).map(|p| p.pos), w.script.waypoints.points.get(cur.as_str()).map(|p| p.pos), w.ents.get(&id).map(|e| e.pos)) else { return };
    if dist(m, pn) < dist(m, pc) {
        *cur = next;
    }
}

/// A spawn program's `AI task` for a unit it just spawned (task registry
/// 0x6817c0): `waypoints`, `attack_in_zone`, `protect`, `attack`.
pub fn from_spawn(w: &mut World, id: Id, t: &m2_game::buildings::spawn::data::AiTask) {
    let order = match t.task.to_ascii_lowercase().as_str() {
        "waypoints" => t.waypoint.clone().map(|path| Order::Waypoint { path, mode: waypoint_mode(t.kind.as_deref().unwrap_or("aggressive")) }),
        "attack_in_zone" => t.target_zone.as_deref().and_then(|z| w.zones.get(z.trim()).copied()).map(|z| Order::AttackZone { center: z.center, internal: z.radius, external: z.radius * 1.25 }),
        "protect" => t.target_tag.as_deref().and_then(|tag| nearest_tagged(w, id, tag)).map(|target| Order::Protect { target, radius: t.protect_radius.unwrap_or(20.0) }),
        "attack" => t.target_tag.as_deref().and_then(|tag| nearest_tagged(w, id, tag)).map(|target| Order::Attack { target }),
        _ => None,
    };
    if let Some(o) = order {
        give(w, id, o);
    }
}

/// The nearest living entity with `tag` (3-D distance in the exe; the
/// port's entities carry ground height, so 2-D here).
pub fn nearest_tagged(w: &World, from: Id, tag: &str) -> Option<Id> {
    let p = w.ents.get(&from)?.pos;
    w.ents
        .values()
        .filter(|e| e.alive && e.id != from && e.tags.iter().any(|t| t.eq_ignore_ascii_case(tag.trim())))
        .min_by(|a, b| dist(a.pos, p).total_cmp(&dist(b.pos, p)).then(a.id.cmp(&b.id)))
        .map(|e| e.id)
}
