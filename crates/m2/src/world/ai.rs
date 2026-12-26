//! The behaviour's engine side: the task, unit and party ports of one unit,
//! and the tasks they start.
//!
//! The behaviour code (m2-game `Behaviour` and its classes) decides which
//! task to start; the tasks here run it. Roaming uses m2-game's own task
//! state machines (`RandomWalkTask`, `WaitingTask`, `HuntingTask`,
//! `SearchAdventureTask`, `GuardPoint` routes) over a [`Mover`] that drives
//! the unit's path handle. Visits (taxes, shopping, rest, hiding) and
//! fights are short engine-side versions of the game's tasks: walk to the
//! door, spend the time inside, settle the gold; walk into reach, hit at
//! the def's damage rate. Tasks the world cannot run yet (quests, spells,
//! buffs, healing others, repairs, waypoints) never evaluate, so the
//! behaviour falls through to the ones it can.
//!
//! Task internals draw from `World::task_rng`: the behaviour's own
//! generator is borrowed by its `Ctx` for the whole quant, so the two
//! cannot be the same object here (the game draws both from one
//! generator; the order of draws is the same, the stream is not).

use m2_game::behaviour::ids::{notify, Ask, ElixirType, EntityId, ModeTag, Strategy, TaskKind, TaskStatus};
use m2_game::behaviour::ports::{DynamicParams, PartyPort, TaskParams, TaskPort, UnitPort};
use m2_game::tasks::framework::Status;
use m2_game::tasks::geom::P2;
use m2_game::tasks::misc::{guard_route, GuardPoint};
use m2_game::tasks::movement::{MoveHandle, Mover, WalkParams, WalkTask};
use m2_game::tasks::wander::{Attempt, HuntingTask, RandomWalkTask, SearchAdventureTask, WaitingTask};
use m2_sim::loco::V2;
use m2_sim::num::Lcg;

use super::nav::{dist, Motion, Nav};
use super::{Id, Kind, World};

/// How far a unit sees enemies (no Sensor extender yet).
pub const SIGHT: f32 = 18.0;

/// The unit's sensor view radius (`m2sensor` ViewRadius), else [`SIGHT`].
pub fn sight(w: &World, id: Id) -> f32 {
    w.ents.get(&id).map(|e| e.def.view_radius).filter(|&r| r > 0.0).unwrap_or(SIGHT)
}
/// A peasant or taxer hides from enemies this close.
pub const DANGER: f32 = 12.0;
/// Peasants wander around a centre at most this far from home (their
/// RandomWalk centre is their own position, which drifts without a bound).
const HOME_LEASH: f32 = 35.0;

pub fn eid(id: Id) -> EntityId {
    EntityId(id as u16)
}

pub fn uid(e: EntityId) -> Id {
    e.0 as Id
}

fn p2(v: V2) -> P2 {
    (v.x, v.y)
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Safety,
    Purchase,
    Treatment,
    Collect,
    Pay,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Body {
    Idle,
    RandomWalk(RandomWalkTask),
    Waiting(WaitingTask),
    Hunting(HuntingTask),
    Search(SearchAdventureTask),
    /// PatrolTask (0x526a90): GuardTask's walk round the post, and its
    /// AttackEntityInZone sub-task (`zone`: the centre) with the fight
    /// in `Task::fight`.
    Patrol { route: Vec<P2>, i: usize, walk: Option<WalkTask>, until: i64, #[serde(default)] post: Option<P2>, #[serde(default)] zone: Option<V2> },
    Visit { purpose: Purpose, walk: Option<WalkTask>, until: i64 },
    Attack,
    Sleep { until: i64 },
    /// RepairBuildingTask: walk to the building, then raise its health.
    /// `skip`: unused, always false (kept for the saved layout): the
    /// every-second-quant cadence of the game's adds is the behaviour's
    /// update period (0.1 s, two quants), which already drives `process`.
    Repair { walk: Option<WalkTask>, skip: bool },
    /// AttackQuest (0x506610): fight the flag's target until it or the
    /// order is gone.
    AttackQuest,
    /// ProtectQuest (0x502b90) with its ProtectEntity sub-task (0x518300):
    /// stay in the guard ring around the target, fight enemies near it.
    Guard { walk: Option<WalkTask>, pe: super::orders::ProtectState },
    /// ExploreQuest (0x504520): pursue the flag, then complete it.
    Explore { walk: Option<WalkTask> },
    /// HealEntity (0x5091a0, mode 1) or BuffEntity (0x50de60, mode 2): go
    /// within the action's reach of the target, cast once, done.
    Cast { target: Id, buff: bool, cast: bool, walk: Option<WalkTask>, repath: i64 },
    /// Theft (0x5203a0): walk to the victim (a building's door) within
    /// the melee distance, steal (0x4d2fd0), done.
    Theft { victim: Id, walk: Option<WalkTask> },
    /// A golem order: Waypoint, ProtectEntity, AttackEntity(InZone)
    /// given by the mission script or a spawn program (`orders`).
    Scripted(super::orders::Run),
    /// CollectLootTask (0x528ca0): pursue the chest, open it, pick it up
    /// 1 s later (`heroes`).
    Loot { loot: Id, walk: Option<WalkTask>, deadline: i64 },
    /// CastingTask: wait by the casting tavern until the party is made or
    /// the casting ends (`heroes`).
    Casting { tavern: Id, walk: Option<WalkTask>, pe: super::orders::ProtectState },
}

/// A fight: the target and the chase.
/// `Fight::pursue_until` of an unlimited pursuit (AttackEntityStaticParams
/// +5 = 1: 0x4282d0(1, …) from the crazy hero draw 0x4e64b0, the order
/// executor 0x4b4e40 and AttackQuest 0x505c90 / 0x505d50) [O].
pub const UNLIMITED: i64 = i64::MAX;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Fight {
    pub target: Id,
    pub walk: Option<WalkTask>,
    pub repath: i64,
    pub give_up: i64,
    /// A quest's fight: chase the target however far it is, never give up
    /// on time (AttackQuest has no such limits).
    #[serde(default)]
    pub chase: bool,
    /// PursueTask OnStart 0x507f10: a pursuit ends after
    /// `m2PursueTask_LimitTime` (10 s) unless the AttackEntity static
    /// params ask for an unlimited one (+5, default 0, ctor 0x4282b0;
    /// 0x50c790 copies +0x18d into PursueStaticParams +0xc); Process
    /// 0x5080e0 then returns 0 and AttackEntity Process 0x50c790 ends
    /// with 2, or first waits the attacker's `.black_out` time (0x50d420,
    /// 0x420760 at +0x180) [O]. 0 = not pursuing, > 0 the deadline,
    /// [`UNLIMITED`] an unlimited pursuit, < 0 blacked out until -value.
    #[serde(default)]
    pub pursue_until: i64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Task {
    pub kind: TaskKind,
    pub params: TaskParams,
    pub target: Option<Id>,
    pub body: Body,
    pub fight: Option<Fight>,
    pub started: bool,
    pub ok: bool,
}

impl Task {
    /// A golem order's task, started by its order (`orders::execute`).
    pub fn scripted(kind: TaskKind, body: Body) -> Task {
        Task { kind, params: TaskParams::None, target: None, body, fight: None, started: true, ok: false }
    }

    fn new(kind: TaskKind, params: TaskParams, target: Option<Id>) -> Task {
        Task { kind, params, target, body: Body::Idle, fight: None, started: false, ok: false }
    }
}

/// The label the selection panel shows.
pub fn label(kind: TaskKind) -> &'static str {
    use TaskKind as K;
    match kind {
        K::RandomWalk => "Walking",
        K::Waiting => "Waiting",
        K::Hunting => "Hunting",
        K::SearchAdventure => "Looking for adventure",
        K::Patrol => "Patrolling",
        K::AttackEntity | K::AttackEntityInZone | K::StationaryAttack => "Fighting",
        K::GoSafetyBuilding | K::GoSafetyBuildingFear => "Hiding",
        K::GoHome => "Going home",
        K::Purchase => "Shopping",
        K::UndergoTreatment => "Resting",
        K::CollectDuty => "Collecting taxes",
        K::PayDuty => "Paying taxes",
        K::Sleep => "Sleeping",
        K::RepairBuilding => "Repairing",
        K::AttackQuest => "Attack flag",
        K::ProtectQuest => "Protect flag",
        K::ExploreQuest => "Explore flag",
        _ => "Busy",
    }
}

/// The unit's mover: path handles on the world's network.
pub struct WMover<'a> {
    nav: &'a Nav,
    pass: super::nav::Passage<'a>,
    hm: &'a m2_terrain::Heightmap,
    water: f32,
    m: &'a mut Motion,
    pos: V2,
    fwd: V2,
}

impl Mover for WMover<'_> {
    fn walk(&mut self, point: P2, distance: f32) -> MoveHandle {
        let dest = V2::new(point.0, point.1);
        let r = self.nav.rect;
        let ok = dest.x > r[0] && dest.y > r[1] && dest.x < r[2] && dest.y < r[3] && self.hm.ground(dest.x, dest.y) > self.water - 0.25;
        self.m.walk(self.nav, self.pos, self.fwd, dest, distance, ok, Some(&mut self.pass))
    }
    fn rotate(&mut self, point: P2) -> MoveHandle {
        self.m.rotate(V2::new(point.0, point.1))
    }
    fn status(&self, h: MoveHandle) -> u32 {
        self.m.status(h)
    }
    fn stop(&mut self, h: MoveHandle) {
        self.m.stop(h)
    }
}

/// Run `f` with the unit's mover and the task generator.
pub(super) fn with_mover<R>(w: &mut World, id: Id, f: impl FnOnce(&mut WMover<'_>, &mut Lcg) -> R) -> Option<R> {
    let World { nav, ents, heightmap, water, task_rng, rng, cost_grid, nav_profile, .. } = w;
    let e = ents.get_mut(&id)?;
    let (pos, fwd) = (e.pos, e.fwd);
    let m = &mut e.unit.as_mut()?.motion;
    let pass = super::nav::Passage { grid: cost_grid, tabs: super::nav::Passage::tables(nav_profile), rng };
    let mut mv = WMover { nav, pass, hm: heightmap, water: *water, m, pos, fwd };
    Some(f(&mut mv, task_rng))
}

/// The diplomacy table says these two kingdoms are at war.
pub fn at_war(w: &World, a: Option<usize>, b: Option<usize>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if a != b => w.war.get(a).and_then(|r| r.get(b)).copied().unwrap_or(false),
        _ => false,
    }
}

