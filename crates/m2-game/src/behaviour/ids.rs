//! Ids the behaviour code shares with the rest of the game: entities,
//! strategies, motives, task names, notify ids and elixir types.

/// An entity, by its `eObjectId<u16>` (0xffff means none in the exe).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u16);

/// Behaviour strategy, `+0x60` (requested) and `+0x64` (current). Name
/// table 0x9b0ab0; name to id 0x41ea90 (an unknown name gives `None`);
/// id to name 0x41ea70.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Strategy {
    /// "golem" (id 0): the player's direct orders, task group 0.
    Golem,
    /// "everyday" (id 1): motivation-driven work and relaxation, task group 1.
    Everyday,
    /// id 2: no strategy (initial value of both fields, ctor 0x4b4c10).
    None,
}

impl Strategy {
    /// Numeric id as stored in the extender.
    pub fn id(self) -> i32 {
        match self {
            Strategy::Golem => 0,
            Strategy::Everyday => 1,
            Strategy::None => 2,
        }
    }
    /// From a stored id; anything but 0 or 1 is `None`.
    pub fn from_id(id: i32) -> Self {
        match id {
            0 => Strategy::Golem,
            1 => Strategy::Everyday,
            _ => Strategy::None,
        }
    }
    /// Name as saved (`new_strategy`, `current_strategy`).
    pub fn name(self) -> Option<&'static str> {
        match self {
            Strategy::Golem => Some("golem"),
            Strategy::Everyday => Some("everyday"),
            Strategy::None => None,
        }
    }
    /// 0x41ea90: exact, case-sensitive match; unknown names give `None`.
    pub fn from_name(s: &str) -> Self {
        match s {
            "golem" => Strategy::Golem,
            "everyday" => Strategy::Everyday,
            _ => Strategy::None,
        }
    }
}

/// Motive of the `Motivator` (`+0x18` current). Name table 0x9b0cd0, name
/// to id 0x423260 (a std::map; an unknown name reads the map's end node,
/// an undefined index). "safety" appears in designer data and is skipped
/// by the readers that check for it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motive {
    /// "work" (id 0).
    Work,
    /// "relaxation" (id 1).
    Relaxation,
}

impl Motive {
    /// Index into the Motivator arrays.
    pub fn index(self) -> usize {
        match self {
            Motive::Work => 0,
            Motive::Relaxation => 1,
        }
    }
    /// The other motive (0x4f1220 switches to `1 - i`).
    pub fn other(self) -> Self {
        match self {
            Motive::Work => Motive::Relaxation,
            Motive::Relaxation => Motive::Work,
        }
    }
    /// From an index; anything else is `None`.
    pub fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Motive::Work),
            1 => Some(Motive::Relaxation),
            _ => None,
        }
    }
    /// Name in defs and saves.
    pub fn name(self) -> &'static str {
        match self {
            Motive::Work => "work",
            Motive::Relaxation => "relaxation",
        }
    }
    /// 0x423260 for the two known names; `None` for anything else.
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "work" => Some(Motive::Work),
            "relaxation" => Some(Motive::Relaxation),
            _ => None,
        }
    }
}

/// The tasks the behaviours look up by name (`0x4b3f90(group, &name)`),
/// with the exe's name literal. The task code itself is in `crate::tasks`;
/// names are compared by pointer in the exe, by value here.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum TaskKind {
    WaypointBold,
    WaypointTimid,
    AttackEntity,
    AttackEntityInZone,
    GoHome,
    ProtectEntity,
    GoSafetyBuilding,
    GoSafetyBuildingFear,
    AttackQuest,
    ProtectQuest,
    ExploreQuest,
    Theft,
    Casting,
    BuffEntity,
    HealEntity,
    SearchAdventure,
    RandomWalk,
    CollectLoot,
    PayDuty,
    Purchase,
    UndergoTreatment,
    Hunting,
    Sleep,
    Patrol,
    CollectDuty,
    Waiting,
    RepairBuilding,
    StationaryAttack,
}

impl TaskKind {
    /// Every kind, in declaration order.
    pub const ALL: [TaskKind; 28] = [
        TaskKind::WaypointBold,
        TaskKind::WaypointTimid,
        TaskKind::AttackEntity,
        TaskKind::AttackEntityInZone,
        TaskKind::GoHome,
        TaskKind::ProtectEntity,
        TaskKind::GoSafetyBuilding,
        TaskKind::GoSafetyBuildingFear,
        TaskKind::AttackQuest,
        TaskKind::ProtectQuest,
        TaskKind::ExploreQuest,
        TaskKind::Theft,
        TaskKind::Casting,
        TaskKind::BuffEntity,
        TaskKind::HealEntity,
        TaskKind::SearchAdventure,
        TaskKind::RandomWalk,
        TaskKind::CollectLoot,
        TaskKind::PayDuty,
        TaskKind::Purchase,
        TaskKind::UndergoTreatment,
        TaskKind::Hunting,
        TaskKind::Sleep,
        TaskKind::Patrol,
        TaskKind::CollectDuty,
        TaskKind::Waiting,
        TaskKind::RepairBuilding,
        TaskKind::StationaryAttack,
    ];

