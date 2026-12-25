//! Spawning: spawn programs (`Game::SpawnProgram`, DB `Game::GlobalSpawnProgramsDB`),
//! their executors (lair = units, city = buildings), `Game::SpawnerExtender`,
//! the building place finder (`Game::BuildingSpawnPlaceFinder`) and the data of
//! the `entityspawner` and `smart_spawn` extenders. Traced from Majesty2.exe;
//! docs/gameplay.md, section 6, lists the addresses.

pub mod data;
pub mod effects;
pub mod exec;
pub mod finder;
pub mod prereq;
#[cfg(test)]
mod install;

use data::{AiTask, Relation};
use prereq::BuildingWorth;

/// Engine entity handle; the engine maps it to its own entities.
pub type EntityId = u32;
/// Kingdom of an entity: the kingdom of its `KingdomDescriptor` (0x40fdf0, +4).
pub type KingdomId = u32;
/// Handle of a placement probe entity made by 0x545010.
pub type ProbeId = u32;

/// Where a unit program puts its unit (`SpawnerTypeUnit` vt[2] 0x681220 takes a point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpawnAt {
    /// The owner's `door_p` bone (vt[3] 0x680ff0); without it the game logs an error and uses an unset point.
    Door,
    /// A given point: the owner's position for the on-death spawn (0x680ed0).
    Pos([f32; 3]),
}

/// One unit spawn (0x681220). The engine resolves the kingdom from `relation`
/// (0x49dac0 -> 0x49d8a0; no match -> no spawn), spawns `raw` with manager 0,
/// sets nationality (0x65c980), name (0x49e200), tag (0x49d5a0), level
/// (0x56ab00, only with the extender at index 0x46e960) and gives the entity to
/// the AI task (0x681100 -> task vt[4]).
#[derive(Debug, Clone, PartialEq)]
pub struct UnitSpawn<'a> {
    /// Spawner entity.
    pub owner: EntityId,
    /// Unit raw (`raw`).
    pub raw: &'a str,
    /// `name` field.
    pub name: &'a str,
    /// `tag` field.
    pub tag: &'a str,
    /// `Nationality` relation; `None` never resolves a kingdom.
    pub relation: Option<Relation>,
    /// `level` field.
    pub level: i64,
    /// `AI task` block.
    pub ai_task: &'a AiTask,
    /// Spawn point.
    pub at: SpawnAt,
}

/// One building spawn (0x49e3c0, after its synced draw): kingdom from `relation`
/// (no match -> no spawn), eSpawn(raw) at `pos` facing `dir` with manager 0,
/// nationality set, and with Health + Building: Health set to max (0x56d260)
/// between two calls of Building 0x549820.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingSpawn<'a> {
    /// Spawner entity (base of `relation`).
    pub owner: EntityId,
    /// Building raw.
    pub raw: &'a str,
    /// `Nationality` relation.
    pub relation: Option<Relation>,
    /// Point delivered by the place finder.
    pub pos: [f32; 3],
    /// Owner direction turned by the random `Rand turn` angle.
    pub dir: [f32; 3],
}

/// Engine services the place finder needs.
pub trait PlaceWorld {
    /// `xScene::ClipperCommon()` map rectangle `[x0, y0, x1, y1]`.
    fn clipper(&self) -> [f32; 4];
    /// 0x545010(raw): make a placement probe of the building; `None` if that fails.
    fn probe_create(&mut self, raw: &str) -> Option<ProbeId>;
    /// Turn the probe's own direction by `ang` radians with `finder::rotate_dir` (0x6859b0).
    fn probe_turn(&mut self, probe: ProbeId, ang: f32);
    /// 0x543850(probe, 0); called when m2ShowDebugBSPF is off.
    fn probe_hide(&mut self, probe: ProbeId);
    /// SetPlacement(probe, pos) then 0x5420a0(probe, kingdom, 1): may the building stand here.
    fn probe_fits(&mut self, probe: ProbeId, pos: [f32; 3], kingdom: KingdomId) -> bool;
    /// The AllowedZone condition of 0x5420a0 (0x4c9ea0): the probe's build
    /// area (BuildAreaStorage 0x541ed0: an OBB at the probe's position,
    /// along its direction, with the def's build_area half sizes) must not
    /// meet any zone of the prohibited-buildings registry (0xacad80, the
    /// map's `prohibited_buildings_zones` polygons). `turn` is the probe's
    /// turn from +x (radians). A world without those zones allows all.
    fn probe_allowed(&mut self, _raw: &str, _pos: [f32; 3], _turn: f32) -> bool {
        true
    }
    /// 0x542ad0: delete the probe.
    fn probe_destroy(&mut self, probe: ProbeId);
    /// 0x5387c0: observed buildings (any kingdom) whose footprint OBB (0x5390b0) meets the disc.
    fn buildings_touching(&self, xy: [f32; 2], r: f32) -> u32;
    /// 0x53cdd0: Sewers entities (list 0xacae30) with |pos - (x, y, 0)| < r.
    fn sewers_within(&self, xy: [f32; 2], r: f32) -> u32;
    /// `xScene::LandAltitude`.
    fn land_altitude(&self, xy: [f32; 2]) -> f32;
}