/// Whether `e` passes the AttackEntity candidate test (0x50d520): alive
/// (Death extender +0x18, 0x43b6e0), not inside a building (0x415590
/// +0x21) and, for a building, attackable (Building extender +0x75,
/// 0x413200). The fog test 0x59bf20 is not modelled.
pub fn attackable(e: &super::Ent) -> bool {
    e.alive && e.visible() && (e.is_unit() || e.def.is_building() && e.fighter.can_attack && e.fighter.rpg.is_some())
}

/// The nearest attackable enemy (unit or building) within `r`: the
/// sensor's enemy list (EnemyVisor, relation 1, units and buildings) as
/// AttackEntityTask gathers it (0x50ceb0). [I] nearest instead of the
/// allure order.
pub fn find_enemy(w: &World, id: Id, r: f32) -> Option<Id> {
    let me = w.ents.get(&id)?;
    let mut best: Option<(f32, Id)> = None;
    for e in w.ents.values() {
        if e.id == id || !attackable(e) || !at_war(w, me.kingdom, e.kingdom) {
            continue;
        }
        let d = dist(me.pos, e.pos);
        if d <= r && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, e.id));
        }
    }
    best.map(|b| b.1)
}

/// AttackEntityTask's reaction 0x50c4d0 [O]: does the fight on `current`
/// go on when `attacker` hits the unit? It switches when the current
/// target is farther than `m2AttackEntityTask_ResetDistance` (25) and the
/// attacker nearer than it, or when the attacker has a harm action and the
/// current target has none (0x4f8c70 ActionManager, 0x506990(0): an action
/// of alignment 0) [I: alignment 0 read as harm; the +0x32 behaviour flag
/// that skips the distance rule is taken as clear].
pub fn attack_keeps(w: &World, id: Id, current: Id, attacker: Id) -> bool {
    if current == attacker {
        return true;
    }
    let (Some(me), Some(c), Some(a)) = (w.ents.get(&id), w.ents.get(&current), w.ents.get(&attacker)) else { return false };
    let reset = w.task_set.attack_entity_reset_distance;
    let d3 = |p: &super::Ent| ((p.pos.x - me.pos.x).powi(2) + (p.pos.y - me.pos.y).powi(2) + (p.z - me.z).powi(2)).sqrt();
    if d3(c) > reset && d3(a) < reset {
        return false;
    }
    let harm = |e: &super::Ent| e.def.actions.iter().any(|x| x.alignment == m2_game::combat::Alignment::Harm);
    if a.def.actions.is_empty() {
        return true;
    }
    harm(a) <= harm(c)
}

/// The nearest living building of the unit's kingdom that passes `f`.
fn nearest_building(w: &World, id: Id, f: impl Fn(&super::Ent) -> bool) -> Option<Id> {
    let me = w.ents.get(&id)?;
    let mut best: Option<(f32, Id)> = None;
    for e in w.ents.values() {
        if e.kind != Kind::Building || !e.alive || e.kingdom.is_none() || e.kingdom != me.kingdom || !f(e) {
            continue;
        }
        let d = dist(me.pos, e.pos);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, e.id));
        }
    }
    best.map(|b| b.1)
}

/// Evaluate: can `kind` run now, and on which target.
/// Elixir type 6 (table 0x8ad800).
const ELIXIR_SPEED: u8 = 6;

pub fn evaluate(w: &World, id: Id, kind: TaskKind, params: &TaskParams) -> Option<Option<Id>> {
    use TaskKind as K;
    let me = w.ents.get(&id)?;
    let u = me.unit.as_ref()?;
    let k = me.kingdom.and_then(|k| w.kingdoms.list.get(k));
    match kind {
        K::RandomWalk | K::Waiting | K::Hunting | K::SearchAdventure | K::Sleep | K::Patrol => Some(None),
        // GoHomeTask (ctor 0x510dd0, only in the hero and hero-monster golem
        // groups 0x4e6da0 / 0x4e5200: an order): walk to the home and stay
        // (GoHomeMovement 0x883ab4 + UseBuilding) [O]; the port's stay ends
        // like a safety stay [I].
        K::GoHome => me.home.filter(|h| w.ents.get(h).is_some_and(|b| b.alive && b.door.is_some())).map(Some),
        K::AttackEntity => {
            if let TaskParams::ReactAttack { target, .. } = params {
                let t = uid(*target);
                return w.ents.get(&t).filter(|t| t.alive && at_war(w, me.kingdom, t.kingdom)).map(|_| Some(t));
            }
            if !(me.has_class("hero") || me.has_class("monster") || u.class == Some(m2_game::tasks::framework::BehaviourClass::HeroMonster)) {
                return None;
            }
            let crazy = matches!(params, TaskParams::Attack { b: true, .. });
            super::ability::attack_target(w, id, crazy).map(Some)
        }
        K::HealEntity => super::ability::heal_target(w, id).map(Some),
        K::BuffEntity => super::ability::buff_target(w, id).map(Some),
        K::Theft => super::ability::theft_target(w, id).map(Some),
        K::CollectLoot => super::ability::best_offer(w, id, kind).flatten().map(|(_, t)| Some(t)),
        K::Casting => {
            if let TaskParams::Chosen = params {
                return u.chosen.map(Some);
            }
            super::ability::best_offer(w, id, kind).flatten().map(|(_, t)| Some(t))
        }
        K::GoSafetyBuilding | K::GoSafetyBuildingFear => {
            // The fear task runs when a reflex put the unit into safety mode.
            let homeless = matches!(params, TaskParams::GoSafety { homeless: true, .. }) || kind == K::GoSafetyBuildingFear;
            // Candidates 0x512bc0 ask for no enemy: a peasant's offer is its
            // home, anyone else's the GoSafetyBuildingTestFunctor buildings
            // (MCP procedure_pseudo_code
            // ev_7d17ecc960aa1e160ad4ad0f9a7e16dfba4ef5cd36197e47276be496fd63a070),
            // so idle peasants and taxers wait inside [R record_town.js,
            // single_02: most of the peasants' seconds inside from the first
            // minute].
            if me.has_class("hero") && !homeless {
                // GoSafetyBuildingTestFunctor (0x522090) over the building
                // observer [O]: relation 3 (own), alive, not 0x544290 / 0x544380
                // (health below 5 %), a machine (+0x7c) that takes the hero's
                // personal card (0x431990), and a rest commodity (shop category
                // 8, 0x58a880 / 0x58bfe0) whose price is at most the money on
                // the hero's card: 0x4b1120 on card +0x20 first, then on the
                // price from vt+0x18; `FCOMP` + `TEST AH,0x41` + `JNP` accept
                // price < money or price == money (REA instructions 0x5221d0..
                // 0x522207) [O]. Heroes with a lord (0x5133e0: hall_lords or
                // tag 0xacb7c4 instead) are not modelled. [I: the pick among
                // candidates is the nearest, the scorer's term is
                // not read.] Game run tt-2604 [R]: 292 GoSafetyBuilding starts
                // from heroes in 1121 s and no RandomWalk; the port had offered
                // none, so every relaxation ended in RandomWalk.
                let gold = me.gold;
                return nearest_building(w, id, |b| {
                    !b.in_build
                        && b.hp >= 0.05 * b.max_hp
                        && b.def.accepts_personal.iter().any(|c| me.def.card_classes.contains(c))
                        && w.shops.by_entity(&b.def.name).is_some_and(|sh| {
                            sh.list(m2_game::economy::trading::CommodityType::Rest).iter().any(|c| c.enabled && c.cost.as_ref().map_or(0.0, |t| t.value[0]) <= gold)
                        })
                })
                .map(Some);
            }
            let home = me.home.filter(|h| w.ents.get(h).is_some_and(|b| b.alive));
            home.or_else(|| nearest_building(w, id, |b| b.door.is_some())).map(Some)
        }
        K::Purchase => {
            // 0x4fbf00 per shop: the nearest one with something to buy.
            let shop = nearest_building(w, id, |b| w.purchase_offer(id, b.id).is_some())?;
            Some(Some(shop))
        }
        K::UndergoTreatment => {
            let pct = me.hp / me.max_hp * 100.0;
            if pct >= w.task_set.undergo_treatment_percent_health {
                return None;
            }
            me.home.filter(|h| w.ents.get(h).is_some_and(|b| b.alive)).map(Some)
        }
        K::CollectDuty => {
            let min = k.map_or(100.0, |k| k.min_collect_money);
            nearest_building(w, id, |b| b.gold >= min && !b.has_class("castle")).map(Some)
        }
        K::PayDuty => {
            let TaskParams::PayDuty { tags, .. } = params else { return None };
            // 0x516620: the kingdom's min_duty_money for a taxer, else the
            // tax card's SatietyBarrier (0 for the caravan).
            let min = if me.has_class("taxer") { k.map_or(100.0, |k| k.min_duty_money) } else { 0.0 };
            if me.tax_gold < min {
                return None;
            }
            nearest_building(w, id, |b| tags.iter().any(|t| b.has_class(t))).map(Some)
        }
        K::AttackQuest | K::ProtectQuest | K::ExploreQuest => {
            if let TaskParams::Chosen = params {
                return u.chosen.map(Some);
            }
            super::quest::best_of(w, id, kind).map(|(_, t)| Some(t))
        }
        K::RepairBuilding => {
            // RepairBuildingTestFunctor 0x51c1f0: an own, living building
            // that is not under magic construction and whose brownie mood
            // (Building +0x2c: value +0x30 against the scale +0x38) is below
            // 100, unless it is the building a PeasantExit just adopted (MCP
            // procedure_assembly
            // ev_63ecade5430c1627051bbafa00b3ecd060dadd7b39e7fa9237ff8aafd3a417a0;
            // [R exit3 trace, single_02: a castle at 1270/1500 health was
            // refused 208 times out of 211]). The Process repairs while
            // health < max. PeasantTargetManager's score: the claimed
            // building first (1000), else the building missing the most
            // health.
            let hurt = |b: &super::Ent| b.kind == Kind::Building && b.alive && b.kingdom.is_some() && b.kingdom == me.kingdom && b.hp < b.max_hp;
            if let Some(h) = me.repair_claim.filter(|h| w.ents.get(h).is_some_and(hurt)) {
                return Some(Some(h));
            }
            w.ents
                .values()
                .filter(|b| hurt(b) && b.mood < 100.0)
                .max_by(|a, b| (a.max_hp - a.hp).total_cmp(&(b.max_hp - b.hp)).then(dist(me.pos, b.pos).total_cmp(&dist(me.pos, a.pos))))
                .map(|b| Some(b.id))
        }
        _ => None,
    }
}

