//! Task-related data from the install: the `.def` components that
//! configure tasks, and the shipped console settings.
//!
//! No `.def` lists tasks: the task sets are hard-coded per behaviour class
//! ([`BehaviourClass::group`]). The data that does reach the tasks:
//! * `{"Behaviour.<Class>" ...}` — which behaviour, hence which task sets
//!   (its TargetManager/AllureFactors children are read by `crate::targets::data`).
//! * `{"Motivator" {max_tasks {work N} {relaxation N}}}` — how many tasks of
//!   each motive run before the motivator switches motive (Motivator
//!   handler 0x4f18d0 "Max tasks"; reader near the "max_tasks" string use in
//!   0x4f1xxx; −1 in peasants/taxers = no limit [I]).
//! * `{".sleep_in_guild" {time T}}` (`Game::SleepInGuild`, getter 0x514e50)
//!   — how long a hero stays in its safety building (default 10 s).
//! * `{".black_out" {time T}}` (`Game::BlackOut`, reader 0x50ba30, getter
//!   0x50d420) — after a pursuit gave up (`m2PursueTask_LimitTime`),
//!   AttackEntityTask waits T seconds (0x420760) instead of finishing.

use super::consts::{parse_con, Settings};
use super::framework::BehaviourClass;
use super::sdl;
use m2_def::{DefError, EntityDef};
use m2_vfs::Vfs;

/// Path of the shipped console settings inside the VFS.
pub const GAMECONST_CON: &str = "interface/cs/m2gameconst.con";

/// What the task system reads from one entity definition.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskData {
    pub name: String,
    pub path: String,
    /// The `Behaviour.*` component name as written.
    pub behaviour_component: Option<String>,
    pub behaviour: Option<BehaviourClass>,
    pub max_tasks_work: Option<i64>,
    pub max_tasks_relaxation: Option<i64>,
    pub sleep_in_guild: Option<f32>,
    pub black_out: Option<f32>,
}

impl TaskData {
    pub fn from_def(def: &EntityDef) -> Self {
        let mut d = TaskData { name: def.name.clone(), path: def.path.clone(), ..Default::default() };
        if let Some(b) = def.nodes.iter().find(|n| n.name.len() > 10 && n.name[..10].eq_ignore_ascii_case("Behaviour.")) {
            d.behaviour_component = Some(b.name.clone());
            d.behaviour = BehaviourClass::from_component(&b.name);
        }
        if let Some(m) = def.component("Motivator").and_then(|m| sdl::child(m, "max_tasks")) {
            d.max_tasks_work = sdl::i64_of(m, "work");
            d.max_tasks_relaxation = sdl::i64_of(m, "relaxation");
        }
        d.sleep_in_guild = def.component(".sleep_in_guild").and_then(|n| sdl::f32_of(n, "time"));
        d.black_out = def.component(".black_out").and_then(|n| sdl::f32_of(n, "time"));
        d
    }

    /// The SleepInGuild stay used by GoSafetyBuildingMovement (10 s when
    /// absent, 0x87ff78).
    pub fn stay_time(&self) -> f32 {
        self.sleep_in_guild.unwrap_or(10.0)
    }
}

/// Every entity definition's task data (entities without any of the
/// fields are kept too, with `None`s). Definitions that fail to parse are
/// returned in the second list by path.
pub fn load_all(vfs: &Vfs) -> Result<(Vec<TaskData>, Vec<String>), DefError> {
    let r = m2_def::load_all(vfs)?;
    let failed = r.failed.into_iter().map(|(p, _)| p).collect();
    Ok((r.defs.iter().map(TaskData::from_def).collect(), failed))
}

/// The settings a given install runs with: exe defaults overridden by its
/// `m2gameconst.con` (cp1251; only the ASCII names and numbers are used).
pub fn load_settings(vfs: &Vfs) -> Result<Settings, m2_vfs::VfsError> {
    let raw = vfs.read(GAMECONST_CON)?;
    let text = String::from_utf8_lossy(&raw);
    let mut s = Settings::defaults();
    let pairs = parse_con(&text);
    s.apply(pairs.iter().map(|(n, v)| (n.as_str(), *v)));
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hero_like_def() {
        let src = br#"{entity {"Behaviour.HeroBehaviour" {HeroTargetManager {AllureFactors {cl_dist 3}}}}
            {"Motivator" {max_tasks {work 12} {relaxation 3}}}
            {".sleep_in_guild" {time 7.0}} {".black_out" {time 5}}}"#;
        let def = EntityDef::parse("entity/units/heroes/x/hero_x.def", src, None).unwrap();
        let d = TaskData::from_def(&def);
        assert_eq!(d.behaviour, Some(BehaviourClass::Hero));
        assert_eq!((d.max_tasks_work, d.max_tasks_relaxation), (Some(12), Some(3)));
        assert_eq!(d.sleep_in_guild, Some(7.0));
        assert_eq!(d.black_out, Some(5.0));
        let empty = TaskData::from_def(&EntityDef::parse("entity/x.def", b"{entity {actor}}", None).unwrap());
        assert_eq!(empty.behaviour, None);
        assert_eq!(empty.stay_time(), 10.0);
    }

    fn install() -> Option<Vfs> {
        let dir = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        let p = std::path::Path::new(&dir);
        if !p.exists() {
            eprintln!("install not found at {dir}; skipping (set M2_GAME)");
            return None;
        }
        Some(Vfs::mount_install(p, m2_vfs::Edition::Expansion(3)).expect("mount install"))
    }

    #[test]
    fn install_task_data() {
        let Some(vfs) = install() else { return };
        let (all, failed) = load_all(&vfs).expect("load defs");
        assert!(failed.is_empty(), "defs failed to parse: {failed:?}");
        let with_b: Vec<&TaskData> = all.iter().filter(|d| d.behaviour_component.is_some()).collect();
        assert!(with_b.len() > 100, "{} entities with a behaviour", with_b.len());
        for d in &with_b {
            assert!(d.behaviour.is_some(), "unknown behaviour {:?} in {}", d.behaviour_component, d.path);
        }
        let heroes: Vec<&&TaskData> = with_b.iter().filter(|d| d.behaviour == Some(BehaviourClass::Hero)).collect();
        assert!(!heroes.is_empty());
        let mut counts = std::collections::BTreeMap::new();
        for d in &with_b {
            *counts.entry(format!("{:?}", d.behaviour.unwrap())).or_insert(0) += 1;
        }
        let stays: Vec<f32> = heroes.iter().filter_map(|d| d.sleep_in_guild).collect();
        let limits: std::collections::BTreeSet<(Option<i64>, Option<i64>)> = heroes.iter().map(|d| (d.max_tasks_work, d.max_tasks_relaxation)).collect();
        let blackouts = all.iter().filter(|d| d.black_out.is_some()).count();
        eprintln!("behaviours {counts:?}; hero stays {stays:?}; hero limits {limits:?}; black_out defs {blackouts}");
        assert!(heroes.iter().any(|d| d.max_tasks_work == Some(12) && d.max_tasks_relaxation == Some(3)));
        assert!(blackouts > 0);
        // every behaviour class used in data has task sets
        for d in &with_b {
            let b = d.behaviour.unwrap();
            assert!(!b.group(super::super::framework::Strategy::Everyday).is_empty() || b == BehaviourClass::Caravan);
        }
    }

    #[test]
    fn install_settings() {
        let Some(vfs) = install() else { return };
        let s = load_settings(&vfs).expect("read m2gameconst.con");
        assert_eq!(s, Settings::shipped(), "shipped .con differs from the table in consts.rs");
    }
}
