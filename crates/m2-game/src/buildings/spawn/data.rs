//! Spawn program data and loaders: `Game::SpawnProgramData` (vt 0x8b2c5c,
//! ctor 0x6879f0, DDA 0x687e50), the two spawn types, the global program file
//! and the `.def` nodes of the three spawning extenders.

use super::super::sdl;
use super::prereq::Prereqs;
use m2_sdl::Node;

/// File of `GlobalSpawnProgramsDB` (string 0x48bba8, loader 0x4a0420).
pub const SETTINGS_PATH: &str = "gamedata/spawn/global_spawn_settings.set";

/// Loader errors.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    /// The VFS could not read a file.
    #[error("vfs: {0}")]
    Vfs(String),
    /// A file is not valid SDL.
    #[error("sdl: {0}")]
    Sdl(String),
    /// `m2_def::load_all` failed.
    #[error("def: {0}")]
    Def(String),
}

/// `spawn type` (enum table 0x8b2c38; default 0 from ctor 0x6879f0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnKind {
    /// "units" = 0: `SpawnerTypeUnit` (program +0x38), lair executor.
    Units,
    /// "buildings" = 1: `SpawnerTypeCityBuilding` (program +0x3c), city executor.
    Buildings,
}

impl SpawnKind {
    /// Name lookup in table 0x8b2c38 (case folded [I]).
    pub fn from_name(s: &str) -> Option<SpawnKind> {
        if s.eq_ignore_ascii_case("units") {
            Some(SpawnKind::Units)
        } else if s.eq_ignore_ascii_case("buildings") {
            Some(SpawnKind::Buildings)
        } else {
            None
        }
    }
}

/// `Nationality` relation (WarRelation table 0x898ae0).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// 0.
    Neutral,
    /// 1.
    Enemy,
    /// 2.
    Ally,
    /// 3: the owner's own kingdom (the default of both types).
    Same,
}

impl Relation {
    /// Name lookup (0x49dc70); `None` is the game's -1, which matches no kingdom.
    pub fn from_name(s: &str) -> Option<Relation> {
        match s.to_ascii_lowercase().as_str() {
            "neutral" => Some(Relation::Neutral),
            "enemy" => Some(Relation::Enemy),
            "ally" => Some(Relation::Ally),
            "same" => Some(Relation::Same),
            _ => None,
        }
    }
}

/// `AI task` block of a unit program (task registry 0x6817c0); behaviour applies it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct AiTask {
    /// `task` name (none, waypoints, go_safety_building, protect, attack_in_zone ...); default "none" [I].
    pub task: String,
    /// `type` (e.g. a waypoint behaviour kind).
    pub kind: Option<String>,
    /// `waypoint`.
    pub waypoint: Option<String>,
    /// `target_tag`.
    pub target_tag: Option<String>,
    /// `target_zone`.
    pub target_zone: Option<String>,
    /// `protect_radius`.
    pub protect_radius: Option<f32>,
}

impl Default for AiTask {
    fn default() -> AiTask {
        AiTask { task: "none".to_string(), kind: None, waypoint: None, target_tag: None, target_zone: None, protect_radius: None }
    }
}

impl AiTask {
    fn parse(n: &Node) -> AiTask {
        AiTask {
            task: sdl::str_of(n, "task").unwrap_or_else(|| "none".to_string()),
            kind: sdl::str_of(n, "type"),
            waypoint: sdl::str_of(n, "waypoint"),
            target_tag: sdl::str_of(n, "target_tag"),
            target_zone: sdl::str_of(n, "target_zone"),
            protect_radius: sdl::f32_of(n, "protect_radius"),
        }
    }
}

/// `Game::SpawnerTypeUnit` (vt 0x8b253c, ctor 0x681160, DDA 0x681410).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct UnitType {
    /// `raw` (+0x04).
    pub raw: String,
    /// `name` (+0x20).
    pub name: String,
    /// `tag` (+0x3c).
    pub tag: String,
    /// `Nationality` (+0x58, default Same).
    pub relation: Option<Relation>,
    /// `level` (+0x5c, default 0).
    pub level: i64,
    /// `AI task` (+0x60 / +0xc4).
    pub ai_task: AiTask,
    /// `postspawn` (+0xc0, default true); `postspawn_i` overrides it (= value != 0),
    /// read only in DDA context modes '0'/'@' [U: mode of the DB load].
    pub postspawn: bool,
    /// Prerequisites (+0x88).
    pub prereqs: Prereqs,
}