/// The `ask.xml` event a task voices as it starts (Ask 0x680820 with the
/// ask object pushed by the task: OnStart of ExploreQuest 0x504ab0 0xad0a7c,
/// the attack and protect quests 0x5066d0 / 0x5031c0, SearchAdventure
/// 0x51dbd0 0xad0a70, Purchase 0x518e60 0xad0a5c, UndergoTreatment 0x5215a0
/// 0xad0a80, RepairBuilding 0x51ba60 0xad0a54, 0x511910 0xad0a64 "lazy",
/// 0x5129f0 "fear"). [I] Theft, AttackEntity, PayDuty and
/// CollectDuty voice later in the original (when stealing 0x4d2fd0,
/// when the attack begins 0x50c790, at the duty cards
/// 0x428ff0 / 0x428850); the port voices them as they start.
pub fn start_ask(kind: TaskKind) -> Option<&'static str> {
    use TaskKind as K;
    Some(match kind {
        K::ExploreQuest => "explore_quest",
        K::AttackQuest => "attack_quest",
        K::ProtectQuest => "protect_quest",
        K::SearchAdventure => "search_adventure",
        K::Purchase => "purchase",
        K::UndergoTreatment => "undergo_treatment",
        K::RepairBuilding => "repair",
        K::GoSafetyBuilding => "go_safety_building_lazy",
        K::GoSafetyBuildingFear => "go_safety_building_fear",
        K::Theft => "theft",
        K::AttackEntity => "fight",
        K::PayDuty => "pay_duty",
        K::CollectDuty => "collect_duty",
        _ => return None,
    })
}

/// OnStart.
/// A task read from an original save (`behaviour {current_task}`,
/// Behaviour::Load 0x4b4550): started afresh toward the saved target.
pub(super) fn resume_task(w: &mut World, id: Id, kind: TaskKind, target: Option<Id>) {
    let mut t = Task::new(kind, if target.is_some() { TaskParams::Chosen } else { TaskParams::None }, target);
    if let Some(u) = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
        u.chosen = target.or(u.chosen);
    }
    start(w, id, &mut t);
    if let Some(u) = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
        u.task = Some(t);
    }
}

fn start(w: &mut World, id: Id, t: &mut Task) {
    use TaskKind as K;
    t.started = true;
    if let Some(event) = start_ask(t.kind) {
        w.events.push(super::Event::Ask { unit: id, event });
    }
    // OnStart (slot 22) sets the task's emotion (0x4edc30).
    if let Some(em) = super::emotion::on_start(t.kind) {
        w.set_emotion(id, em);
    }
    let now = w.now();
    let Some(e) = w.ents.get(&id) else { return };
    let (pos, home) = (e.pos, e.home.and_then(|h| w.ents.get(&h)).map(|h| h.approach.unwrap_or(h.pos)));
    match t.kind {
        K::RandomWalk => {
            let (min, max) = match t.params {
                TaskParams::RandomWalk { min, max } => (min, max),
                _ => (10.0, 15.0),
            };
            let peasant = w.ents[&id].unit.as_ref().and_then(|u| u.class) == Some(m2_game::tasks::framework::BehaviourClass::Peasant);
            let center = match home {
                Some(h) if peasant && dist(h, pos) > HOME_LEASH => h,
                _ => pos,
            };
            let mut rw = RandomWalkTask { min, max, ..Default::default() };
            with_mover(w, id, |mv, rng| rw.on_start(p2(center), rng, mv));
            t.body = Body::RandomWalk(rw);
        }
        K::Waiting => {
            let secs = match t.params {
                TaskParams::Waiting { secs } => secs,
                _ => 2.0,
            };
            let mut wt = WaitingTask { time: secs, deadline: 0 };
            wt.on_start(now);
            t.body = Body::Waiting(wt);
        }
        K::Hunting => {
            let mut h = HuntingTask::default();
            let (min, max) = (w.task_set.hunting_min_distance, w.task_set.hunting_max_distance);
            with_mover(w, id, |mv, rng| h.on_start(p2(pos), min, max, rng, mv));
            t.body = Body::Hunting(h);
        }
        K::SearchAdventure => {
            let mut s = SearchAdventureTask::default();
            let radii = w.ents[&id].unit.as_ref().and_then(|u| u.class).and_then(|c| c.random_walk_radii()).unwrap_or((10.0, 15.0));
            if with_mover(w, id, |mv, rng| s.on_start(p2(pos), radii, rng, mv)) == Some(true) {
                w.use_elixir(id, &[ELIXIR_SPEED]);
            }
            t.body = Body::Search(s);
        }
        K::Patrol => {
            let post = home.unwrap_or(pos);
            // The post's GuardPoint radii (its def's `guard_point`); the
            // phase stays with the unit [I].
            if let Some(gp) = w.ents[&id].home.and_then(|h| w.ents.get(&h)).and_then(|h| h.def.guard_point) {
                let u = w.ents.get_mut(&id).unwrap().unit.as_mut().unwrap();
                u.guard_point.zone_radius = gp.zone_radius;
                u.guard_point.guard_radius = gp.guard_radius;
            }
            let mut rng = w.task_rng;
            let route = {
                let u = w.ents.get_mut(&id).unwrap().unit.as_mut().unwrap();
                guard_route(&mut u.guard_point, p2(post), &mut rng)
            };
            w.task_rng = rng;
            // The radius test reads the post's own position (0x527690).
            let at = w.ents[&id].home.and_then(|h| w.ents.get(&h)).map_or(post, |h| h.pos);
            t.body = Body::Patrol { route, i: 0, walk: None, until: 0, post: Some(p2(at)), zone: None };
        }
        K::Sleep => {
            let secs = w.task_set.sleep_stand_time + w.task_set.sleep_sleep_time;
            t.body = Body::Sleep { until: now + (secs.max(1.0) * 1000.0) as i64 };
        }
        K::AttackQuest | K::ProtectQuest | K::ExploreQuest => {
            let Some(target) = t.target else {
                t.body = Body::Idle;
                return;
            };
            // OnStart (0x5066d0 / 0x5031c0 / 0x504ab0): join the order.
            super::quest::add_hero(w, id, t.kind, target);
            t.body = match t.kind {
                K::AttackQuest => {
                    // 0x5066d0: a speed elixir, no draw.
                    w.use_elixir(id, &[ELIXIR_SPEED]);
                    Body::AttackQuest
                }
                K::ProtectQuest => Body::Guard { walk: None, pe: Default::default() },
                _ => {
                    // 0x504ab0: one draw, `u <= 0.75` uses a speed elixir.
                    if m2_game::tasks::quests::explore_elixir_roll(&mut w.task_rng) {
                        w.use_elixir(id, &[ELIXIR_SPEED]);
                    }
                    Body::Explore { walk: None }
                }
            };
        }
        K::AttackEntity => {
            let target = t.target.or_else(|| super::ability::attack_target(w, id, false));
            // AttackEntityStaticParams +5 (0x4282d0's first argument):
            // an unlimited pursuit [O].
            let pursue_until = if matches!(t.params, TaskParams::Attack { a: true, .. }) { UNLIMITED } else { 0 };
            match target {
                Some(target) => {
                    t.fight = Some(Fight { target, walk: None, repath: 0, give_up: now + 30_000, chase: false, pursue_until });
                    t.body = Body::Attack;
                }
                None => t.body = Body::Idle,
            }
        }
        K::GoSafetyBuilding | K::GoSafetyBuildingFear | K::Purchase | K::UndergoTreatment | K::CollectDuty | K::PayDuty | K::GoHome => {
            let purpose = match t.kind {
                K::Purchase => Purpose::Purchase,
                K::UndergoTreatment => Purpose::Treatment,
                K::CollectDuty => Purpose::Collect,
                K::PayDuty => Purpose::Pay,
                _ => Purpose::Safety,
            };
            let at = t.target.and_then(|b| w.ents.get(&b)).map(|b| b.approach.or(b.door).unwrap_or(b.pos));
            let walk = at.and_then(|at| {
                let mut wk = WalkTask::new(WalkParams { point: p2(at), distance: 1.0, stop_at_end: true });
                with_mover(w, id, |mv, _| wk.on_start(mv))?;
                Some(wk)
            });
            t.body = Body::Visit { purpose, walk, until: 0 };
        }
        K::HealEntity | K::BuffEntity => {
            t.body = match t.target {
                Some(target) => Body::Cast { target, buff: t.kind == K::BuffEntity, cast: false, walk: None, repath: 0 },
                None => Body::Idle,
            };
        }
        K::Theft => {
            t.body = match t.target {
                Some(victim) => Body::Theft { victim, walk: None },
                None => Body::Idle,
            };
        }
        K::CollectLoot => {
            t.body = match t.target {
                Some(loot) => {
                    super::heroes::loot_start(w, loot);
                    Body::Loot { loot, walk: None, deadline: 0 }
                }
                None => Body::Idle,
            };
        }
        K::Casting => {
            t.body = match t.target {
                Some(tavern) => {
                    super::heroes::casting_start(w, id, tavern);
                    Body::Casting { tavern, walk: None, pe: Default::default() }
                }
                None => Body::Idle,
            };
        }
        K::RepairBuilding => {
            // OnStart 0x51ba60: 0x543c70(target, 0.5) cheers the brownie
            // (mood + m2Repair_DeltaMood) and halves its repair factor;
            // the repairer goes on the building's Home list (0x56be80).
            if let (Some(b), Some(e)) = (t.target, w.ents.get_mut(&id)) {
                e.repair_claim = Some(b);
            }
            if let Some(e) = t.target.and_then(|b| w.ents.get_mut(&b)) {
                let set = m2_game::buildings::consts::BuildingSettings::default();
                let mut br = m2_game::buildings::building::Brownie::default();
                br.mood.value = e.mood;
                br.factor = e.mood_factor;
                br.on_repair(0.5, &set);
                e.mood = br.mood.value;
                e.mood_factor = br.factor;
            }
            let at = t.target.and_then(|b| w.ents.get(&b)).map(|b| site_point(b, pos));
            let walk = at.and_then(|at| {
                let mut wk = WalkTask::new(WalkParams { point: p2(at), distance: 1.0, stop_at_end: true });
                with_mover(w, id, |mv, _| wk.on_start(mv))?;
                Some(wk)
            });
            t.body = Body::Repair { walk, skip: false };
        }
        _ => t.body = Body::Idle,
    }
}

/// The building's door, or nothing when the unit is too far from it.
fn at_door(w: &World, id: Id, b: Id) -> bool {
    let (Some(e), Some(b)) = (w.ents.get(&id), w.ents.get(&b)) else { return false };
    let door = b.approach.or(b.door).unwrap_or(b.pos);
    dist(e.pos, door) < 4.0 || dist(e.pos, b.pos) < b.def.radius + 3.0
}

pub(super) fn walk_status(w: &mut World, id: Id, wk: &WalkTask) -> Status {
    with_mover(w, id, |mv, _| wk.process(mv)).unwrap_or(Status::Failed)
}

pub(super) fn stop_walk(w: &mut World, id: Id, wk: &mut WalkTask) {
    with_mover(w, id, |mv, _| wk.on_stop(mv));
}

