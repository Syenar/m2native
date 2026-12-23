//! A world from a save of the original game (docs/saves.md §7).
//!
//! The mission layer (`mission.sav`) has the form of a `.mi` and the map
//! layer (`map.sav`) that of the map folder's `map`, so the world is built
//! from them as from the map folder ([`World::load_docs`]): the entities
//! the save holds (with the buildings put up and the heroes hired while
//! playing), their nationality, the kingdoms with their treasuries, the
//! diplomacy, zones, tags and the mission script. Then what the save holds
//! beyond a mission's start is put on:
//!
//! * the scene clock, `{"quant_control" {quant N}}` (eQuantControl::Load,
//!   scene.dll 0x100ca1a0: +0x40, the game time in ms);
//! * the day counter with its armed timer (`timer` is an eQuantTimer,
//!   gembase 0x1000fbc0: seconds left, negative when not armed);
//! * per entity: health (`value_new {max} {current}`, Health 0x56ced0
//!   writes `current` only below `max`), level and experience
//!   (`maxlevel`, `currentlevel`, `currentexperience`, Level 0x56a9e0),
//!   `ideath {is_alive 0}`, a unit's home (`unit {owner_building}`), the
//!   building it is in (`in_building`) and its purse
//!   (`personalcashcard {treasurekeeper "money" N}`), a building's
//!   `in_build` and its cash machine accounts;
//! * the kingdoms' explored maps (`kingdoms.fogmap.tga`);
//! * the triggers that are on (`helper/triggers` of the state layer,
//!   eTriggers::LoadFrom scene.dll 0x100d7910 sets their flag bit 0) and the
//!   quests' `launched` and `state` (mission layer).
//!
//! What is not read is rebuilt as a mission start would have it, and
//! [`Loaded::notes`] says so: running script threads
//! (`trigger.script_threads`), unit tasks and behaviour state, motivators,
//! production orders, items and spells, quest launch times, the camera's
//! yaw. Those are reconstructed from the mission's defaults.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use m2_origsave::OrigSave;
use m2_sdl::{Node, Value};
use m2_vfs::Vfs;

use super::{Id, World};

/// The world of an original save and what could not be taken from it.
pub struct Loaded {
    pub world: World,
    /// Parts of the save that were rebuilt from the mission's defaults.
    pub notes: Vec<String>,
    /// The camera: target x, y and distance (`camera_serializer`).
    pub camera: Option<[f32; 3]>,
}

fn f(n: &Node, name: &str) -> Option<f64> {
    n.child(name).and_then(|c| c.value(0)).and_then(Value::as_f64)
}

fn quoted<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    n.children().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// `{treasurekeeper "money" N ...}` / `{tax "money" N}`: the money amount.
fn money(n: &Node) -> Option<f64> {
    let v: Vec<&Value> = n.values().collect();
    v.windows(2).find(|w| w[0].as_str() == Some("money")).and_then(|w| w[1].as_f64())
}

/// The map folder of an original save's `origin`, as the install has it.
pub fn map_dir(vfs: &Vfs, save: &OrigSave) -> Result<String> {
    let dir = save.info.map_dir().ok_or_else(|| anyhow!("{}: no origin in info.sav", save.dir.display()))?;
    if vfs.exists(&format!("{dir}/.heightmap")) {
        return Ok(dir);
    }
    // Campaign folders keep their case in the install's names.
    let lower = format!("{dir}/.heightmap");
    vfs.names()
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case(&lower))
        .map(|n| n.trim_end_matches("/.heightmap").to_owned())
        .ok_or_else(|| anyhow!("the save's map {dir} is not in this install"))
}

