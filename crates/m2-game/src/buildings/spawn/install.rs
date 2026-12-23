//! Install tests: load every spawning node and the program DB from the player's install.

use super::data::*;
use super::exec::SpawnerExtender;
use super::prereq::MinMax;

fn mount() -> Option<m2_vfs::Vfs> {
    let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".to_string());
    let p = std::path::Path::new(&path);
    if !p.exists() {
        eprintln!("install not found at {path}: skipping");
        return None;
    }
    Some(m2_vfs::Vfs::mount_install(p, m2_vfs::Edition::Expansion(3)).expect("mount install"))
}

#[test]
fn global_programs() {
    let Some(vfs) = mount() else { return };
    let copies = vfs.read_all(SETTINGS_PATH).expect("read_all");
    eprintln!("{SETTINGS_PATH}: {} mounted copies, identical: {}", copies.len(), copies.windows(2).all(|w| w[0] == w[1]));
    for (i, c) in copies.iter().enumerate() {
        eprintln!("copy {i}: {} programs", ProgramDb::parse(c).map(|d| d.programs.len()).unwrap_or(0));
    }
    assert!(!copies.is_empty());
    assert_eq!(&vfs.read(SETTINGS_PATH).unwrap(), copies.last().unwrap());
    let db = ProgramDb::load(&vfs).unwrap();
    assert_eq!(db.programs.len(), 91, "program count");
    let mut names: Vec<&str> = db.programs.iter().map(|p| p.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 91, "unique names");
    let units = db.programs.iter().filter(|p| p.kind() == SpawnKind::Units).count();
    assert_eq!((units, db.programs.len() - units), (62, 29));
    assert_eq!(db.programs.iter().filter(|p| p.first_wave).count(), 7);
    assert!(db.programs.iter().all(|p| p.gold == 0.0));
    let p = db.find("peasant_house_spawner1").unwrap();
    assert_eq!((p.count, p.spawn_time, p.max_count), ((1, 1), 35.0, 1));
    match &p.ty {
        SpawnType::Building(b) => {
            assert_eq!((b.raw.as_str(), b.rand_turn, b.remoutness), ("peasant_house1", 50.0, 10.0));
            assert_eq!(b.prereqs.city_value, Some(MinMax { min: 1, max: 999 }));
        }
        _ => panic!("building program"),
    }
    let d = db.find("dragon_attacker").unwrap();
    assert_eq!(d.spawn_time, 320.0);
    match &d.ty {
        SpawnType::Unit(u) => {
            assert_eq!((u.raw.as_str(), u.ai_task.task.as_str()), ("fantasy_dragon", "waypoints"));
            assert_eq!((u.ai_task.kind.as_deref(), u.ai_task.waypoint.as_deref()), (Some("berserk_agressive"), Some("monster_way")));
            assert!(u.postspawn);
        }
        _ => panic!("unit program"),
    }
    assert_eq!(db.find("sewers_spawner1").unwrap().count, (0, 0));
    assert!(db.find("grave_yard").unwrap().first_wave);
    let pm = db.find("peasant_male").unwrap();
    assert_eq!((pm.spawn_time, pm.max_count, pm.count), (5.0, 1, (1, 1)));
}

#[test]
fn def_nodes() {
    let Some(vfs) = mount() else { return };
    let db = ProgramDb::load(&vfs).unwrap();
    let defs = load_def_nodes(&vfs).unwrap();
    assert_eq!(defs.spawners.len(), 68, "spawner_extender nodes");
    assert_eq!(defs.entity_spawners.len(), 11, "entityspawner nodes");
    assert_eq!(defs.smart_spawns.len(), 2, "smart_spawn nodes");
    let find = |tail: &str| {
        defs.spawners
            .iter()
            .find(|s| s.path.to_ascii_lowercase().replace('\\', "/").ends_with(tail))
            .unwrap_or_else(|| panic!("{tail}"))
    };
    let castle = find("/castle/castle.def");
    assert_eq!(castle.global_names().len(), 21);
    assert_eq!(find("/mks_castle/mks_castle.def").global_names().len(), 21);
    let mut missing = Vec::new();
    for s in &defs.spawners {
        for n in s.global_names().into_iter().chain(s.local_progs.as_deref().map(split_names).unwrap_or_default()) {
            if db.find(n).is_none() {
                missing.push(format!("{}: {n}", s.path));
            }
        }
    }
    assert!(missing.is_empty(), "program names not in the DB: {missing:?}");
    let with = defs.spawners.iter().filter(|s| !s.global_names().is_empty()).count();
    let absent = defs.spawners.iter().filter(|s| s.global_progs.is_none()).count();
    let empty = defs.spawners.iter().filter(|s| s.global_progs.as_deref() == Some("")).count();
    assert_eq!((with, absent, empty), (19, 46, 3));
    let ext = SpawnerExtender::from_def(castle);
    assert_eq!(SpawnerExtender::build(&ext.global_names, &db).iter().flatten().count(), 21);
    let es = |tail: &str| defs.entity_spawners.iter().find(|e| e.path.to_ascii_lowercase().replace('\\', "/").ends_with(tail)).unwrap_or_else(|| panic!("{tail}"));
    let tp = es("/tradepost/tradepost.def");
    assert_eq!((tp.count, tp.sec_crowd_period, tp.sec_period_in_crowd), (Some((1, 1)), Some((135.0, 135.0)), Some((1.0, 1.0))));
    assert_eq!(tp.crowd_membership, vec!["caravan".to_string()]);
    assert_eq!(es("/sewers_king_l1/sewers_king_l1.def").crowd_membership.len(), 2);
    assert!(defs.smart_spawns.iter().all(|s| s.time == Some(5.0) && s.delay == Some(0.0)));
}