pub(super) fn enter(w: &mut World, id: Id, b: Id) {
    if let Some(e) = w.ents.get_mut(&id) {
        e.inside = Some(b);
        if let Some(u) = e.unit.as_mut() {
            u.motion.cur = None;
        }
    }
    w.party_entered(id, b);
}

pub fn leave(w: &mut World, id: Id) {
    let Some(b) = w.ents.get(&id).and_then(|e| e.inside) else { return };
    let at = w.ents.get(&b).map(|b| b.approach.or(b.door).unwrap_or(b.pos));
    if let Some(e) = w.ents.get_mut(&id) {
        e.inside = None;
        if let Some(at) = at {
            e.pos = at;
        }
    }
    w.party_left(id);
}

/// Settle a visit once the time inside is over.
/// The exit condition of a non-hero's safety stay (see Body::Visit): true
/// when the unit may leave.
fn safety_exit(w: &World, id: Id) -> bool {
    let Some(e) = w.ents.get(&id) else { return true };
    if e.has_class("hero") {
        return true;
    }
    // IsDone 0x514450: while the behaviour is in safety mode (+0x34) the
    // stay goes on and the exit condition is not asked (MCP
    // procedure_pseudo_code
    // ev_3e8579c6f8e4e7ea5733da598f94e158b57c2721a7d499ed986bbbdc47068fc5)
    // [R record_town.js single_02: fear stays median 140 s].
    if e.unit.as_ref().and_then(|u| u.behaviour.as_ref()).is_some_and(|b| b.is_safety_mode) {
        return false;
    }
    // A homeless peasant's GoSafetyBuilding {1, 0} (0x4e48f0) gets no exit
    // condition, so IsDone asks 0x514050, a sensor test around the
    // building [I: modelled as "no enemy within DANGER"]; PeasantExit is not
    // polled (its claim would cheer the castle on every pass).
    if e.has_class("peasant") && !e.home.is_some_and(|h| w.ents.get(&h).is_some_and(|b| b.alive)) {
        return find_enemy(w, id, DANGER).is_none();
    }
    let none = TaskParams::None;
    if e.has_class("peasant") {
        evaluate(w, id, TaskKind::RepairBuilding, &none).flatten().is_some()
    } else if e.has_class("taxer") {
        evaluate(w, id, TaskKind::CollectDuty, &none).flatten().is_some()
    } else {
        true
    }
}

/// A repairer's death stops its RepairBuildingTask too.
pub(super) fn repair_death(w: &mut World, id: Id) {
    let b = w.ents.get(&id).and_then(|e| e.unit.as_ref()).and_then(|u| u.task.as_ref()).filter(|t| matches!(t.body, Body::Repair { .. })).and_then(|t| t.target);
    if let Some(b) = b {
        repair_stop(w, id, b);
    }
}

/// RepairBuildingTask OnStop 0x51bac0: the brownie's repair factor is
/// doubled back (0x4c8df0(2.0)); a building still hurt with no peasant
/// left on its Home list has its mood capped at 80 (0x4c9120), so the
/// next peasant may come out to it. [R mood.js
/// single_02: the castle's factor goes 1 -> 0.5 at a repair start and back
/// to 1 when it ends.]
pub(super) fn repair_stop(w: &mut World, id: Id, b: Id) {
    // 0x56bc00: the repairer leaves the building's list, so its claim ends.
    if let Some(e) = w.ents.get_mut(&id) {
        e.repair_claim = None;
    }
    // The loop over the building's Home list (+0x3c..+0x40): the peasants
    // that claimed it (PeasantExit/Break 0x56be80) or repair it (OnStart
    // 0x51ba60 -> 0x56be80); the other adders 0x5101c0 and 0x522c90 are
    // not read [U] (MCP procedure_callers
    // ev_994338025c219e9c816e418b7614cca71500db2e35d18d8dea621c93f8d90c7e).
    let resident = w.ents.values().any(|e| e.alive && e.id != id && e.repair_claim == Some(b) && e.has_class("peasant"));
    let Some(e) = w.ents.get_mut(&b) else { return };
    let mut br = m2_game::buildings::building::Brownie::default();
    br.mood.value = e.mood;
    br.factor = e.mood_factor;
    br.on_repair_stop();
    if e.hp < e.max_hp && !resident && br.mood.value > 80.0 {
        br.mood.value = 80.0;
    }
    e.mood = br.mood.value;
    e.mood_factor = br.factor;
}

/// PeasantExit 0x4e4cf0 when it lets a peasant out: the RepairBuilding
/// target it found becomes the peasant's (0x4e50f0 / 0x56be80) and its
/// brownie is cheered (0x543c40: mood + m2Repair_DeltaMood).
fn claim_repair(w: &mut World, id: Id) {
    // Only the {0, 0} stay of a peasant with a living home polls PeasantExit.
    if !w.ents.get(&id).is_some_and(|e| e.has_class("peasant") && e.home.is_some_and(|h| w.ents.get(&h).is_some_and(|b| b.alive))) {
        return;
    }
    let Some(b) = evaluate(w, id, TaskKind::RepairBuilding, &TaskParams::None).flatten() else { return };
    let d = m2_game::buildings::consts::BuildingSettings::default().repair_delta_mood;
    if let Some(e) = w.ents.get_mut(&b) {
        e.mood = m2_sim::num::st(e.mood as f64 + d as f64);
    }
    if let Some(e) = w.ents.get_mut(&id) {
        e.repair_claim = Some(b);
    }
}

fn settle(w: &mut World, id: Id, purpose: Purpose, b: Id) {
    let Some(k) = w.ents.get(&id).and_then(|e| e.kingdom) else { return };
    match purpose {
        Purpose::Collect => {
            // CollectDuty 0x428690: the building's tax account onto the
            // taxer's tax card (0x717ec0).
            let gold = w.ents.get_mut(&b).map_or(0.0, |b| std::mem::take(&mut b.gold));
            if let Some(e) = w.ents.get_mut(&id) {
                e.tax_gold += gold;
            }
        }
        Purpose::Pay => {
            let _ = k;
            pay_tax_card(w, id, b);
            // PayDuty is_die (the caravan's preset): the payer is removed.
            let die = w.ents.get(&id).and_then(|e| e.unit.as_ref()).and_then(|u| u.class) == Some(m2_game::tasks::framework::BehaviourClass::Caravan);
            if die {
                // The task's finish (0x428ff0) raises sound event 0x12
                // (caravan_arrived) for a caravan, then removes it.
                if let Some(e) = w.ents.get(&id) {
                    let ev = super::Event::Caravan { kingdom: e.kingdom, at: [e.pos.x, e.pos.y, e.z], arrived: true };
                    w.events.push(ev);
                }
                w.kill(id, None);
            }
        }
        Purpose::Purchase => {
            // PurchaseMovement OnEnter 0x4c52f0 buys once (0x4fbf00 choice,
            // 0x4fb9a0 order); every order callback (0x580e30, 0x581130,
            // 0x5824a0, 0x583250, 0x583ad0, 0x5842d0, 0x5848f0, 0x585290,
            // 0x585ac0) sends the hero notify 0x59 on delivery, and
            // PurchaseTask's OnNotify 0x518fe0 answers 0x59 with 0x4c5230:
            // choose and order again, marking the visit complete only when
            // nothing more is bought (IsDone 0x4c5050) [O]. So a visit buys
            // until the needs or the purse run out; the port bought one item
            // per visit (12_trade_posts bot run: 73 buys, ~3,800 gold, its
            // heroes holding ~23,000). Orders arrive at once here (no
            // production time [I]). The bound is the port's guard.
            for _ in 0..64 {
                if w.buy(id, b).is_none() {
                    break;
                }
            }
        }
        Purpose::Treatment => {
            if let Some(e) = w.ents.get_mut(&id) {
                e.hp = e.max_hp;
            }
        }
        // Paid on the way in (see `inside`).
        Purpose::Safety => {}
    }
}

/// Once inside: GoSafetyBuildingMovement slot 5 0x514340 (normal mode)
/// and UndergoTreatmentMovement slot 5 0x4299a0 run 0x4f2530, the PayDuty
/// transfer 0x4291d0 and the rest purchase 0x5826b0 on every visit (REA
/// read_function_instructions
/// ev_98f41645ce0d75bf8ffb15e57c3369926816d8502b7ec2009f6d519304718d4c;
/// 0x4299a0 is vtable 0x883cac's slot, xrefs
/// ev_b481eaaf05fdb84e2375fa6676d5258e1bbaa892fe01eef412e3dfffd942f35e):
/// a hero resting in its guild leaves its tax card there, a taxer resting
/// in the castle pays whatever it carries [O]. [I] the port runs them when
/// the unit enters.
fn inside(w: &mut World, id: Id, b: Id) {
    pay_tax_card(w, id, b);
    buy_rest(w, id, b);
}

/// 0x5826b0: below 95 % health the unit buys the first rest it can afford
/// with its personal card (0x718080); the order (0x582b90 with a buyer)
/// credits the seller building's tax account [O]. [I] the port reads the
/// building's own enabled rest list (the game walks commodity list 8) and
/// heals by the stay, not by the order.
fn buy_rest(w: &mut World, id: Id, b: Id) {
    let Some(e) = w.ents.get(&id) else { return };
    if !(e.max_hp > 0.0 && e.hp / e.max_hp * 100.0 < 95.0) {
        return;
    }
    let gold = e.gold;
    let Some(bb) = w.ents.get(&b) else { return };
    let Some(sh) = w.shops.by_entity(&bb.def.name) else { return };
    let Some(price) = sh.list(m2_game::economy::trading::CommodityType::Rest).iter().filter(|c| c.enabled).map(|c| c.cost.as_ref().map_or(0.0, |t| t.value[0])).find(|p| *p <= gold) else { return };
    if let Some(e) = w.ents.get_mut(&id) {
        e.gold = m2_sim::num::st(e.gold as f64 - price as f64);
    }
    if let Some(bb) = w.ents.get_mut(&b) {
        bb.gold = m2_sim::num::st(bb.gold as f64 + price as f64);
    }
}