    /// The task's name literal in the exe (vt+0x10).
    pub fn name(self) -> &'static str {
        match self {
            TaskKind::WaypointBold => "WaypointBoldTask",
            TaskKind::WaypointTimid => "WaypointTimidTask",
            TaskKind::AttackEntity => "AttackEntityTask",
            TaskKind::AttackEntityInZone => "AttackEntityInZoneTask",
            TaskKind::GoHome => "GoHomeTask",
            TaskKind::ProtectEntity => "ProtectEntityTask",
            TaskKind::GoSafetyBuilding => "GoSafetyBuildingTask",
            TaskKind::GoSafetyBuildingFear => "GoSafetyBuildingFearTask",
            TaskKind::AttackQuest => "AttackQuest",
            TaskKind::ProtectQuest => "ProtectQuest",
            TaskKind::ExploreQuest => "ExploreQuest",
            TaskKind::Theft => "TheftTask",
            TaskKind::Casting => "CastingTask",
            TaskKind::BuffEntity => "BuffEntityTask",
            TaskKind::HealEntity => "HealEntityTask",
            TaskKind::SearchAdventure => "SearchAdventureTask",
            TaskKind::RandomWalk => "RandomWalkTask",
            TaskKind::CollectLoot => "CollectLootTask",
            TaskKind::PayDuty => "PayDutyTask",
            TaskKind::Purchase => "PurchaseTask",
            TaskKind::UndergoTreatment => "UndergoTreatmentTask",
            TaskKind::Hunting => "HuntingTask",
            TaskKind::Sleep => "SleepTask",
            TaskKind::Patrol => "PatrolTask",
            TaskKind::CollectDuty => "CollectDutyTask",
            TaskKind::Waiting => "WaitingTask",
            TaskKind::RepairBuilding => "RepairBuildingTask",
            TaskKind::StationaryAttack => "StationaryAttackTask",
        }
    }

    /// By name literal.
    pub fn from_name(s: &str) -> Option<Self> {
        TaskKind::ALL.iter().copied().find(|k| k.name() == s)
    }
}

/// Status returned by a task's Process (vt+0x2c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    /// 0.
    Idle,
    /// 1: still running; the everyday update leaves it alone.
    Working,
    /// 2.
    Done,
    /// 3.
    Failed,
}

/// Notify ids the behaviour handles (`eNotify` low bits; OnNotify 0x4b6980,
/// jump table 0x4b7924/0x4b7964). Meanings marked [I] are inferred from
/// the handler body and the senders seen so far.
pub mod notify {
    /// Spawned / placed in the world [I] (NC_Spawn subscription); handler 0x4b6b56.
    pub const SPAWN: u32 = 7;
    /// NC_Quant: the per-quant update; handler 0x4b69e6.
    pub const QUANT: u32 = 9;
    /// Sets `is_force` when unlocked and alive [U meaning]; 0x4b7116.
    pub const FORCE: u32 = 0x30;
    /// Party disbanded / leave party [I]; 0x4b714a.
    pub const PARTY_LEAVE: u32 = 0x32;
    /// Sent by the behaviour itself when it changes mode (move/anim tag) [I].
    pub const MODE: u32 = 0x39;
    /// Call for help from an ally: react without broadcast flag [I]; 0x4b7083.
    pub const HELP: u32 = 0x45;
    /// Drink a magic-protection elixir (type 5) [I: magic threat]; 0x4b6ff2.
    pub const MAGIC_THREAT: u32 = 0x46;
    /// Hit by `attacker` with a damage share `pct` [O payload +8, +0xc]; 0x4b6b79.
    pub const HIT: u32 = 0x47;
    /// A building asks for help against `enemy` (SOS) [O payload +8 building, +0xc enemy]; 0x4b6d47.
    pub const BUILDING_SOS: u32 = 0x48;
    /// React to an entity in the payload when non-null; 0x4b6fdb.
    pub const REACT: u32 = 0x4a;
    /// Class hook vt+0x54 (the caravan's arrival); 0x4b6b6b.
    pub const ARRIVED: u32 = 0x4b;
    /// Death (both 0x4d and 0x50 go to 0x4b740f).
    pub const DEATH: u32 = 0x4d;
    /// Resurrected / revived [I]; 0x4b7609.
    pub const REVIVE: u32 = 0x4e;
    /// Disable the behaviour (0x4b3620); 0x4b713e.
    pub const DISABLE: u32 = 0x4f;
    /// Death, second id.
    pub const DEATH2: u32 = 0x50;
    /// Party member reacts (broadcast of a reaction with `a != 0`); 0x4b70ca.
    pub const PARTY_REACT: u32 = 0x5b;
    /// Party member reacts (broadcast with `a == 0`; no lock/alive check); 0x4b70f1.
    pub const PARTY_REACT0: u32 = 0x5c;
    /// Sent once after creation: tag id + Task::Init + PostInit (vt+0x50).
    pub const INIT: u32 = 0x7fff_fff1;
    /// Sent once after creation: subscriptions.
    pub const SUBSCRIBE: u32 = 0x7fff_fff0;
    /// Every id 0x7ffffff0 subscribes to, in order (after NC_Dda, NC_Quant, NC_Spawn).
    pub const SUBSCRIBED: [u32; 22] = [
        0x4b, 0x47, 0x48, 0x49, 0x4a, 0x46, 0x45, 0x50, 0x4d, 0x4e, 0x37, 0x55, 0x57, 0x59, 0x56, 0x30, 0x5a, 0x5b,
        0x5c, 0x4f, 0x32, 0x5d,
    ];
}