impl UnitType {
    fn parse(n: &Node) -> UnitType {
        UnitType {
            raw: sdl::str_of(n, "raw").unwrap_or_default(),
            name: sdl::str_of(n, "name").unwrap_or_default(),
            tag: sdl::str_of(n, "tag").unwrap_or_default(),
            relation: sdl::str_of(n, "Nationality").map_or(Some(Relation::Same), |s| Relation::from_name(&s)),
            level: sdl::i64_of(n, "level").unwrap_or(0),
            ai_task: sdl::child(n, "AI task").map(AiTask::parse).unwrap_or_default(),
            postspawn: sdl::i64_of(n, "postspawn_i").map_or(true, |v| v != 0),
            prereqs: Prereqs::parse(n),
        }
    }
}

/// `Game::SpawnerTypeCityBuilding` (vt 0x88b938, ctor 0x49e660, DDA 0x49e6d0).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct BuildingType {
    /// `raw` (+0x04).
    pub raw: String,
    /// `tag` (+0x20; not applied by SpawnAt 0x49e3c0 [U]).
    pub tag: String,
    /// `Nationality` (+0x3c, default Same).
    pub relation: Option<Relation>,
    /// `Rand turn` degrees (+0x40, default 0).
    pub rand_turn: f32,
    /// `Remoutness` (+0x44, default 8.0): free radius around a candidate spot.
    pub remoutness: f32,
    /// Prerequisites (+0x48).
    pub prereqs: Prereqs,
}

impl BuildingType {
    fn parse(n: &Node) -> BuildingType {
        BuildingType {
            raw: sdl::str_of(n, "raw").unwrap_or_default(),
            tag: sdl::str_of(n, "tag").unwrap_or_default(),
            relation: sdl::str_of(n, "Nationality").map_or(Some(Relation::Same), |s| Relation::from_name(&s)),
            rand_turn: sdl::f32_of(n, "Rand turn").unwrap_or(0.0),
            remoutness: sdl::f32_of(n, "Remoutness").unwrap_or(8.0),
            prereqs: Prereqs::parse(n),
        }
    }
}

/// The type object selected by `spawn type` (only that one reads the node).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum SpawnType {
    /// Units.
    Unit(UnitType),
    /// Buildings.
    Building(BuildingType),
}

/// One spawn program (`Game::SpawnProgram` vt 0x88ba18 = data + name tag +0x50).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct SpawnProgram {
    /// Program name (node head).
    pub name: String,
    /// `First wave` (+0x04, default false): fire on the first lair tick.
    pub first_wave: bool,
    /// `gold` (+0x08, default 0).
    pub gold: f32,
    /// `count` "min max" (+0x0c string -> +0x28/+0x2c, default 0 0).
    pub count: (i32, i32),
    /// `spawn time` seconds (+0x30, default 1.0).
    pub spawn_time: f32,
    /// `max count` (+0x34, default 16), compared unsigned.
    pub max_count: i64,
    /// Selected type (+0x44 index into +0x38/+0x3c).
    pub ty: SpawnType,
}

impl SpawnProgram {
    /// Parse one program node as the DDA 0x687e50 does.
    pub fn parse(n: &Node) -> SpawnProgram {
        let kind = sdl::str_of(n, "spawn type").and_then(|s| SpawnKind::from_name(&s)).unwrap_or(SpawnKind::Units);
        SpawnProgram {
            name: n.name.clone(),
            first_wave: sdl::flag(n, "First wave"),
            gold: sdl::f32_of(n, "gold").unwrap_or(0.0),
            count: parse_count(&sdl::str_of(n, "count").unwrap_or_default()),
            spawn_time: sdl::f32_of(n, "spawn time").unwrap_or(1.0),
            max_count: sdl::i64_of(n, "max count").unwrap_or(16),
            ty: match kind {
                SpawnKind::Units => SpawnType::Unit(UnitType::parse(n)),
                SpawnKind::Buildings => SpawnType::Building(BuildingType::parse(n)),
            },
        }
    }