/// Engine services the spawn runtime needs (buildings, economy, behaviour).
pub trait SpawnWorld: PlaceWorld {
    /// The entity still exists (soft links and EntitySmartVector entries null out on delete).
    fn exists(&self, e: EntityId) -> bool;
    /// 0x43b6e0: alive; entities without a Death extender count as alive [I].
    fn alive(&self, e: EntityId) -> bool;
    /// The entity has a Death extender (index 0x43a5d0).
    fn has_death(&self, e: EntityId) -> bool;
    /// UnitDeath state (0x43b510, +0x1c); `None` without that extender.
    fn death_state(&self, e: EntityId) -> Option<u32>;
    /// 0x40fdf0: kingdom of the entity's nationality.
    fn kingdom(&self, e: EntityId) -> KingdomId;
    /// Entity position (+0x54).
    fn position(&self, e: EntityId) -> [f32; 3];
    /// Entity direction (+0x30).
    fn direction(&self, e: EntityId) -> [f32; 3];
    /// BuildingObserver (0xacad98) entities in registration order that have a
    /// Building extender and a nationality with has_fatherland and kingdom `k`.
    fn city_buildings(&self, k: KingdomId) -> Vec<BuildingWorth>;
    /// GraveManager (0xacc658) 0x5a48b0: heroes of `k` lying in the grave (0 if no entry).
    fn dead_heroes(&self, k: KingdomId) -> u32;
    /// Upgrades+0x208 + 1, `None` without an Upgrades extender (0x687570).
    fn building_level(&self, e: EntityId) -> Option<i64>;
    /// 0x68a740 gate: the Building list at +0xa8 is not empty (size +0xb0) and
    /// the upgrade level (0x543a40) is <= 0 (the list: the building's
    /// current-level `BuildingPiece`s whose `built` flag +0x3b is clear,
    /// 0x546400 [O]).
    fn spawner_blocked(&self, e: EntityId) -> bool;
    /// BuildingObserver entity list, registration order (retry pick, 0x68feca).
    fn observed_buildings(&self) -> Vec<EntityId>;
    /// See [`UnitSpawn`].
    fn spawn_unit(&mut self, req: &UnitSpawn<'_>) -> Option<EntityId>;
    /// 0x687dd0 economy step: if the unit has Unit+0x48, set its flag (0x4b0fe0(0,1))
    /// and raise gold slot 0 to `gold` when lower (0x4b1120, vt+0xc).
    fn raise_unit_gold(&mut self, unit: EntityId, gold: f32);
    /// 0x716fc0(unit, owner) when the owner has Building or the extender at
    /// index 0x413b10 and the unit has Unit: owner building + guild member.
    fn join_guild(&mut self, unit: EntityId, owner: EntityId);
    /// See [`BuildingSpawn`].
    fn spawn_building(&mut self, req: &BuildingSpawn<'_>) -> Option<EntityId>;
    /// 0x687b50 economy step: get or create the "treasures" extender and set `gold`
    /// (0x4b1db0, 0x4b1000).
    fn set_building_gold(&mut self, building: EntityId, gold: f32);
}
