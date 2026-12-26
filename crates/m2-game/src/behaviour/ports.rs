//! Traits through which the behaviour code calls code it does not own:
//! the task framework (`crate::tasks`), the owner's other extenders and the
//! world (engine), the party code, and the targets queries. Each method
//! names the exe call it stands for.

use super::ids::{Ask, ElixirType, EntityId, ModeTag, Strategy, TaskKind, TaskStatus};

/// Parameters a behaviour passes when it starts or evaluates a task.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum TaskParams {
    /// No params (a null params pointer, or `vt+0x24(0, 0)`).
    None,
    /// The candidate ChooseBest picked (0x427c40), passed back to Init.
    Chosen,
    /// `AttackEntityStaticParams` from 0x4282d0(a, b, reason).
    Attack {
        /// First flag, +5: an unlimited pursuit (1 for the crazy hero, the
        /// order executor 0x4b4e40 and AttackQuest) [O: 0x4282d0, 0x50c790].
        a: bool,
        /// Second flag, +4: the crazy attack's ally and fellow lists
        /// (0x50ceb0) [O].
        b: bool,
        /// Third argument: the reaction reason `b` of 0x4b5b90 (1 hit/help, 3 building SOS), 0 otherwise.
        reason: u32,
    },
    /// A reaction attack (0x4e5ee0 and the other class React slots):
    /// `Attack { a: 0, b: 0, reason }`, dynamic weight 100.0 (0x4b91c0) and the target.
    ReactAttack {
        /// Reason as in `Attack`.
        reason: u32,
        /// The entity to attack.
        target: EntityId,
    },
    /// `BuffEntityStaticParams` from 0x428520(0).
    Buff,
    /// `GoSafetyBuildingStaticParams` (vt 0x88cefc) bytes +4 and +5; +4 is
    /// 1 when the unit has no usable home.
    GoSafety {
        /// Byte +4.
        homeless: bool,
        /// Byte +5.
        b5: bool,
    },
    /// `PayDutyStaticParams`: byte flag and the class tags of the buildings to pay at.
    PayDuty {
        /// Byte flag (1 for caravans, 0 for taxers).
        flag: bool,
        /// Class tags (`castle`, `tower_guard`, `market`).
        #[serde(with = "crate::serde_util::static_strs")]
        tags: Vec<&'static str>,
    },
    /// `WaitingTask` seconds (0x429dd0).
    Waiting {
        /// Seconds to wait.
        secs: f32,
    },
    /// `RandomWalkTask` bounds (0x5071a0(&min, &max)).
    RandomWalk {
        /// First argument.
        min: f32,
        /// Second argument.
        max: f32,
    },
    /// `RepairBuildingStaticParams {0}` (the peasant's break condition).
    Repair,
}

/// A condition object a `GoSafetyBuildingTask` polls (dynamic params).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    /// Peasant exit condition (vt 0x890920 → 0x4e4cf0).
    PeasantExit,
    /// Peasant break condition (vt 0x890928 → 0x4e4dd0).
    PeasantBreak,
    /// Taxer exit condition (vt 0x89074c → 0x4e39f0).
    TaxerExit,
}

/// `GoSafetyBuildingDynamicParams` (vt 0x890744): exit and break conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicParams {
    /// +4 exit condition.
    pub exit: Option<Condition>,
    /// +8 break condition.
    pub brk: Option<Condition>,
}

/// The task framework (TaskManager at Behaviour +0x18, current task at +0x1c).
pub trait TaskPort {
    /// 0x4b6100: the TaskManager has a task group for this strategy.
    fn has_group(&self, s: Strategy) -> bool;
    /// The current task, by its name (vt+0x10).
    fn current(&self) -> Option<TaskKind>;
    /// vt+0x30 of the current task: may it be interrupted now [I].
    fn can_stop(&mut self) -> bool;
    /// vt+0x2c of the current task: run it one step, return its status.
    fn process(&mut self) -> TaskStatus;
    /// vt+0x38 of the current task: it ended successfully.
    fn succeeded(&mut self) -> bool;
    /// vt+0x3c of the current task: it takes over a reaction to `e`.
    fn handles_react(&mut self, e: Option<EntityId>) -> bool;
    /// vt+0x1c of the current task: panel label ("" without a task).
    fn label(&self) -> String;
    /// Stop and drop the current task (0x427bf0 on +0x18, also 0x4b3030).
    fn stop(&mut self);
    /// 0x4b3f90(1, name) + TryStart 0x4272f0: evaluate and init; true when it can run.
    fn try_start(&mut self, kind: TaskKind, params: &TaskParams) -> bool;
    /// vt+0x24 Init without evaluation.
    fn init(&mut self, kind: TaskKind, params: &TaskParams);
    /// 0x4b3490 SetCurrentTask.
    fn set_current(&mut self, kind: TaskKind);
    /// vt+0x28 on a group-1 task.
    fn set_dynamic(&mut self, kind: TaskKind, params: DynamicParams);
    /// ChooseBest 0x427c40 over these tasks (the hero list at +0x238).
    fn choose_best(&mut self, list: &[TaskKind]) -> Option<TaskKind>;
    /// Evaluate 0x4271a0 (task found through 0x4b34f0): `Some(target)` when
    /// a candidate exists (`target` is candidate +0x24), `None` otherwise.
    fn evaluate(&mut self, kind: TaskKind, params: &TaskParams) -> Option<Option<EntityId>>;
    /// Execute the pending golem order (Behaviour +0x28) via 0x4b4e40 and delete it.
    fn execute_order(&mut self);
}