/// The PayDuty transfer 0x4291d0: the unit's whole tax card (+0x44) into
/// the building's cash machine (+0x7c); either missing → nothing. PutCard
/// 0x4319f0 needs the card's `CanGetFromCard` and, unless the unit has a
/// lord (lord id at Unit +0x28 non-empty; [I] the port has no lords on
/// units), a class of the card in the machine's `AcceptableCards {Tax}`
/// (0x431990). A CastleCashMachine pays the owner's treasury, a default
/// machine its tax account [O].
pub(super) fn pay_tax_card(w: &mut World, id: Id, b: Id) -> f32 {
    let (Some(me), Some(bb)) = (w.ents.get(&id), w.ents.get(&b)) else { return 0.0 };
    if !me.def.has_tax_card || bb.def.machine == 0 || !me.def.tax_card_get {
        return 0.0;
    }
    if !bb.def.accepts_tax.iter().any(|c| me.def.tax_card_classes.contains(c)) {
        return 0.0;
    }
    let castle = bb.def.machine == 2;
    let k = bb.kingdom;
    let gold = w.ents.get_mut(&id).map_or(0.0, |e| std::mem::take(&mut e.tax_gold));
    if castle {
        if let Some(king) = k.and_then(|k| w.kingdoms.list.get_mut(k)) {
            let _ = m2_game::economy::treasure::Keeper::add(king, m2_game::economy::treasure::Kind::Money, gold);
        }
    } else if let Some(bb) = w.ents.get_mut(&b) {
        bb.gold = m2_sim::num::st(bb.gold as f64 + gold as f64);
    }
    gold
}

/// One fight step: chase into reach, then swing (World::strike).
///
/// `zone`: a zone order's fight (AttackEntityInZone). Its AttackEntity
/// gets no static params (0x50ac70 calls SetParams 0x50bb80 with none),
/// so it keeps the ctor's (0x4282b0: +5 = 0) and its pursuit has the
/// time limit like a plain attack's [O]. Its pursuit is also lost
/// when the walk to the target fails (PursueTask Process 0x5080e0 returns
/// the walk sub-task's status, 2 on a failed walk [O]); the fight then
/// ends Failed for the zone to re-pick.
fn fight(w: &mut World, id: Id, f: &mut Fight, zone: bool) -> Status {
    let now = w.now();
    let Some(t) = w.ents.get(&f.target) else { return Status::Done };
    if !attackable(t) {
        return Status::Done;
    }
    // Blacked out after a pursuit ran out of time: wait, then end (the
    // +0x180 timer, 0x50c790) [O].
    if f.pursue_until < 0 {
        if let Some(mut wk) = f.walk.take() {
            stop_walk(w, id, &mut wk);
        }
        return if now >= -f.pursue_until { Status::Done } else { Status::Working };
    }
    let tp = t.pos;
    let t_radius = if t.is_unit() { t.unit.as_ref().map_or(0.5, |u| u.motion.radius) } else { t.def.radius };
    let me = &w.ents[&id];
    let my_radius = me.unit.as_ref().map_or(0.5, |u| u.motion.radius);
    let swinging = me.fighter.swing.is_some();
    let (melee, ranged) = w.reach(id);
    let reach = melee.max(ranged);
    // Edge to edge (0x4f7c60).
    let d = (dist(me.pos, tp) - t_radius - my_radius).max(0.0);
    // Only a pursuit gives up: in reach, AttackEntity keeps striking until
    // the target is gone or the attacker lets go (0x50c790) [O].
    if !swinging && !f.chase && d > reach && (d > sight(w, id) * 2.0 || now > f.give_up) {
        if let Some(mut wk) = f.walk.take() {
            stop_walk(w, id, &mut wk);
        }
        return Status::Failed;
    }
    if !swinging && d > reach {
        if (!f.chase || zone) && f.pursue_until != UNLIMITED {
            if f.pursue_until == 0 {
                f.pursue_until = now + (w.task_set.pursue_limit_time * 1000.0) as i64;
            } else if now >= f.pursue_until {
                if let Some(mut wk) = f.walk.take() {
                    stop_walk(w, id, &mut wk);
                }
                if let Some(ms) = w.ents[&id].def.black_out_ms.filter(|ms| *ms > 0) {
                    f.pursue_until = -(now + ms);
                    return Status::Working;
                }
                return Status::Done;
            }
        }
        if zone {
            if let Some(wk) = &f.walk {
                if walk_status(w, id, wk) == Status::Failed {
                    if let Some(mut wk) = f.walk.take() {
                        stop_walk(w, id, &mut wk);
                    }
                    return Status::Failed;
                }
            }
        }
        if f.walk.is_none() || now >= f.repath {
            if let Some(mut wk) = f.walk.take() {
                stop_walk(w, id, &mut wk);
            }
            // A building is approached at the attacker's force point
            // (0x50c790 state 2 → 0x52c5b0) [O].
            let (point, distance) = match w.approach_point(id, f.target, m2_game::combat::Alignment::Harm) {
                Some((pt, r)) => (p2(pt), r.max(0.5)),
                None => (p2(tp), (reach * 0.8 + t_radius + my_radius).max(0.5)),
            };
            let mut wk = WalkTask::new(WalkParams { point, distance, stop_at_end: true });
            with_mover(w, id, |mv, _| wk.on_start(mv));
            f.walk = Some(wk);
            f.repath = now + 700;
        }
        return Status::Working;
    }
    if f.pursue_until != UNLIMITED {
        f.pursue_until = 0;
    }
    if let Some(mut wk) = f.walk.take() {
        stop_walk(w, id, &mut wk);
        let _ = with_mover(w, id, |mv, _| mv.rotate(p2(tp)));
    }
    match w.strike(id, f.target, d) {
        super::fight::Strike::Killed => Status::Done,
        super::fight::Strike::Busy => {
            f.give_up = f.give_up.max(now + 5000);
            Status::Working
        }
        // No usable action (cooling down or out of reach for all of them).
        super::fight::Strike::Idle => Status::Working,
    }
}

/// HealEntity / BuffEntity Process (0x5091a0 / 0x50de60) with the
/// attacker in mode 1 / 2: done when the target is gone, dead or (heal)
/// at full health; failed when it is inside a building; pursue it into
/// the reach of the actions, then one cast, done when the attacker is idle
/// again. [I] failed when no action is usable before the cast (attacker
/// state 1).
fn cast(w: &mut World, id: Id, target: Id, buff: bool, c: &mut bool, walk: &mut Option<WalkTask>, repath: &mut i64) -> Status {
    let now = w.now();
    let swinging = w.ents.get(&id).is_some_and(|e| e.fighter.swing.is_some());
    let stop = |w: &mut World, walk: &mut Option<WalkTask>| {
        if let Some(mut wk) = walk.take() {
            stop_walk(w, id, &mut wk);
        }
    };
    let Some(t) = w.ents.get(&target).filter(|t| t.alive) else {
        if swinging {
            return Status::Working;
        }
        stop(w, walk);
        return Status::Done;
    };
    if t.inside.is_some() {
        stop(w, walk);
        return Status::Failed;
    }
    if !buff && t.max_hp <= t.hp && !swinging {
        stop(w, walk);
        return Status::Done;
    }
    if *c && !swinging {
        return Status::Done;
    }
    let tp = t.pos;
    let t_radius = if target == id { 0.0 } else { t.unit.as_ref().map_or(0.5, |u| u.motion.radius) };
    let me = &w.ents[&id];
    let my_radius = if target == id { 0.0 } else { me.unit.as_ref().map_or(0.5, |u| u.motion.radius) };
    let (melee, ranged) = w.reach(id);
    let reach = melee.max(ranged);
    let d = (dist(me.pos, tp) - t_radius - my_radius).max(0.0);
    if !swinging && d > reach {
        if walk.is_none() || now >= *repath {
            stop(w, walk);
            let mut wk = WalkTask::new(WalkParams { point: p2(tp), distance: (reach * 0.8 + t_radius + my_radius).max(0.5), stop_at_end: true });
            with_mover(w, id, |mv, _| wk.on_start(mv));
            *walk = Some(wk);
            *repath = now + 700;
        }
        return Status::Working;
    }
    if walk.is_some() {
        stop(w, walk);
        if target != id {
            let _ = with_mover(w, id, |mv, _| mv.rotate(p2(tp)));
        }
    }
    let align = if buff { m2_game::combat::Alignment::Buff } else { m2_game::combat::Alignment::Heal };
    match w.strike_as(id, target, d, align) {
        super::fight::Strike::Busy => {
            *c = true;
            Status::Working
        }
        super::fight::Strike::Killed => Status::Done,
        super::fight::Strike::Idle if *c => Status::Done,
        super::fight::Strike::Idle => Status::Failed,
    }
}

/// Theft Process (0x5203a0): a victim that is neither a living building
/// nor a unit fails it; walk to it (MakeOffer 0x520910: the door of a
/// building, within the rpg row's h2hDa), then steal and finish.
fn theft(w: &mut World, id: Id, victim: Id, walk: &mut Option<WalkTask>) -> Status {
    let ok = w.ents.get(&victim).is_some_and(|v| (v.alive && v.kind == Kind::Building) || v.is_unit());
    let Some((at, reach)) = ok.then(|| super::ability::theft_point(w, id, victim)).flatten() else {
        if let Some(mut wk) = walk.take() {
            stop_walk(w, id, &mut wk);
        }
        return Status::Failed;
    };
    let here = w.ents.get(&id).map_or(at, |e| e.pos);
    if dist(here, at) > reach.max(1.0) {
        if walk.is_none() {
            let mut wk = WalkTask::new(WalkParams { point: p2(at), distance: reach.max(1.0) * 0.9, stop_at_end: true });
            with_mover(w, id, |mv, _| wk.on_start(mv));
            *walk = Some(wk);
        }
        let s = with_mover(w, id, |mv, _| walk.as_mut().unwrap().process(mv)).unwrap_or(Status::Failed);
        if s == Status::Failed {
            *walk = None;
            return Status::Failed;
        }
        if s == Status::Working {
            return Status::Working;
        }
        *walk = None;
    }
    w.steal(id, victim);
    Status::Done
}

/// The AttackEntityInZone zone of a ProtectEntity body: the protected
/// target's position and the external radius.
fn protect_zone(w: &World, t: &Task) -> Option<(V2, f32)> {
    match &t.body {
        Body::Scripted(super::orders::Run::Protect { target, radius, .. }) => w.ents.get(target).map(|e| (e.pos, radius * 1.25)),
        Body::Guard { .. } => {
            let te = w.ents.get(&t.target?)?;
            let r = m2_game::targets::flags::guard_radius(te.kind == Kind::Building, &w.target_set) as f32;
            Some((te.pos, m2_game::tasks::quests::protect_quest_params(r, false).outer))
        }
        Body::Casting { tavern, .. } => w.ents.get(tavern).map(|e| (e.pos, m2_game::tasks::quests::casting_params(w.heroes.c.present_prize).outer)),
        _ => None,
    }
}