    /// The `spawn type` of the program.
    pub fn kind(&self) -> SpawnKind {
        match self.ty {
            SpawnType::Unit(_) => SpawnKind::Units,
            SpawnType::Building(_) => SpawnKind::Buildings,
        }
    }
}

/// `atoi`-style prefix integer used for the two halves of `count` [I].
pub fn atoi(s: &str) -> i32 {
    let b = s.trim_start().as_bytes();
    let (neg, mut i) = match b.first() {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add((b[i] - b'0') as i64);
        i += 1;
    }
    (if neg { -v } else { v }) as i32
}

/// `count` string -> (min, max) as 0x687e50 does: split at the first space, the
/// max half keeps the space; with no space max stays 0; empty -> (0, 0).
pub fn parse_count(s: &str) -> (i32, i32) {
    if s.is_empty() {
        return (0, 0);
    }
    match s.find(' ') {
        Some(i) => (atoi(&s[..i]), atoi(&s[i..])),
        None => (atoi(s), 0),
    }
}

/// Program list split on ' ' (0x68a340 / 0x689dd0, separator 0x88082c); empty tokens skipped [I].
pub fn split_names(s: &str) -> Vec<&str> {
    s.split(' ').filter(|t| !t.is_empty()).collect()
}

/// `Game::GlobalSpawnProgramsDB` (vt 0x88bb24, singleton App+0x4c via 0x4a0410) or a
/// map's `SpawnProgramCollection` (scene extender 0xad85dc).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct ProgramDb {
    /// Programs in file order.
    pub programs: Vec<SpawnProgram>,
}

impl ProgramDb {
    /// Parse a program file (top-level nodes are programs).
    pub fn parse(data: &[u8]) -> Result<ProgramDb, SpawnError> {
        let nodes = sdl::parse(data).map_err(|e| SpawnError::Sdl(format!("{e:?}")))?;
        Ok(ProgramDb { programs: nodes.iter().map(SpawnProgram::parse).collect() })
    }

    /// 0x4a0420: the game opens the one resolved file (no merge), so this reads `vfs.read`.
    pub fn load(vfs: &m2_vfs::Vfs) -> Result<ProgramDb, SpawnError> {
        let data = vfs.read(SETTINGS_PATH).map_err(|e| SpawnError::Vfs(format!("{e:?}")))?;
        ProgramDb::parse(&data)
    }

    /// Item lookup by name (0x6888c0); exact match [I].
    pub fn find(&self, name: &str) -> Option<&SpawnProgram> {
        self.programs.iter().find(|p| p.name == name)
    }
}

/// A `spawner_extender` node (LoadIt 0x6897f0).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnerDef {
    /// Entity def name.
    pub def: String,
    /// Def file path.
    pub path: String,
    /// `global_spawn_progs` (None when the key is absent).
    pub global_progs: Option<String>,
    /// `spawn_progs` (local programs of the map collection).
    pub local_progs: Option<String>,
}

impl SpawnerDef {
    /// Global program names.
    pub fn global_names(&self) -> Vec<&str> {
        split_names(self.global_progs.as_deref().unwrap_or(""))
    }
}

/// An `entityspawner` node (Load 0x68d7b0). Absent pairs are `None`: the ctor
/// defaults (0x68d0e0 / 0x68d1c0) were not read [U].
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySpawnerDef {
    /// Entity def name.
    pub def: String,
    /// Def file path.
    pub path: String,
    /// `count` min max (+0x20/+0x24).
    pub count: Option<(i64, i64)>,
    /// `secCrowdPeriod` min max seconds (+0x28/+0x2c).
    pub sec_crowd_period: Option<(f32, f32)>,
    /// `secPeriodInCrowd` min max seconds (+0x30/+0x34).
    pub sec_period_in_crowd: Option<(f32, f32)>,
    /// `crowdMembership` raws (+0x44).
    pub crowd_membership: Vec<String>,
    /// `spawnLimit` (+0x38).
    pub spawn_limit: Option<i64>,
}