/// The owner entity, its extenders and the world (engine side).
pub trait UnitPort {
    /// Death extender alive flag (0x461850).
    fn alive(&self) -> bool;
    /// `eScene::the +0x504`: the scene runs the game (not an editor or menu).
    fn game_mode(&self) -> bool;
    /// Lock release test (0x44a180(owner) non-null with +0x18 == 0) [U meaning].
    fn lock_ready(&self) -> bool;
    /// Unit 0x716950, called when the lock's bit 0 clears and the owner has
    /// a Unit extender (0x415590); an owner without one does nothing here.
    fn unlocked(&mut self);
    /// Class tag "hero" (0x572060).
    fn is_hero(&self) -> bool;
    /// Class tag "healer" (0x572580).
    fn is_healer(&self) -> bool;
    /// Health extender (current +0x1c, maximum +0x24).
    fn health(&self) -> (f32, f32);
    /// Mana extender (current +0x1c, maximum +0x24).
    fn mana(&self) -> (f32, f32);
    /// An inventory item casts to `HealthPotion`.
    fn has_health_potion(&self) -> bool;
    /// Drink the first inventory `Elixir` that is usable (0x64dcc0: its
    /// effect is not active) and whose type (+0x118) is in `types` (vt+0x28).
    fn use_elixir(&mut self, types: &[ElixirType]) -> bool;
    /// Drink the first `HealthPotion` (true) or `ManaPotion` (false) (vt+0x28).
    fn drink_potion(&mut self, health: bool) -> bool;
    /// Voice request 0x680820 (unsynced RNG only).
    fn ask(&mut self, ask: Ask);
    /// Unit +0x58 home building, if any.
    fn home(&self) -> Option<EntityId>;
    /// 0x47f8b0: the entity has a Death extender whose alive flag is clear.
    fn is_dead(&self, e: EntityId) -> bool;
    /// `Unit::FindHome` (0x7172c0): looks for a new home among the
    /// fatherland's buildings and takes it; true when one was found [O].
    fn home_override(&mut self) -> bool;
    /// Unit +0x24 (`sos` in the def): chance to answer another building's
    /// SOS; `None` when the owner has no Unit extender.
    fn sos_chance(&self) -> Option<f32>;
    /// Unit +0x20 `in_building`.
    fn in_building(&self) -> bool;
    /// RPGModule +0x1a0 > 0 (0x66c0e0): the unit cannot enter safety mode [I: a fearless effect].
    fn fearless(&self) -> bool;
    /// SafetyReflex 0x4ee060 (targets): see `modifiers::ReflexQuery::is_safe`.
    fn is_safe(&self) -> bool;
    /// Notify 0x39 to the owner with a mode tag.
    fn send_mode(&mut self, tag: ModeTag);
    /// Notify `id` to the owner (0x4f disable, 0x4d death, 0x36 attack end).
    fn notify_owner(&mut self, id: u32);
    /// Mover vt+0x64 [U].
    fn mover_reset(&mut self);
    /// Mover vt+0x68(arg) [U: run/walk mode].
    fn mover_mode(&mut self, arg: bool);
    /// Enable or disable this extender's quant notifies (NotifyEnable(NC_Quant)).
    fn quant_enabled(&mut self, on: bool);
    /// Attack check 0x4f77b0/0x4f7a40(owner)/0x4f8900(0, e) (targets).
    fn can_attack(&mut self, e: EntityId) -> bool;
    /// Event 0x6ad13a with the owner (task label changed).
    fn task_label_changed(&mut self);
    /// Peasant exit/break: 0x4e50f0(target) + 0x56be80(owner) [I: take the target building as home].
    fn adopt_home(&mut self, target: EntityId);
    /// Peasant exit: 0x543c40(target) [I: claim the repair].
    fn claim_repair(&mut self, target: EntityId);
    /// GuardTower: the Death-index extender's +0x18 is set and 0x544290(Building) is false [I: an active, finished tower].
    fn tower_active(&self) -> bool;
    /// GuardTower spawn hook 0x4e7c80: Sensor +0xa8 = RPG(+0x100) +0x58 [I: sensor radius from attack range].
    fn tower_sensor_setup(&mut self);
}

/// Party code (`Game::Party`, 0x4f2xxx; owned by the targets/quests side).
pub trait PartyPort {
    /// 0x4b4280: tell the other members (not self, not id -1) to react to
    /// `e`: notify 0x5c when `a` is false, 0x5b when true.
    fn broadcast_react(&mut self, party: i32, a: bool, e: EntityId);
    /// 0x4f2f20: leave the party.
    fn leave(&mut self, party: i32);
    /// 0x4b38b0 tail: re-register with the party after enabling.
    fn rejoin(&mut self, party: i32);
    /// 0x4f2270 from 0x4b3620: disabled member.
    fn disabled(&mut self, party: i32);
    /// Notify 0x4e handler: re-add after revive, else 0x4b3af0.
    fn revived(&mut self, party: i32);
}

/// Everything a behaviour call needs from outside.
pub trait Env: TaskPort + UnitPort + PartyPort {}
impl<T: TaskPort + UnitPort + PartyPort> Env for T {}