/// Process: one step of the current task.
fn process(w: &mut World, id: Id, t: &mut Task) -> Status {
    if !t.started {
        start(w, id, t);
    }
    let now = w.now();
    // AttackEntityInZone Process 0x50aa30: a target that is no longer
    // within the external radius of the zone's centre is dropped and the
    // zone picks again (0x50a900); the attack itself pursues the target
    // however far (AttackEntityTask's PursueTask has no sight leash).
    if let (Some(f), Body::Scripted(super::orders::Run::AttackZone { center, external, .. })) = (&t.fight, &t.body) {
        if !w.ents.get(&f.target).is_some_and(|e| dist(e.pos, *center) < *external) {
            if let Some(mut wk) = t.fight.take().and_then(|f| f.walk) {
                stop_walk(w, id, &mut wk);
            }
        }
    }
    // ProtectEntity's AttackEntityInZone (offer 0x5175d0: centre the
    // target's position, external +0x60) drops a target beyond the
    // external radius alike [O]: 1.25 r for a protect order (0x4c7940
    // stores r and 1.25 r), the outer radius for ProtectQuest and
    // CastingTask.
    if let Some((c, ext)) = t.fight.as_ref().and_then(|_| protect_zone(w, t)) {
        if !t.fight.as_ref().and_then(|f| w.ents.get(&f.target)).is_some_and(|e| dist(e.pos, c) < ext) {
            if let Some(mut wk) = t.fight.take().and_then(|f| f.walk) {
                stop_walk(w, id, &mut wk);
            }
        }
    }
    // PatrolTask's zone drops a target beyond the external radius alike.
    if let (Some(f), Body::Patrol { zone: Some(c), .. }) = (&t.fight, &t.body) {
        let ext = w.ents[&id].unit.as_ref().map_or(10.0, |u| u.guard_point.guard_radius);
        if !w.ents.get(&f.target).is_some_and(|e| dist(e.pos, *c) < ext) {
            if let Some(mut wk) = t.fight.take().and_then(|f| f.walk) {
                stop_walk(w, id, &mut wk);
            }
        }
    }
    if let Some(mut f) = t.fight.take() {
        let zone = match &t.body {
            Body::Scripted(super::orders::Run::AttackZone { center, internal, .. }) => Some((*center, *internal)),
            _ => None,
        };
        let s = fight(w, id, &mut f, zone.is_some());
        if s == Status::Working {
            t.fight = Some(f);
            return s;
        }
        // A zone fight whose pursuit is lost: the zone picks another
        // target (Process 0x50aa30 -> re-pick 0x50a900). [R]
        // roundE-single02-13060: 201 of 201 next picks after a lost
        // pursuit start from the lost target and take a different one
        // (median 2.0 s later; the port re-picks at once [I]).
        if let (Status::Failed, Some((c, r))) = (s, zone) {
            if let Some(e) = super::ability::zone_target_but(w, id, c, r, Some(f.target)) {
                t.fight = Some(super::orders::fight_on(w, e, true));
                return Status::Working;
            }
        }
        // The fight was a sub-task of a roam: the roam ends with it. A
        // quest goes on (its Process looks at the target and the order).
        if !matches!(t.body, Body::AttackQuest | Body::Guard { .. } | Body::Casting { .. } | Body::Scripted(_) | Body::Patrol { zone: Some(_), .. }) {
            t.ok = s == Status::Done;
            return s;
        }
    }
    let mut body = std::mem::replace(&mut t.body, Body::Idle);
    let s = match &mut body {
        Body::Idle => Status::Failed,
        Body::RandomWalk(rw) => with_mover(w, id, |mv, _| rw.process(mv)).unwrap_or(Status::Failed),
        Body::Waiting(wt) => wt.process(now, Status::Working),
        Body::Hunting(h) => {
            let enemy = super::ability::attack_target(w, id, false);
            let period = w.task_set.hunting_update_time;
            let mut rng = w.task_rng;
            let r = h.update(period, now, &mut rng, |a| a == Attempt::AttackEntity && enemy.is_some());
            w.task_rng = rng;
            roam(w, id, t, r, enemy, &mut h.sub)
        }
        Body::Search(s) => {
            let enemy = super::ability::attack_target(w, id, false);
            let period = w.task_set.search_adventure_update_time;
            let mut rng = w.task_rng;
            let r = s.update(period, now, &mut rng, |a| a == Attempt::AttackEntity && enemy.is_some());
            w.task_rng = rng;
            roam(w, id, t, r, enemy, &mut s.sub)
        }
        Body::Patrol { route, i, walk, until, post, zone } => {
            // PatrolTask Process 0x527120 [O]: in the zone phase the
            // sub-task (AttackEntityInZone, 0x50aa30) picks the next target
            // within the zone radius of its centre; with none left, it
            // ends and GuardTask starts over (0x427d00: OnStart 0x528220
            // draws a new round). In the guard phase, a guard within the
            // post's guard radius tries a zone round its own position
            // (0x526d00: static params 0x427fc0 with the GuardPoint's zone
            // radius +0x20 and guard radius +0x24, getters 0x5277a0 and
            // 0x5277e0) every quant. Guards fight only so: the game's
            // single_02 guards ran PatrolTask/GuardTask or
            // PatrolTask/AttackEntityInZoneTask, never a bare
            // AttackEntity (record_town.js, town-single_02-36960) [R].
            let gp = w.ents[&id].unit.as_ref().map(|u| u.guard_point).unwrap_or_default();
            if let Some(c) = *zone {
                if let Some(e) = super::ability::zone_target(w, id, c, gp.zone_radius) {
                    t.fight = Some(Fight { target: e, walk: None, repath: 0, give_up: now + 30_000, chase: true, pursue_until: 0 });
                    return Status::Working;
                }
                *zone = None;
                let mut rng = w.task_rng;
                let me = &w.ents[&id];
                let p = p2(me.home.and_then(|h| w.ents.get(&h)).map(|h| h.approach.unwrap_or(h.pos)).unwrap_or(me.pos));
                *route = guard_route(&mut w.ents.get_mut(&id).unwrap().unit.as_mut().unwrap().guard_point, p, &mut rng);
                w.task_rng = rng;
                *i = 0;
                *until = 0;
                return Status::Working;
            }
            let me = w.ents[&id].pos;
            if post.is_some_and(|p| dist(me, V2 { x: p.0, y: p.1 }) <= gp.guard_radius) {
                if let Some(e) = super::ability::zone_target(w, id, me, gp.zone_radius) {
                    if let Some(mut wk) = walk.take() {
                        stop_walk(w, id, &mut wk);
                    }
                    *zone = Some(me);
                    t.fight = Some(Fight { target: e, walk: None, repath: 0, give_up: now + 30_000, chase: true, pursue_until: 0 });
                    return Status::Working;
                }
            }
            if let Some(wk) = walk {
                match walk_status(w, id, wk) {
                    Status::Working => Status::Working,
                    _ => {
                        *walk = None;
                        *until = now + 2000;
                        *i += 1;
                        Status::Working
                    }
                }
            } else if *until != 0 && now < *until {
                Status::Working
            } else if *i >= route.len() {
                Status::Done
            } else {
                let mut wk = WalkTask::new(WalkParams::to(route[*i]));
                with_mover(w, id, |mv, _| wk.on_start(mv));
                *walk = Some(wk);
                Status::Working
            }
        }
        Body::Visit { purpose, walk, until } => {
            let Some(b) = t.target else { return Status::Failed };
            if !w.ents.get(&b).is_some_and(|b| b.alive) {
                leave(w, id);
                Status::Failed
            } else if let Some(wk) = walk {
                match walk_status(w, id, wk) {
                    Status::Working => Status::Working,
                    st => {
                        stop_walk(w, id, wk);
                        *walk = None;
                        if st == Status::Failed && !at_door(w, id, b) {
                            Status::Failed
                        } else {
                            let secs = match purpose {
                                Purpose::Purchase => w.task_set.purchase_buying_time,
                                Purpose::Treatment => 10.0,
                                // GoSafetyBuildingMovement OnEnter 0x514340 [O]
                                // sets the stay deadline (+0x20) for a hero
                                // only; a non-hero's stay is polled below.
                                Purpose::Safety if w.ents.get(&id).is_some_and(|e| e.has_class("hero")) => 8.0,
                                Purpose::Safety => 0.0,
                                Purpose::Collect | Purpose::Pay => 1.5,
                            };
                            enter(w, id, b);
                            if matches!(purpose, Purpose::Safety | Purpose::Treatment) {
                                inside(w, id, b);
                            }
                            // The movements' OnEnter (slot 3: 0x513c10,
                            // 0x4c4f00, 0x429950, 0x428ff0) clear the
                            // emotion; CollectDutyMovement does not.
                            if *purpose != Purpose::Collect {
                                w.set_emotion(id, None);
                            }
                            *until = now + (secs * 1000.0) as i64;
                            Status::Working
                        }
                    }
                }
            } else if *purpose == Purpose::Safety && now >= *until && !safety_exit(w, id) {
                // IsDone 0x514450 [O]: a non-hero with an exit condition
                // (GoSafetyBuildingDynamicParams +4) polls it every 2.5 s
                // (0x48f760(2.5)) and stays while it fails: PeasantExit
                // 0x4e4cf0 = a RepairBuilding target, TaxerExit 0x4e39f0 =
                // a CollectDuty target. Without one it leaves at once.
                *until = now + 2500;
                Status::Working
            } else if now < *until {
                // GoSafetyBuildingMovement::IsDone (0x514450): a hurt hero
                // stays inside until healed.
                if *purpose == Purpose::Safety && w.ents.get(&id).is_some_and(|e| e.hp < e.max_hp) {
                    *until = (*until).max(now + 250);
                }
                Status::Working
            } else {
                if *purpose == Purpose::Safety {
                    claim_repair(w, id);
                }
                settle(w, id, *purpose, b);
                leave(w, id);
                Status::Done
            }
        }
        Body::Repair { walk, skip } => {
            let Some(b) = t.target else { return Status::Failed };
            let Some((alive, hp, max)) = w.ents.get(&b).map(|b| (b.alive, b.hp, b.max_hp)) else { return Status::Failed };
            if !alive || hp >= max {
                if let Some(wk) = walk {
                    stop_walk(w, id, wk);
                }
                Status::Done
            } else if let Some(wk) = walk {
                match walk_status(w, id, wk) {
                    Status::Working => Status::Working,
                    st => {
                        stop_walk(w, id, wk);
                        *walk = None;
                        if st == Status::Failed && !near_site(w, id, b) {
                            Status::Failed
                        } else {
                            Status::Working
                        }
                    }
                }
            } else {
                // RepairBuildingTask (0x51bb70): each process adds
                // f32(delta * m2Repair_Speed) to the building's health. [R:
                // the game adds on every second quant of a repairer (349 of
                // 350 gaps between one peasant's adds are two quants; castle
                // 600 -> 1339 in about 36 s), so about 22.5 health a second.
                // O: the task is processed from the behaviour's update, due
                // every update period (0.1 s, behaviour::settings, cadence 0x4b68a0), i.e. every second
                // 50 ms quant, so no extra skip here.]
                let _ = skip;
                let step = (w.clock.delta * w.task_set.repair_speed) as f32;
                if let Some(e) = w.ents.get_mut(&b) {
                    e.hp = (e.hp + step).min(e.max_hp);
                }
                Status::Working
            }
        }
        Body::AttackQuest => quest_attack(w, id, t),
        Body::Guard { walk, pe } => quest_guard(w, id, t, walk, pe),
        Body::Explore { walk } => quest_explore(w, id, t, walk),
        Body::Scripted(r) => super::orders::process(w, id, &mut t.fight, r),
        Body::Attack => Status::Done,
        Body::Cast { target, buff, cast: c, walk, repath } => cast(w, id, *target, *buff, c, walk, repath),
        Body::Theft { victim, walk } => theft(w, id, *victim, walk),
        Body::Loot { loot, walk, deadline } => super::heroes::loot_process(w, id, *loot, walk, deadline),
        Body::Casting { tavern, walk, pe } => super::heroes::casting_process(w, id, *tavern, walk, pe, &mut t.fight),
        Body::Sleep { until } => {
            if now >= *until {
                Status::Done
            } else {
                Status::Working
            }
        }
    };
    t.body = body;
    if s == Status::Done {
        t.ok = true;
    }
    s
}