/// A `smart_spawn` node (`Game::SmartSpawn` vt 0x89accc, DDA 0x5671e0; runtime not traced).
#[derive(Debug, Clone, PartialEq)]
pub struct SmartSpawnDef {
    /// Entity def name.
    pub def: String,
    /// Def file path.
    pub path: String,
    /// `time`.
    pub time: Option<f32>,
    /// `delay`.
    pub delay: Option<f32>,
}

/// All spawning extender nodes of the install.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DefNodes {
    /// `spawner_extender` nodes.
    pub spawners: Vec<SpawnerDef>,
    /// `entityspawner` nodes.
    pub entity_spawners: Vec<EntitySpawnerDef>,
    /// `smart_spawn` nodes.
    pub smart_spawns: Vec<SmartSpawnDef>,
}

/// Collect the three node kinds from `m2_def::load_all` (includes are not expanded).
pub fn load_def_nodes(vfs: &m2_vfs::Vfs) -> Result<DefNodes, SpawnError> {
    let rep = m2_def::load_all(vfs).map_err(|e| SpawnError::Def(format!("{e:?}")))?;
    let mut out = DefNodes::default();
    for d in &rep.defs {
        for n in d.components("spawner_extender") {
            out.spawners.push(SpawnerDef {
                def: d.name.clone(),
                path: d.path.clone(),
                global_progs: sdl::str_of(n, "global_spawn_progs"),
                local_progs: sdl::str_of(n, "spawn_progs"),
            });
        }
        for n in d.components("entityspawner") {
            let pair_i = |k: &str| sdl::child(n, k).map(|c| (sdl::i64_at(c, 0).unwrap_or(0), sdl::i64_at(c, 1).unwrap_or(0)));
            let pair_f = |k: &str| sdl::child(n, k).map(|c| (sdl::f32_at(c, 0).unwrap_or(0.0), sdl::f32_at(c, 1).unwrap_or(0.0)));
            out.entity_spawners.push(EntitySpawnerDef {
                def: d.name.clone(),
                path: d.path.clone(),
                count: pair_i("count"),
                sec_crowd_period: pair_f("secCrowdPeriod"),
                sec_period_in_crowd: pair_f("secPeriodInCrowd"),
                crowd_membership: sdl::child(n, "crowdMembership")
                    .map(|c| (0..).map_while(|i| sdl::str_at(c, i)).collect())
                    .unwrap_or_default(),
                spawn_limit: sdl::i64_of(n, "spawnLimit"),
            });
        }
        for n in d.components("smart_spawn") {
            out.smart_spawns.push(SmartSpawnDef {
                def: d.name.clone(),
                path: d.path.clone(),
                time: sdl::f32_of(n, "time"),
                delay: sdl::f32_of(n, "delay"),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_strings() {
        assert_eq!(parse_count("1 2"), (1, 2));
        assert_eq!(parse_count("3"), (3, 0));
        assert_eq!(parse_count(""), (0, 0));
        assert_eq!(parse_count(" 4"), (0, 4));
    }

    #[test]
    fn program_fields_and_defaults() {
        let src = br#"{"p1" {"spawn type" buildings} {raw hut} {"Rand turn" 20} {count "2 4"}}
{"p2" {raw imp} {"First wave"} {"AI task" {task waypoints} {waypoint w1}}}"#;
        let db = ProgramDb::parse(src).unwrap();
        let a = db.find("p1").unwrap();
        assert_eq!(a.kind(), SpawnKind::Buildings);
        assert_eq!((a.count, a.spawn_time, a.max_count, a.gold, a.first_wave), ((2, 4), 1.0, 16, 0.0, false));
        match &a.ty {
            SpawnType::Building(b) => {
                assert_eq!((b.rand_turn, b.remoutness, b.relation), (20.0, 8.0, Some(Relation::Same)));
                assert_eq!(b.raw, "hut");
            }
            _ => panic!("type"),
        }
        let b = db.find("p2").unwrap();
        assert!(b.first_wave);
        assert_eq!(b.count, (0, 0));
        match &b.ty {
            SpawnType::Unit(u) => {
                assert!(u.postspawn);
                assert_eq!((u.ai_task.task.as_str(), u.ai_task.waypoint.as_deref(), u.level), ("waypoints", Some("w1"), 0));
            }
            _ => panic!("type"),
        }
    }
}