/// Global events (eEvent ids) the behaviour code reacts to or sends.
pub mod event {
    /// Some entity's health changed (sent by Health::Set 0x56d260, data
    /// {entity, delta}). Heroes check their own health (0x56d110);
    /// `HealthReflex` checks the event's entity (0x4ef9e0).
    pub const HEALTH_CHANGED: u32 = 0x6ad122;
    /// Mana changed (0x5694d0/0x569580). Heroes check their own mana (0x569360).
    pub const MANA_CHANGED: u32 = 0x6ad121;
    /// The safety field was recomputed (0x501160, every m2SafetyField_UpdatePeriod);
    /// `SafetyReflex` re-evaluates (0x4ee120).
    pub const SAFETY_FIELD_UPDATED: u32 = 0x6ad096;
    /// Party event handled by every behaviour (0x4b3f60 → 0x4b3af0).
    pub const PARTY: u32 = 0x6ad146;
    /// The behaviour's task label changed (sent by 0x4b6780 with the owner).
    pub const TASK_LABEL_CHANGED: u32 = 0x6ad13a;
}

/// Elixir type (`Elixir +0x118`), name table 0x8ad800 {name, id} pairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum ElixirType {
    Wisdom = 0,
    Strength = 1,
    Accuracy = 2,
    MeleeProt = 3,
    RangeProt = 4,
    MagicProt = 5,
    Speed = 6,
    Antipoison = 7,
    Regeneration = 8,
}

/// Elixirs a hit hero with a known attacker drinks (0x4b6cf2: types 0, 1, 2).
pub const ELIXIRS_ON_HIT: [ElixirType; 3] = [ElixirType::Wisdom, ElixirType::Strength, ElixirType::Accuracy];
/// Elixirs the periodic check drinks while working (0x4b3fe0: types 3, 4, 5, 7).
pub const ELIXIRS_PERIODIC: [ElixirType; 4] =
    [ElixirType::MeleeProt, ElixirType::RangeProt, ElixirType::MagicProt, ElixirType::Antipoison];
/// Elixir drunk on notify 0x46 (type 5).
pub const ELIXIRS_MAGIC_THREAT: [ElixirType; 1] = [ElixirType::MagicProt];

/// Requests a unit voices through `Ask` (0x680820). The voice draws only
/// `xRnd::std` (the unsynced generator, 0x87d07c at 0x680466) and only for
/// the local player's units near the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// ask object 0xad0a38 ("hero"): a bored hero on SearchAdventureTask.
    Bored,
    /// ask object 0xad0a4c ("help"): a hurt hero without a health potion.
    Help,
}

/// Tag sent with notify 0x39 when the behaviour changes mode [I: selects the
/// movement/animation set].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeTag {
    /// tag 0xa0f6d4 (0x4b30b0): back to everyday (leave safety, new motive task).
    Everyday,
    /// tag 0xa0f6cc (0x4b6290): fear (enter safety mode).
    Fear,
    /// tag 0xa0f6d0 (0x4b3d00): attack mode.
    Attack,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for k in TaskKind::ALL {
            assert_eq!(TaskKind::from_name(k.name()), Some(k));
        }
        assert_eq!(Strategy::from_name("everyday"), Strategy::Everyday);
        assert_eq!(Strategy::from_name("Everyday"), Strategy::None);
        assert_eq!(Motive::from_name("safety"), None);
        assert_eq!(Motive::Work.other(), Motive::Relaxation);
        assert_eq!(Strategy::from_id(Strategy::Golem.id()), Strategy::Golem);
    }
}