/// AttackQuest Process (0x506610): done when the target is gone or inside
/// a building or the kingdom's attack order on it is gone; otherwise fight
/// it (the sub-task's end starts another attack, 0x505d50). The heal and
/// buff sub-tasks between attacks (0x505730, 0x505690) need spells and are
/// not run here.
fn quest_attack(w: &mut World, id: Id, t: &mut Task) -> Status {
    let Some(target) = t.target else { return Status::Failed };
    let live = w.ents.get(&target).is_some_and(|e| attackable(e) && e.inside.is_none());
    if !live || super::quest::order_of(w, id, target, m2_game::targets::flags::FlagKind::Attack).is_none() {
        return Status::Done;
    }
    let now = w.now();
    t.fight = Some(Fight { target, walk: None, repath: 0, give_up: now + 30_000, chase: true, pursue_until: 0 });
    Status::Working
}

/// ProtectQuest Process (0x502b90): done when the target or the kingdom's
/// protect order on it is gone. Its ProtectEntity sub-task (params
/// `[0.85 r, r]`, r = `flags::guard_radius`, 0x502a90 / 0x429710) is
/// [`super::orders::protect_step`] with inner 0.85 r. [O]
fn quest_guard(w: &mut World, id: Id, t: &mut Task, walk: &mut Option<WalkTask>, pe: &mut super::orders::ProtectState) -> Status {
    let Some(target) = t.target else { return Status::Failed };
    let Some(te) = w.ents.get(&target).filter(|e| e.alive) else { return Status::Done };
    if super::quest::order_of(w, id, target, m2_game::targets::flags::FlagKind::Protect).is_none() {
        return Status::Done;
    }
    let building = te.kind == Kind::Building;
    let r = m2_game::targets::flags::guard_radius(building, &w.target_set) as f32;
    let inner = m2_game::tasks::quests::protect_quest_params(r, false).inner;
    let mut fight = t.fight.take();
    let st = super::orders::protect_step(w, id, target, inner, pe, walk, &mut fight);
    if let Some(f) = fight.as_mut() {
        f.chase = false;
    }
    t.fight = fight;
    st
}

/// ExploreQuest Process (0x504520, m2-game `ExploreQuest::after_sub`):
/// pursue the flag (radius `m2ExploreFlag_ActivationRadius`); when the
/// pursuit ends within twice that radius (3-D) the flag is completed
/// (0x59a670) and the task is done. A pursuit that ends further away counts
/// a failure and the task ends with the pursuit's status; after more than
/// two failures the flag is completed anyway. The count lives with the
/// unit: the game keeps it on the task object and never resets it.
fn quest_explore(w: &mut World, id: Id, t: &mut Task, walk: &mut Option<WalkTask>) -> Status {
    let Some(flag) = t.target else { return Status::Failed };
    let Some(i) = super::quest::explore_flag(w, id, flag) else { return Status::Done };
    let fp = w.flags[i].pos;
    if let Some(wk) = walk {
        let st = walk_status(w, id, wk);
        if st == Status::Working {
            return Status::Working;
        }
        stop_walk(w, id, wk);
        *walk = None;
        let Some(me) = w.ents.get(&id) else { return Status::Failed };
        let dz = me.z - w.ground(fp);
        let d3 = ((dist(me.pos, fp) as f64).powi(2) + (dz as f64).powi(2)).sqrt();
        let radius = w.target_set.explore_flag_activation_radius;
        let u = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).unwrap();
        let mut eq = m2_game::tasks::quests::ExploreQuest { attempts: u.explore_tries };
        let step = eq.after_sub(true, st, d3, radius);
        u.explore_tries = eq.attempts;
        match step {
            m2_game::tasks::quests::ExploreStep::Explore => {
                super::quest::complete_explore(w, id, flag);
                return Status::Done;
            }
            m2_game::tasks::quests::ExploreStep::PassStatus(s) => return s,
            m2_game::tasks::quests::ExploreStep::Repursue => {}
        }
    }
    let mut wk = WalkTask::new(WalkParams { point: p2(fp), distance: w.target_set.explore_flag_activation_radius, stop_at_end: true });
    with_mover(w, id, |mv, _| wk.on_start(mv));
    *walk = Some(wk);
    Status::Working
}

/// A roaming task's step: the sub-task it started, or its walk.
fn roam(w: &mut World, id: Id, t: &mut Task, started: Option<Attempt>, enemy: Option<Id>, sub: &mut Option<m2_game::tasks::wander::RoamSub>) -> Status {
    use m2_game::tasks::wander::RoamSub;
    if started == Some(Attempt::AttackEntity) {
        if let Some(target) = enemy {
            if let Some(RoamSub::Walk(_)) = sub {
                with_mover(w, id, |mv, _| {
                    if let Some(h) = mv.m.cur.as_ref().map(|m| m.handle) {
                        mv.stop(h)
                    }
                });
            }
            let now = w.now();
            t.fight = Some(Fight { target, walk: None, repath: 0, give_up: now + 30_000, chase: false, pursue_until: 0 });
            return Status::Working;
        }
    }
    match sub {
        Some(RoamSub::Walk(wk)) => walk_status(w, id, wk),
        _ => Status::Done,
    }
}

/// The ports of one unit for its behaviour's quant.
pub struct UnitEnv<'a> {
    pub w: &'a mut World,
    pub id: Id,
}

impl UnitEnv<'_> {
    fn unit(&self) -> Option<&super::Unit> {
        self.w.ents.get(&self.id)?.unit.as_deref()
    }
    fn unit_mut(&mut self) -> Option<&mut super::Unit> {
        self.w.ents.get_mut(&self.id)?.unit.as_deref_mut()
    }
    fn ent(&self) -> Option<&super::Ent> {
        self.w.ents.get(&self.id)
    }
    /// Stop a task: its walk, its fight, the building it is in.
    fn halt(&mut self, mut t: Task) {
        let id = self.id;
        // OnFinish (slot 23) of the emotion tasks clears it (0x4edc30).
        if t.started && super::emotion::clears_on_finish(t.kind) {
            self.w.set_emotion(id, None);
        }
        if let Some(mut f) = t.fight.take() {
            if let Some(mut wk) = f.walk.take() {
                stop_walk(self.w, id, &mut wk);
            }
        }
        if matches!(t.kind, TaskKind::AttackQuest | TaskKind::ProtectQuest | TaskKind::ExploreQuest) {
            super::quest::remove_hero(self.w, id);
        }
        if let (Body::Repair { .. }, Some(b)) = (&t.body, t.target) {
            repair_stop(self.w, id, b);
        }
        match &t.body {
            Body::Loot { loot, .. } => super::heroes::loot_stop(self.w, *loot),
            Body::Casting { tavern, .. } => super::heroes::casting_stop(self.w, id, *tavern),
            _ => {}
        }
        match &mut t.body {
            Body::RandomWalk(rw) => stop_walk(self.w, id, &mut rw.walk),
            Body::Visit { walk: Some(wk), .. }
            | Body::Patrol { walk: Some(wk), .. }
            | Body::Guard { walk: Some(wk), .. }
            | Body::Explore { walk: Some(wk) }
            | Body::Cast { walk: Some(wk), .. }
            | Body::Theft { walk: Some(wk), .. }
            | Body::Loot { walk: Some(wk), .. }
            | Body::Casting { walk: Some(wk), .. } => stop_walk(self.w, id, wk),
            Body::Scripted(r) => super::orders::halt(self.w, id, r),
            Body::Hunting(HuntingTask { sub: Some(m2_game::tasks::wander::RoamSub::Walk(wk)), .. })
            | Body::Search(SearchAdventureTask { sub: Some(m2_game::tasks::wander::RoamSub::Walk(wk)), .. }) => stop_walk(self.w, id, wk),
            _ => {}
        }
        leave(self.w, id);
    }
}