impl World {
    /// Build the world of an original save. `water` is the map's water
    /// altitude, `seed` the port's own random seed (the game's generators
    /// are not in its saves).
    pub fn from_original(vfs: Arc<Vfs>, save: &OrigSave, water: f32, seed: u32) -> Result<Loaded> {
        let dir = map_dir(&vfs, save)?;
        let mut w = World::load_docs(vfs, &dir, &[save.map.clone(), save.mission.clone()], water, seed)?;
        let mut notes = Vec::new();

        // The clock, then the day counter's timer against it.
        if let Some(q) = save.quant() {
            w.clock.time_ms = q.max(0) as u32;
        }
        if let Some(n) = OrigSave::block(&save.map, "quant_control").and_then(|n| n.child("speed")) {
            notes.push(format!("game speed {:?} not restored", n.value(0)));
        }
        if let Some(d) = OrigSave::block(&save.mission, "days_counter") {
            w.days.load(d, w.now());
        }

        // Per entity: the entity block (extenders inline) and the
        // `{extenders id ...}` block.
        let mut inline: HashMap<i64, &Node> = HashMap::new();
        let mut ext: HashMap<i64, &Node> = HashMap::new();
        for n in save.mission.nodes() {
            let id = |k: usize| n.value(k).and_then(Value::as_i64);
            match n.name.as_str() {
                "entity" => {
                    if let Some(id) = id(1) {
                        inline.insert(id, n);
                    }
                }
                "extenders" => {
                    if let Some(id) = id(0) {
                        ext.insert(id, n);
                    }
                }
                _ => {}
            }
        }
        let ids: Vec<Id> = w.ents.keys().copied().collect();
        let known: std::collections::HashSet<Id> = ids.iter().copied().collect();
        for id in ids {
            let (Some(en), x) = (inline.get(&(id as i64)).copied(), ext.get(&(id as i64)).copied()) else { continue };
            let present = |i: Option<i64>| i.filter(|&i| i != 0).map(|i| i as Id).filter(|i| known.contains(i));
            let e = w.ents.get_mut(&id).unwrap();
            if let Some(l) = quoted(en, "level") {
                let lv = &mut e.fighter.level;
                if let Some(v) = f(l, "maxlevel") {
                    lv.max = v as u32;
                }
                if let Some(v) = f(l, "currentlevel") {
                    lv.level = v as u32;
                }
                if let Some(v) = f(l, "currentexperience") {
                    lv.exp = v as f32;
                }
                e.level = lv.level as i64;
                let lvl = lv.level;
                if let Some(r) = e.fighter.rpg.as_mut() {
                    r.level = lvl;
                }
            }
            if let Some(v) = quoted(en, "health").and_then(|h| h.child("value_new")) {
                if let Some(m) = f(v, "max") {
                    e.max_hp = m as f32;
                }
                e.hp = f(v, "current").map(|c| c as f32).unwrap_or(e.max_hp);
            }
            let dead = [Some(en), x].into_iter().flatten().filter_map(|n| quoted(n, "ideath")).any(|d| f(d, "is_alive") == Some(0.0));
            if dead {
                e.alive = false;
                e.hp = 0.0;
            }
            let Some(x) = x else { continue };
            if let Some(u) = quoted(x, "unit") {
                let home = present(u.child("owner_building").and_then(|c| c.value(0)).and_then(Value::as_i64));
                let inside = present(u.child("in_building").and_then(|c| c.value(0)).and_then(Value::as_i64));
                let purse = u.child("personalcashcard").and_then(|c| c.child("treasurekeeper")).and_then(money);
                let e = w.ents.get_mut(&id).unwrap();
                e.home = home.or(e.home);
                e.inside = inside;
                if let Some(g) = purse {
                    e.gold = g as f32;
                }
            }
            if let Some(b) = quoted(x, "building") {
                let e = w.ents.get_mut(&id).unwrap();
                if let Some(v) = f(b, "in_build") {
                    e.in_build = v != 0.0;
                }
                if let Some(acc) = b.child("cashmachine").and_then(|c| c.child("accounts")) {
                    let mut sum = 0.0;
                    for a in acc.children() {
                        sum += money(a).unwrap_or(0.0);
                    }
                    sum += money(acc).unwrap_or(0.0);
                    e.gold = sum as f32;
                }
            }
        }

        // Explored maps, one per kingdom in the kingdoms block's order.
        if let (Some(maps), Some(fog)) = (&save.fog, w.fog.as_mut()) {
            for k in 0..maps.kingdoms().min(w.kingdoms.list.len()) {
                if let Some(cells) = maps.cells(k) {
                    fog.set_cells(k, cells);
                }
            }
        }

        // The mission: triggers that are on, quests launched and their state.
        if let Some(t) = OrigSave::block(&save.state, "helper/triggers") {
            for name in t.values().filter_map(Value::as_str) {
                match w.mission.script.trigger(name) {
                    Some(i) => w.mission.triggers[i].on = true,
                    None => notes.push(format!("trigger {name:?} of the save is not in the mission")),
                }
            }
        }
        if let Some(q) = OrigSave::block(&save.mission, "helper/quests") {
            for n in q.children() {
                let Some(i) = w.mission.script.quest(&n.name) else { continue };
                let run = &mut w.mission.quests[i];
                if n.child("launched").is_some() {
                    run.launched = true;
                }
                if let Some(s) = n.child("state").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(m2_game::mission::QuestState::parse) {
                    run.state = s;
                }
            }
        }
        for (block, what) in [
            ("trigger.script_threads", "running mission script threads"),
            ("production_manager", "production orders (hires, inventions)"),
        ] {
            if OrigSave::block(&save.state, block).is_some_and(|n| n.children().next().is_some()) {
                notes.push(format!("{what} are not restored ({block})"));
            }
        }
        notes.push("unit tasks, behaviour and motivator state, items and spells start as at a mission start".into());

        let camera = OrigSave::block(&save.state, "camera_serializer").and_then(|c| c.child("camera")).and_then(|c| {
            let p: Vec<f32> = c.child("pos")?.values().filter_map(Value::as_f64).map(|v| v as f32).collect();
            let d = f(c, "distance")? as f32;
            (p.len() >= 2).then(|| [p[0], p[1], d])
        });
        w.update_fog();
        Ok(Loaded { world: w, notes, camera })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real saves of the original game (`M2_ORIG_SAVE`, folders joined by
    /// `;`; skipped without them or the install): the world holds what the
    /// save says, entity by entity, and plays on.
    #[test]
    fn original_saves_load_and_play() {
        let Ok(dirs) = std::env::var("M2_ORIG_SAVE") else {
            eprintln!("M2_ORIG_SAVE not set: skipping");
            return;
        };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let key = crate::game::orig_key(&vfs).expect("save key in the install's exe");
        for dir in dirs.split(';').filter(|d| !d.is_empty()) {
            let save = OrigSave::open(std::path::Path::new(dir), &key).unwrap();
            let l = World::from_original(vfs.clone(), &save, 0.0, 7).unwrap();
            let mut w = l.world;
            assert_eq!(w.dir, "map/single_missions/single_01");
            assert_eq!(w.clock.time_ms as i64, save.quant().unwrap());
            assert_eq!(w.days.day as i64, save.info.day);
            // The day timer: armed, at most one long day ahead.
            assert!(w.days.deadline > w.now() && w.days.deadline <= w.now() + 45_000, "{:?} at {}", w.days, w.now());
            // Treasuries.
            let kn = OrigSave::block(&save.mission, "kingdoms").unwrap();
            for k in kn.children().filter(|c| c.name == "kingdom") {
                let name = k.child("kingdomdescriptor").and_then(|d| d.child("kingdomdescriptor")).and_then(|d| d.value(0)).and_then(Value::as_str).unwrap();
                let gold = k.child("kingdomtreasure").and_then(money).unwrap() as f32;
                let i = w.kingdoms.find(name).unwrap();
                assert_eq!(w.kingdoms.list[i].treasure.get(m2_game::economy::treasure::Kind::Money), gold, "{name}");
            }
            // Entities: every gameplay entity of the save is there with its
            // health, level and experience.
            let mut checked = 0;
            for n in save.mission.nodes().filter(|n| n.name == "entity") {
                let Some(id) = n.value(1).and_then(Value::as_i64) else { continue };
                let Some(e) = w.ents.get(&(id as Id)) else { continue };
                assert_eq!(e.def.name.to_ascii_lowercase(), n.value(0).and_then(Value::as_str).unwrap().to_ascii_lowercase());
                if let Some(v) = quoted(n, "health").and_then(|h| h.child("value_new")) {
                    if let Some(c) = f(v, "current") {
                        assert_eq!(e.hp, c as f32, "{id:#x} health");
                    }
                    if let Some(m) = f(v, "max") {
                        assert_eq!(e.max_hp, m as f32, "{id:#x} max health");
                    }
                }
                if let Some(x) = quoted(n, "level").and_then(|l| f(l, "currentexperience")) {
                    assert_eq!(e.fighter.level.exp, x as f32, "{id:#x} experience");
                }
                checked += 1;
            }
            // Homes and purses of units.
            for x in save.mission.nodes().filter(|n| n.name == "extenders") {
                let (Some(id), Some(u)) = (x.value(0).and_then(Value::as_i64), quoted(x, "unit")) else { continue };
                let Some(e) = w.ents.get(&(id as Id)) else { continue };
                if let Some(h) = u.child("owner_building").and_then(|c| c.value(0)).and_then(Value::as_i64).filter(|h| w.ents.contains_key(&(*h as Id))) {
                    assert_eq!(e.home, Some(h as Id), "{id:#x} home");
                }
                if let Some(g) = u.child("personalcashcard").and_then(|c| c.child("treasurekeeper")).and_then(money) {
                    assert_eq!(e.gold, g as f32, "{id:#x} purse");
                }
            }
            let heroes = w.ents.values().filter(|e| e.has_class("hero")).count();
            assert!(checked > 50 && heroes > 0, "{checked} entities, {heroes} heroes");
            // Explored maps, cell for cell.
            let fog = save.fog.as_ref().unwrap();
            let wf = w.fog.as_ref().unwrap();
            for k in 0..fog.kingdoms() {
                let set = fog.cells(k).unwrap().iter().filter(|&&c| c != 0).count() as u32;
                assert!(wf.map(k).unwrap().count() >= set, "kingdom {k}: {} < {set}", wf.map(k).unwrap().count());
            }
            assert!(w.mission.triggers.iter().any(|t| t.on), "mission_start is on");
            eprintln!("{dir}: {} entities, {heroes} heroes, notes: {:?}", w.ents.len(), l.notes);
            for _ in 0..400 {
                w.quant(super::super::TICK_MS);
            }
            assert!(w.now() > save.quant().unwrap());
        }
    }
}