impl TaskPort for UnitEnv<'_> {
    fn has_group(&self, s: Strategy) -> bool {
        s != Strategy::None && self.unit().is_some()
    }
    fn current(&self) -> Option<TaskKind> {
        self.unit()?.task.as_ref().map(|t| t.kind)
    }
    fn can_stop(&mut self) -> bool {
        // A purchase or a treatment in progress finishes first.
        !self.unit().and_then(|u| u.task.as_ref()).is_some_and(|t| {
            matches!(t.body, Body::Visit { purpose: Purpose::Purchase | Purpose::Treatment, walk: None, .. })
        })
    }
    fn process(&mut self) -> TaskStatus {
        let Some(mut t) = self.unit_mut().and_then(|u| u.task.take()) else { return TaskStatus::Idle };
        let s = process(self.w, self.id, &mut t);
        if let Some(u) = self.unit_mut() {
            if u.task.is_none() {
                u.task = Some(t);
            }
        }
        match s {
            Status::Idle => TaskStatus::Idle,
            Status::Working => TaskStatus::Working,
            Status::Done => TaskStatus::Done,
            Status::Failed => TaskStatus::Failed,
        }
    }
    fn succeeded(&mut self) -> bool {
        self.unit().and_then(|u| u.task.as_ref()).is_some_and(|t| t.ok)
    }
    fn handles_react(&mut self, e: Option<EntityId>) -> bool {
        let id = self.id;
        if let Some(mut t) = self.unit_mut().and_then(|u| u.task.take()) {
            if let Body::Scripted(r) = &mut t.body {
                let took = super::orders::react(self.w, id, &mut t.fight, r, e.map(uid));
                if let Some(u) = self.unit_mut() {
                    u.task = Some(t);
                }
                return took;
            }
            if let Some(u) = self.unit_mut() {
                u.task = Some(t);
            }
        }
        // The current task's vt19 (called by ReactTo, slot 15 0x4273d0):
        // GoSafetyBuildingFearTask 0x511af0 and GoHomeTask 0x510fb0 return 1,
        // so a hero fleeing on its health reflex keeps running when hit;
        // GoSafetyBuildingTask 0x512b70 keeps running with its +0x3c flag,
        // with no attacker, or below m2GoSafetyBuilding_OnDamage_Health (50)
        // [O, vtables 0x893ecc / 0x893d34 / 0x893e34 read from the exe; REA
        // decompile-all]. Single_03 with the Kingdom Bot: the port's hunters
        // turned back on the skeleton hitting them and died; the game's
        // broke off at 14-40 % and healed at home [R bal-single_03-kai-5456].
        if let Some(cur) = self.current() {
            use m2_game::tasks::framework::{Reaction, TaskKind as FK};
            if let Some(fk) = FK::from_name(cur.name()) {
                match fk.info().reaction {
                    Reaction::Handled => return true,
                    Reaction::Rule(0x512b70) => {
                        let stay = matches!(self.unit().and_then(|u| u.task.as_ref()).map(|t| &t.params), Some(TaskParams::GoSafety { b5: true, .. }));
                        let (c, m) = self.health();
                        let set = m2_game::behaviour::settings::Settings::shipped();
                        return m2_game::tasks::building::go_safety_reaction(stay, e.is_some(), (c, m), set.go_safety_on_damage_health) == Reaction::Handled;
                    }
                    _ => {}
                }
            }
        }
        // AttackEntity's reaction (0x50c4d0): keep the fight or let the
        // behaviour react to the attacker.
        let cur = self.unit().and_then(|u| u.task.as_ref()).and_then(|t| t.fight.as_ref().map(|f| f.target).or(if t.kind == TaskKind::AttackEntity { t.target } else { None }));
        match (cur, e.map(uid)) {
            (Some(c), Some(a)) => attack_keeps(self.w, id, c, a),
            (Some(_), None) => true,
            (None, _) => self.current() == Some(TaskKind::AttackEntity),
        }
    }
    fn label(&self) -> String {
        self.current().map(|k| label(k).to_owned()).unwrap_or_default()
    }
    fn stop(&mut self) {
        if let Some(t) = self.unit_mut().and_then(|u| u.task.take()) {
            self.halt(t);
        }
    }
    fn try_start(&mut self, kind: TaskKind, params: &TaskParams) -> bool {
        match evaluate(self.w, self.id, kind, params) {
            Some(target) => {
                if let Some(u) = self.unit_mut() {
                    u.pending = Some(Task::new(kind, params.clone(), target));
                }
                true
            }
            None => false,
        }
    }
    fn init(&mut self, kind: TaskKind, params: &TaskParams) {
        let target = match params {
            TaskParams::ReactAttack { target, .. } => Some(uid(*target)),
            TaskParams::Chosen => self.unit().and_then(|u| u.chosen),
            _ => None,
        };
        if let Some(u) = self.unit_mut() {
            u.pending = Some(Task::new(kind, params.clone(), target));
        }
    }
    fn set_current(&mut self, kind: TaskKind) {
        let Some(u) = self.unit_mut() else { return };
        let t = match u.pending.take() {
            Some(t) if t.kind == kind => t,
            _ => Task::new(kind, TaskParams::None, None),
        };
        if let Some(old) = u.task.take() {
            self.halt(old);
        }
        let mut t = t;
        start(self.w, self.id, &mut t);
        if let Some(u) = self.unit_mut() {
            u.task = Some(t);
        }
    }
    fn set_dynamic(&mut self, _kind: TaskKind, _params: DynamicParams) {}
    fn choose_best(&mut self, list: &[TaskKind]) -> Option<TaskKind> {
        let (kind, target) = super::quest::choose_best(self.w, self.id, list)?;
        if let Some(u) = self.unit_mut() {
            u.chosen = Some(target);
        }
        Some(kind)
    }
    fn evaluate(&mut self, kind: TaskKind, params: &TaskParams) -> Option<Option<EntityId>> {
        evaluate(self.w, self.id, kind, params).map(|t| t.map(eid))
    }
    fn execute_order(&mut self) {
        super::orders::execute(self.w, self.id);
    }
}

impl UnitPort for UnitEnv<'_> {
    fn alive(&self) -> bool {
        self.ent().is_some_and(|e| e.alive)
    }
    fn game_mode(&self) -> bool {
        true
    }
    fn lock_ready(&self) -> bool {
        true
    }
    fn unlocked(&mut self) {}
    fn is_hero(&self) -> bool {
        self.ent().is_some_and(|e| e.has_class("hero"))
    }
    fn is_healer(&self) -> bool {
        self.ent().is_some_and(|e| e.has_class("healer"))
    }
    fn health(&self) -> (f32, f32) {
        self.ent().map_or((0.0, 1.0), |e| (e.hp, e.max_hp))
    }
    fn mana(&self) -> (f32, f32) {
        self.ent().filter(|e| e.fighter.has_mana).map_or((0.0, 0.0), |e| (e.fighter.mana, e.fighter.max_mana))
    }
    fn has_health_potion(&self) -> bool {
        self.w.has_health_potion(self.id)
    }
    fn use_elixir(&mut self, types: &[ElixirType]) -> bool {
        let kinds: Vec<u8> = types.iter().map(|t| *t as u8).collect();
        self.w.use_elixir(self.id, &kinds)
    }
    fn drink_potion(&mut self, health: bool) -> bool {
        if health {
            self.w.drink_health_potion(self.id)
        } else {
            self.w.drink_mana_potion(self.id)
        }
    }
    fn ask(&mut self, ask: Ask) {
        // 0x4b63f0 asks with 0xad0a38 ("hero"), 0x4b6980 with 0xad0a4c ("help").
        let event = match ask {
            Ask::Bored => "hero",
            Ask::Help => "help",
        };
        self.w.events.push(super::Event::Ask { unit: self.id, event });
    }
    fn home(&self) -> Option<EntityId> {
        self.ent()?.home.map(eid)
    }
    fn is_dead(&self, e: EntityId) -> bool {
        self.w.ents.get(&uid(e)).is_none_or(|x| !x.alive)
    }
    fn home_override(&mut self) -> bool {
        // 0x4e6890 asks `Unit::FindHome` (0x7172c0) when the home is gone.
        self.w.find_home(self.id)
    }
    fn sos_chance(&self) -> Option<f32> {
        None
    }
    fn in_building(&self) -> bool {
        self.ent().is_some_and(|e| e.inside.is_some())
    }
    fn fearless(&self) -> bool {
        false
    }
    fn is_safe(&self) -> bool {
        self.w.is_safe(self.id)
    }
    fn send_mode(&mut self, _tag: ModeTag) {}
    fn notify_owner(&mut self, id: u32) {
        match id {
            notify::DISABLE => {
                if let Some(u) = self.unit_mut() {
                    u.disabled = true;
                }
            }
            notify::DEATH | notify::DEATH2 => self.w.kill(self.id, None),
            _ => {}
        }
    }
    fn mover_reset(&mut self) {
        if let Some(u) = self.unit_mut() {
            u.motion.cur = None;
        }
    }
    fn mover_mode(&mut self, _arg: bool) {}
    fn quant_enabled(&mut self, _on: bool) {}
    fn can_attack(&mut self, e: EntityId) -> bool {
        let Some(me) = self.ent() else { return false };
        self.w.ents.get(&uid(e)).is_some_and(|t| t.alive && t.visible() && at_war(self.w, me.kingdom, t.kingdom))
    }
    fn task_label_changed(&mut self) {}
    fn adopt_home(&mut self, target: EntityId) {
        let id = self.id;
        if let Some(e) = self.w.ents.get_mut(&id) {
            e.home = Some(uid(target));
        }
    }
    fn claim_repair(&mut self, _target: EntityId) {}
    fn tower_active(&self) -> bool {
        true
    }
    fn tower_sensor_setup(&mut self) {}
}

impl PartyPort for UnitEnv<'_> {
    /// 0x4b4280: relay a reaction to the other members (`heroes`).
    fn broadcast_react(&mut self, _party: i32, a: bool, e: EntityId) {
        self.w.heroes.relays.push((self.id, a, uid(e)));
    }
    /// Notify 0x32: out of the party (0x4f2f20), id and rank −1.
    fn leave(&mut self, _party: i32) {
        self.w.party_member_gone(self.id);
        if let Some(b) = self.unit_mut().and_then(|u| u.behaviour.as_mut()) {
            b.class.set_party(-1, -1);
        }
    }
    fn rejoin(&mut self, _party: i32) {}
    /// Death (0x4d / 0x50) is handled by `World::kill`.
    fn disabled(&mut self, _party: i32) {}
    /// Notify 0x4e is handled by `World::resurrect`.
    fn revived(&mut self, _party: i32) {}
}

/// End the unit's task (its behaviour picks the next one).
pub(super) fn end_task(w: &mut World, id: Id) {
    let mut env = UnitEnv { w, id };
    if let Some(old) = env.unit_mut().and_then(|u| u.task.take()) {
        env.halt(old);
    }
    if let Some(u) = env.unit_mut() {
        u.pending = None;
    }
}

/// GuardPoint state lives with the unit (the game keeps it on the post).
pub fn guard_point() -> GuardPoint {
    GuardPoint::default()
}

/// Where a peasant stands to build: the side of the building facing it,
/// just outside the footprint.
fn site_point(b: &super::Ent, from: V2) -> V2 {
    let d = V2::new(from.x - b.pos.x, from.y - b.pos.y);
    let l = (d.x * d.x + d.y * d.y).sqrt();
    let dir = if l > 1e-3 { V2::new(d.x / l, d.y / l) } else { b.fwd };
    let r = b.def.radius.max(2.0) + 1.5;
    V2::new(b.pos.x + dir.x * r, b.pos.y + dir.y * r)
}

/// Close enough to the building to work on it.
fn near_site(w: &World, id: Id, b: Id) -> bool {
    let (Some(e), Some(b)) = (w.ents.get(&id), w.ents.get(&b)) else { return false };
    dist(e.pos, b.pos) < b.def.radius.max(2.0) + 4.0
}

/// Put `t` in place of the unit's current task (ExecuteOrder 0x4b4e40).
pub fn replace_task(w: &mut World, id: Id, t: Task) {
    let mut env = UnitEnv { w, id };
    if let Some(old) = env.unit_mut().and_then(|u| u.task.take()) {
        env.halt(old);
    }
    if let Some(u) = env.unit_mut() {
        u.pending = None;
        u.task = Some(t);
    }
}
