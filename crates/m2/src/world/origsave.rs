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

use anyhow::{anyhow, bail, Result};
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
    /// The camera's `yaw` (radians).
    pub yaw: Option<f32>,
    /// `game_statistic`: kingdom index and its record.
    pub stats: Vec<(usize, crate::stats::KingdomStats)>,
    /// What a save written back for the original game starts from.
    pub template: Template,
}

/// A save of the original game the port writes starts from this: the
/// layers' text, the entities the port made of them, and the script
/// threads it understood (docs/saves.md §7.8).
#[derive(Clone, Default)]
pub struct Template {
    pub info: m2_origsave::OrigInfo,
    /// Map, mission and state layer text.
    pub texts: [Vec<u8>; 3],
    /// Entities of the template that the world holds as units or
    /// buildings: one of them gone from the world was removed in play.
    pub tracked: std::collections::BTreeSet<Id>,
    /// Script threads of the state layer and where they stood.
    pub threads: Vec<SavedThread>,
    /// What the world made of each tracked entity: the writer leaves a
    /// field the template does not have alone while it holds this value
    /// (the game leaves out what the prototype gives).
    pub at_load: std::collections::BTreeMap<Id, AtLoad>,
    /// Autofog zones not opened when loaded.
    pub autofog: Vec<String>,
    /// Game ms when the save was loaded (0 for a map's start).
    pub loaded_ms: i64,
}

/// An entity's state as loaded from the template.
#[derive(Clone, Debug, PartialEq)]
pub struct AtLoad {
    pub items: Vec<m2_game::items::Item>,
    /// The unit's task kind and target.
    pub task: Option<(m2_game::behaviour::ids::TaskKind, Option<Id>)>,
    pub alive: bool,
    pub max_hp: f32,
    pub hp: f32,
    pub level: u32,
    pub exp: f32,
}

pub(super) fn task_of(e: &super::Ent) -> Option<(m2_game::behaviour::ids::TaskKind, Option<Id>)> {
    e.unit.as_ref().and_then(|u| u.task.as_ref()).map(|t| (t.kind, t.target))
}

impl Template {
    pub fn snapshot(w: &World) -> std::collections::BTreeMap<Id, AtLoad> {
        w.ents.values().map(|e| (e.id, AtLoad { task: task_of(e), items: e.fighter.items.clone(), alive: e.alive, max_hp: e.max_hp, hp: e.hp, level: e.fighter.level.level, exp: e.fighter.level.exp })).collect()
    }
}

/// One `{thread ...}` of `trigger.script_threads` read back.
#[derive(Clone, Debug)]
pub struct SavedThread {
    /// Trigger or quest whose action list it runs.
    pub owner: String,
    /// The top-level command it waits on.
    pub index: usize,
    /// The thread node's text as the game wrote it.
    pub text: Vec<u8>,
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
        if let Some(why) = super::build::save_store_refusal(&[&save.map, &save.mission]) {
            bail!("{why}");
        }
        let mut w = World::load_docs(vfs, &dir, &[save.map.clone(), save.mission.clone()], water, seed)?;
        let mut notes = Vec::new();

        // The clock, then the day counter's timer against it.
        if let Some(q) = save.quant() {
            w.clock.time_ms = q.max(0) as u32;
        }
        // `{speed S}` (eQuantControl::Store 0x100c9ce0 writes the top of the
        // speed stack; Load 0x100ca1a0 BeginSpeed(S, 20)): the game speed as
        // the speed command sets it.
        if let Some(v) = OrigSave::block(&save.map, "quant_control").and_then(|n| n.child("speed")).and_then(|n| n.value(0)).and_then(Value::as_f64) {
            w.command(&super::Command::Speed(v as f32));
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
                let tax = u.child("taxcashcard").and_then(|c| c.child("treasurekeeper")).and_then(money);
                let e = w.ents.get_mut(&id).unwrap();
                e.home = home.or(e.home);
                e.inside = inside;
                if let Some(g) = purse {
                    e.gold = g as f32;
                }
                if let Some(g) = tax {
                    e.tax_gold = g as f32;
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
        let camera = OrigSave::block(&save.state, "camera_serializer").and_then(|c| c.child("camera")).and_then(|c| {
            let p: Vec<f32> = c.child("pos")?.values().filter_map(Value::as_f64).map(|v| v as f32).collect();
            let d = f(c, "distance")? as f32;
            (p.len() >= 2).then(|| [p[0], p[1], d])
        });
        let yaw = OrigSave::block(&save.state, "camera_serializer").and_then(|c| c.child("camera")).and_then(|c| f(c, "yaw")).map(|v| v as f32);
        let mut tracked: std::collections::BTreeSet<Id> = w.ents.keys().copied().collect();
        read_items(&mut w, save, &mut notes);
        read_research(&mut w, save);
        read_spawners(&mut w, save);
        read_behaviour(&mut w, save, &mut notes);
        read_production(&mut w, save, &mut notes);
        read_autofog(&mut w, save);
        read_music(&mut w, save);
        let threads = read_threads(&mut w, save, &mut notes);
        let stats = read_stats(&w, save);
        // The end screen's statistics carry on from the save's records.
        w.stats.kingdoms = vec![crate::stats::KingdomStats { days: 1, ..Default::default() }; w.kingdoms.list.len()];
        for (k, s) in &stats {
            if let Some(slot) = w.stats.kingdoms.get_mut(*k) {
                *slot = s.clone();
            }
        }
        tracked.retain(|id| w.ents.contains_key(id));
        w.update_fog();
        let template = Template { info: save.info.clone(), texts: save.texts.clone(), tracked, threads, at_load: Template::snapshot(&w), autofog: w.script.autofog_closed.clone(), loaded_ms: w.now() };
        Ok(Loaded { world: w, notes, camera, yaw, stats, template })
    }
}


/// `{key "money" N}` style or `{key N}`: the first number.
fn num(n: &Node, name: &str) -> Option<f64> {
    n.child(name).and_then(|c| c.values().find_map(Value::as_f64))
}

fn text<'a>(n: &'a Node, name: &str) -> Option<&'a str> {
    n.child(name).and_then(|c| c.value(0)).and_then(Value::as_str)
}

/// One `allitems` entry of `m2inventory` as an [`Item`]. The class heads
/// and fields are those of the item writers (Majesty2.exe): Weapon
/// 0x58d380 (`w_base`, `weapon_name`), Armour 0x64ac40 (`type class
/// grade`, `inventoryitem`), HealthPotion 0x650400 / ManaPotion 0x64f620
/// (`bottle_base {inventory_base} {cost}`, `effect`), Elixir 0x64dfb0
/// (`bottle_base`, `perk`, `type`), Artefact 0x64ce10 (`base_inventory`,
/// `name`, `perk`), Enchant 0x4f8ff0 (`base_inventory`, `cost`, `name`,
/// `perk`, `type`).
fn item_of(w: &World, n: &Node) -> Option<m2_game::items::Item> {
    use m2_game::items::{BottleKind, Item};
    Some(match n.name.to_ascii_lowercase().as_str() {
        "weapon" => Item::Weapon(text(n, "weapon_name")?.to_owned()),
        "armour" => {
            let t = n.child("type")?;
            Item::Armour { class: t.value(0)?.as_str()?.to_owned(), grade: t.value(1).and_then(Value::as_i64).unwrap_or(0) as i32 }
        }
        "healthpotion" | "manapotion" => {
            let kind = if n.name.eq_ignore_ascii_case("healthpotion") { BottleKind::HealthPotion } else { BottleKind::ManaPotion };
            let effect = num(n, "effect").unwrap_or(0.0) as f32;
            let cost = n.child("bottle_base").and_then(|b| b.child("cost")).and_then(money).unwrap_or(0.0) as f32;
            // The shops.set name: the bottle of that kind and effect.
            let name = w.defs.bottles.list.iter().find(|b| b.kind == kind && b.effect == effect).or_else(|| w.defs.bottles.list.iter().find(|b| b.kind == kind)).map(|b| b.name.clone()).unwrap_or_default();
            Item::Bottle { kind, name, effect, cost }
        }
        "elixir" => {
            let kind = text(n, "type").and_then(|t| m2_game::items::ELIXIR_TYPES.iter().position(|e| e.eq_ignore_ascii_case(t))).unwrap_or(0) as u8;
            let perk = text(n, "perk")?.to_owned();
            let name = w.defs.perk_items.elixirs.iter().find(|e| e.2.eq_ignore_ascii_case(&perk)).map(|e| e.0.clone()).unwrap_or_else(|| perk.clone());
            Item::Elixir { name, kind, perk }
        }
        "artefact" => Item::Artefact { name: text(n, "name")?.to_owned(), perk: text(n, "perk")?.to_owned() },
        "enchant" => Item::Enchant {
            name: text(n, "name")?.to_owned(),
            kind: text(n, "type").and_then(m2_game::items::enchant_type).unwrap_or(m2_game::items::ENCHANT_STATIC),
            perk: text(n, "perk")?.to_owned(),
        },
        _ => return None,
    })
}

/// Per unit: items, the actions it has (`actionmanager`), the motivator;
/// per building: the upgrade level.
fn read_items(w: &mut World, save: &OrigSave, notes: &mut Vec<String>) {
    use m2_game::behaviour::ids::Motive;
    let mut unknown_items = std::collections::BTreeSet::new();
    let ext: HashMap<Id, &Node> = save.mission.nodes().filter(|n| n.name == "extenders").filter_map(|n| Some((n.value(0)?.as_i64()? as Id, n))).collect();
    let inline: HashMap<Id, &Node> = save.mission.nodes().filter(|n| n.name == "entity").filter_map(|n| Some((n.value(1)?.as_i64()? as Id, n))).collect();
    let ids: Vec<Id> = w.ents.keys().copied().collect();
    for id in ids {
        if let Some(up) = inline.get(&id).and_then(|n| quoted(n, "upgrades")).and_then(|u| f(u, "currentupgrade")) {
            let e = w.ents.get_mut(&id).unwrap();
            if e.def.upgrades.is_some() {
                let old = e.upgrade.unwrap_or(0);
                e.upgrade = Some(up as i64);
                w.refresh_door(id, old);
            }
        }
        let Some(x) = ext.get(&id).copied() else { continue };
        if let Some(all) = quoted(x, "m2inventory").and_then(|i| i.child("allitems")) {
            let mut items = Vec::new();
            for n in all.children() {
                match item_of(w, n) {
                    Some(i) => items.push(i),
                    None => {
                        unknown_items.insert(n.name.clone());
                    }
                }
            }
            let now = w.now();
            w.ents.get_mut(&id).unwrap().fighter.items.clear();
            for it in items {
                // Activate as the delivery does: an artefact's or a static
                // enchant's perk goes on the owner.
                match &it {
                    m2_game::items::Item::Artefact { perk, .. } | m2_game::items::Item::Enchant { kind: m2_game::items::ENCHANT_STATIC, perk, .. } => {
                        w.add_perk(id, perk, now);
                    }
                    _ => {}
                }
                w.ents.get_mut(&id).unwrap().fighter.items.push(it);
            }
            w.items_changed(id);
        }
        if let Some(acts) = quoted(x, "actionmanager").and_then(|a| a.child("actions")) {
            let names: Vec<String> = acts.children().filter_map(|a| text(a, "name")).map(str::to_ascii_lowercase).collect();
            let e = w.ents.get_mut(&id).unwrap();
            let def = e.def.clone();
            for (i, a) in def.actions.iter().enumerate() {
                if let Some(on) = e.fighter.active.get_mut(i) {
                    *on = names.contains(&a.name.to_ascii_lowercase());
                }
            }
        }
        let Some(m) = inline.get(&id).and_then(|n| quoted(n, "motivator")) else { continue };
        let Some(mv) = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.motivator.as_mut()) else { continue };
        let motive = |s: &str| Motive::from_name(&s.to_ascii_lowercase());
        if let Some(c) = text(m, "current_motive").and_then(motive) {
            mv.current = c;
        }
        if let Some(c) = text(m, "previous_motive").and_then(motive) {
            mv.previous = Some(c);
        }
        for (block, put) in [("task_counters", 0), ("source_motives", 1), ("change_factors", 2)] {
            let Some(b) = m.child(block) else { continue };
            for c in b.children() {
                let Some(i) = motive(&c.name).map(|m| m.index()) else { continue };
                match put {
                    0 => mv.counters[i] = c.value(0).and_then(Value::as_i64).unwrap_or(0) as i32,
                    1 => {
                        // {Value v UseMin 1 Min 0 UseMax 1 Max 100}: pairs.
                        let v: Vec<&Value> = c.values().collect();
                        for p in v.chunks(2) {
                            let (Some(k), Some(x)) = (p[0].as_str(), p.get(1).and_then(|x| x.as_f64())) else { continue };
                            let vb = &mut mv.values[i];
                            match k.to_ascii_lowercase().as_str() {
                                "value" => vb.value = x as f32,
                                "min" => vb.min = x as f32,
                                "max" => vb.max = x as f32,
                                "usemin" => vb.use_min = x != 0.0,
                                "usemax" => vb.use_max = x != 0.0,
                                _ => {}
                            }
                        }
                    }
                    _ => mv.factors[i] = c.value(0).and_then(Value::as_f64).unwrap_or(1.0) as f32,
                }
            }
        }
        if let Some(u) = m.child("update_motives") {
            mv.refresh = [false; 2];
            for c in u.children() {
                if let Some(i) = motive(&c.name).map(|m| m.index()) {
                    mv.refresh[i] = true;
                }
            }
        }
    }
    if !unknown_items.is_empty() {
        notes.push(format!("items not read: {unknown_items:?}"));
    }
}

/// Research done: each building's `laboratory {inventedinvention N}` is
/// that building's lab list (and its kingdom's record).
/// `spawner_extender {spawn_progs} {global_spawn_progs} {sp_executor NAME
/// CLASS ...} {sp_global_executor NAME CLASS ...}` (Store 0x688d40): per
/// executor `spawned_entities {smart_cont {entity_id X}...}` and, for
/// LairSpawnProgramExecutor, `first_execute` (0x68b7a0; City 0x68fac0 has
/// the list only). The timers are not saved: they restart at 0, as in the
/// game. Without this, every home spawns its residents again.
fn read_spawners(w: &mut World, save: &OrigSave) -> usize {
    use m2_game::buildings::spawn::exec::{Executor, SpawnerExtender};
    let mut filled = 0;
    for x in save.mission.nodes().filter(|n| n.name == "extenders") {
        let (Some(id), Some(sx)) = (x.value(0).and_then(Value::as_i64), quoted(x, "spawner_extender")) else { continue };
        let id = id as Id;
        if !w.ents.get(&id).is_some_and(|e| e.spawner.is_some()) {
            continue;
        }
        let names = |k: &str| sx.child(k).and_then(|c| c.value(0)).and_then(Value::as_str).map(str::to_owned);
        let (local, global) = {
            let sp = w.ents[&id].spawner.as_ref().unwrap();
            (names("spawn_progs").unwrap_or_else(|| sp.local_names.clone()), names("global_spawn_progs").unwrap_or_else(|| sp.global_names.clone()))
        };
        let mut sp = SpawnerExtender::new(&local, &global);
        sp.locals = SpawnerExtender::build(&local, &w.locals);
        sp.globals = SpawnerExtender::build(&global, &w.globals);
        for c in sx.children() {
            let list = match c.name.as_str() {
                "sp_executor" => &mut sp.locals,
                "sp_global_executor" => &mut sp.globals,
                _ => continue,
            };
            let Some(name) = c.value(0).and_then(Value::as_str) else { continue };
            let Some(ex) = list.iter_mut().flatten().find(|e| e.program() == name) else { continue };
            let ids: Vec<Id> = c
                .child("spawned_entities")
                .and_then(|s| s.child("smart_cont"))
                .map(|sc| sc.children().filter(|e| e.name == "entity_id").filter_map(|e| e.value(0).and_then(Value::as_i64)).map(|v| v as Id).collect())
                .unwrap_or_default();
            match ex {
                Executor::Lair(l) => {
                    l.spawned = ids;
                    l.first_execute = f(c, "first_execute").is_some_and(|v| v != 0.0);
                }
                Executor::City(cx) => cx.spawned = ids,
            }
            filled += 1;
        }
        w.ents.get_mut(&id).unwrap().spawner = Some(sp);
    }
    filled
}

/// `behaviour` (Behaviour::Store 0x4b5c20 / Load 0x4b4550): the flags
/// (+0x30 is_start, +0x31 is_force, +0x33 is_attack_mode, +0x34
/// is_safety_mode, +0x35 is_lock_safety_mode), the timers as seconds from
/// now (+0x40 safety_timer, +0x44 updatetimer; 0 = none), the strategies
/// (+0x60, +0x64), `fighter` (+0x68) and `attack_target` (+0x38) by id, and
/// `current_task {"Name" ...}` (+0x1c, the task's vt+0x14 name). The task
/// is started again toward its saved target (`target`, else
/// `buildingid`); its inner state (walk path, phase) restarts [U].
fn read_behaviour(w: &mut World, save: &OrigSave, notes: &mut Vec<String>) -> usize {
    use m2_game::behaviour::ids::{Strategy, TaskKind};
    let now = w.now();
    let mut tasks = 0;
    let mut unknown = std::collections::BTreeSet::new();
    let inline: Vec<(Id, &Node)> = save.mission.nodes().filter(|n| n.name == "entity").filter_map(|n| Some((n.value(1)?.as_i64()? as Id, n))).collect();
    for (id, en) in inline {
        // EmotionsManager Load 0x4ed9b0: `{emotion "name"}` sets the
        // current emotion only (previous and time keep their defaults).
        if let Some(name) = quoted(en, ".emotiocons").and_then(|n| n.child("emotion")).and_then(|c| c.value(0)).and_then(Value::as_str) {
            let em = super::emotion::NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)).map(|i| i as u8);
            if let Some(e) = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.emotions.as_mut()) {
                e.cur = em;
            }
        }
        let Some(b) = quoted(en, "behaviour") else { continue };
        if !w.ents.get(&id).is_some_and(|e| e.alive && e.unit.is_some()) {
            continue;
        }
        let present = |v: Option<i64>| v.map(|v| v as Id).filter(|v| w.ents.contains_key(v));
        let fighter = present(f(b, "fighter").map(|v| v as i64));
        let attack = present(f(b, "attack_target").map(|v| v as i64));
        let deadline = |k: &str| f(b, k).filter(|v| *v != 0.0).map(|v| now + (v * 1000.0).round() as i64).unwrap_or(0);
        let task = b.child("current_task").and_then(|t| t.children().next()).map(|t| (t.name.clone(), present(find_id(t, &["target", "buildingid", "entityid"]))));
        if let Some(bh) = w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.behaviour.as_mut()) {
            let flag = |k: &str| f(b, k).map(|v| v != 0.0);
            bh.is_start = flag("is_start").unwrap_or(bh.is_start);
            bh.is_force = flag("is_force").unwrap_or(false);
            bh.is_attack_mode = flag("is_attack_mode").unwrap_or(false);
            bh.is_safety_mode = flag("is_safety_mode").unwrap_or(false);
            bh.disabled = flag("is_lock_safety_mode").unwrap_or(false);
            bh.use_speed_elixir = b.child("use_speed_elixir").is_some();
            bh.safety_timer = deadline("safety_timer");
            bh.update_timer = deadline("updatetimer");
            if let Some(s) = b.child("current_strategy").and_then(|c| c.value(0)).and_then(Value::as_str) {
                bh.current_strategy = Strategy::from_name(s);
            }
            if let Some(s) = b.child("new_strategy").and_then(|c| c.value(0)).and_then(Value::as_str) {
                bh.new_strategy = Strategy::from_name(s);
            }
            bh.fighter = fighter.map(|v| m2_game::behaviour::ids::EntityId(v as u16));
            bh.attack_target = attack.map(|v| m2_game::behaviour::ids::EntityId(v as u16));
        }
        if let Some((name, target)) = task {
            match TaskKind::from_name(&name) {
                Some(k) => {
                    super::ai::resume_task(w, id, k, target);
                    tasks += 1;
                }
                None => {
                    unknown.insert(name);
                }
            }
        }
    }
    if !unknown.is_empty() {
        notes.push(format!("unit tasks the port does not have, started afresh: {unknown:?}"));
    }
    tasks
}

/// `entity_seller {orderindex N} {tradeorder NAME TYPE 1 {"callback dda
/// serializing" ...} {Progress P} {"Payer ID" K} {"Order id" ID}
/// {"Commodity type" TYPE}}` (seller store 0x589600, load 0x589bc0,
/// TradeOrder store 0x44b110): hero orders become the guild's hire queue,
/// inventions the laboratory's research queue, front first.
/// `production_manager` (state layer, registered 0x8692f0) lists the same
/// orders by `trade_order` id; the seller lists are what m2 keeps.
/// The first nonzero `{key id}` under `n`, depth first.
fn find_id(n: &Node, keys: &[&str]) -> Option<i64> {
    for k in keys {
        if let Some(v) = n.child(k).and_then(|c| c.value(0)).and_then(Value::as_i64).filter(|v| *v != 0) {
            return Some(v);
        }
    }
    n.children().find_map(|c| find_id(c, keys))
}

fn read_production(w: &mut World, save: &OrigSave, notes: &mut Vec<String>) -> usize {
    use m2_game::buildings::hire::production::{TradeOrder, CTYPE_UNIT};
    use m2_game::economy::trading::{CommodityKind, CommodityType};
    let mut n = 0;
    let mut other = std::collections::BTreeSet::new();
    for x in save.mission.nodes().filter(|n| n.name == "extenders") {
        let (Some(id), Some(sel)) = (x.value(0).and_then(Value::as_i64), quoted(x, "entity_seller")) else { continue };
        let id = id as Id;
        if !w.ents.get(&id).is_some_and(|e| e.alive) {
            continue;
        }
        for o in sel.children().filter(|c| c.name == "tradeorder") {
            let (Some(name), Some(ty)) = (o.value(0).and_then(Value::as_str), o.value(1).and_then(Value::as_str)) else { continue };
            let progress = o.child("Progress").and_then(|c| c.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            match ty {
                "units" => {
                    let time = w
                        .seller_commodity(id, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(name)))
                        .and_then(|c| c.production_time)
                        .unwrap_or(0.0);
                    w.ents.get_mut(&id).unwrap().hire.push(TradeOrder { name: name.to_owned(), ctype: CTYPE_UNIT, progress, time });
                    n += 1;
                }
                "inventions" => {
                    w.magic.labs.entry(id).or_default().push(super::magic::Research { invention: name.to_owned(), progress });
                    n += 1;
                }
                // A hero resting inside the seller (BuyRestOrderCallback
                // `{owner id}`): m2 heals a unit while it is inside
                // (CommodityRest 0x442bd0), so the order is the unit's
                // `inside`; m2's stay ends when the hero is healed, so the
                // order's progress is only carried on by the writer.
                "rest" => {
                    let owner = find_id(o, &["owner"]).map(|v| v as Id);
                    match owner.and_then(|u| w.ents.get_mut(&u)).filter(|u| u.alive) {
                        Some(u) => {
                            if u.inside.is_none() {
                                u.inside = Some(id);
                            }
                            n += 1;
                        }
                        None => {
                            other.insert(format!("{ty} (owner gone)"));
                        }
                    }
                }
                _ => {
                    other.insert(ty.to_owned());
                }
            }
        }
    }
    if !other.is_empty() {
        notes.push(format!("production orders of these kinds are not restored: {other:?}"));
    }
    n
}

/// `autofog_zones {not_opened ...}` (AutofogZones store 0x5331e0, layer 4:
/// the service list +0x34 of the zones not opened yet): the names, in the
/// list's order [U: no save seen with a zone left; the maps saved had none].
fn read_autofog(w: &mut World, save: &OrigSave) {
    let Some(no) = OrigSave::block(&save.state, "autofog_zones").and_then(|a| a.child("not_opened")) else { return };
    let names: Vec<String> = no.values().filter_map(Value::as_str).map(str::to_owned).chain(no.children().map(|c| c.name.clone())).collect();
    let known: Vec<String> = w.script.data.autofog.iter().map(|(id, _)| id.clone()).collect();
    w.script.autofog_closed = known.into_iter().filter(|k| names.iter().any(|n| n.eq_ignore_ascii_case(k))).collect();
    w.script.autofog_cursor = 0;
}

/// `musicstorer {playlist NAME {pausemin} {pausemax} {playposi} {songs ...}}`:
/// the mission music playlist (`main_music`) and the ambience are asked for
/// again, as the scripts asked for them; the position in the playlist is
/// not kept by m2's music player [U].
fn read_music(w: &mut World, save: &OrigSave) {
    let Some(m) = OrigSave::block(&save.state, "musicstorer") else { return };
    for p in m.children().filter(|c| c.name == "playlist") {
        let songs: Vec<String> = p.child("songs").map(|s| s.values().filter_map(Value::as_str).filter(|s| !s.is_empty()).map(|s| if s.contains('.') { s.to_owned() } else { format!("{s}.mp3") }).collect()).unwrap_or_default();
        if songs.is_empty() {
            continue;
        }
        match p.value(0).and_then(Value::as_str) {
            Some("main_music") => {
                let (a, b) = (f(p, "pausemin").unwrap_or(0.0) as f32, f(p, "pausemax").unwrap_or(0.0) as f32);
                w.script.music_now = Some((songs.clone(), a, b));
                w.events.push(super::Event::Music { tracks: songs, pause_min: a, pause_max: b });
            }
            Some("ambience") => {
                w.script.ambient_now = Some(songs[0].clone());
                w.events.push(super::Event::Ambient(songs[0].clone()))
            }
            _ => {}
        }
    }
}

fn read_research(w: &mut World, save: &OrigSave) {
    for x in save.mission.nodes().filter(|n| n.name == "extenders") {
        let (Some(id), Some(lab)) = (x.value(0).and_then(Value::as_i64), quoted(x, "laboratory")) else { continue };
        if !w.ents.contains_key(&(id as Id)) {
            continue;
        }
        for i in lab.children().filter(|c| c.name.eq_ignore_ascii_case("inventedinvention")) {
            if let Some(name) = i.value(0).and_then(Value::as_str) {
                w.invent_at(id as Id, name);
            }
        }
    }
}

/// `game_statistic {stat_record {kingdom {kingdomdescriptor K}} {days_count}
/// {money_count} {player_heroes} {enemy_heroes} {player_buildings}
/// {enemy_buildings} {monsters} {loseFlag}}` (record writer 0x675690:
/// money +0x14, player_heroes +0x18, enemy_heroes +0x1c, monsters +0x20,
/// player_buildings +0x24, enemy_buildings +0x28, loseFlag +0x2c).
fn read_stats(w: &World, save: &OrigSave) -> Vec<(usize, crate::stats::KingdomStats)> {
    let mut out = Vec::new();
    let Some(g) = OrigSave::block(&save.state, "game_statistic") else { return out };
    for r in g.children().filter(|c| c.name.eq_ignore_ascii_case("stat_record")) {
        let Some(k) = r.child("kingdom").and_then(|k| text(k, "kingdomdescriptor")).and_then(|n| w.kingdoms.find(n)) else { continue };
        let n = |key: &str| num(r, key).unwrap_or(0.0);
        out.push((
            k,
            crate::stats::KingdomStats {
                days: n("days_count") as i32,
                money: n("money_count") as f32,
                own_heroes: n("player_heroes") as u32,
                enemy_heroes: n("enemy_heroes") as u32,
                monsters: n("monsters") as u32,
                own_buildings: n("player_buildings") as u32,
                enemy_buildings: n("enemy_buildings") as u32,
            },
        ));
    }
    out
}

/// A `{thread ...}` of `trigger.script_threads`: its `eval` frames (node
/// index, then the frame's flags and, for a command that suspends the
/// thread, its state) and its `data` stack.
struct ThreadNode {
    evals: Vec<Vec<f64>>,
    strings: Vec<String>,
    ints: Vec<f64>,
    /// `{context 1 0x<id>}`: the entity an `entity.for_each` body runs
    /// for (origwrite.rs synth_thread) [R].
    context: Vec<u32>,
}

impl ThreadNode {
    fn parse(n: &Node) -> ThreadNode {
        let mut t = ThreadNode { evals: Vec::new(), strings: Vec::new(), ints: Vec::new(), context: Vec::new() };
        for c in n.children() {
            match c.name.as_str() {
                "eval" => t.evals.push(c.values().filter_map(Value::as_f64).collect()),
                "data" => match c.value(0).and_then(Value::as_str) {
                    Some("string") => t.strings.push(c.value(1).and_then(Value::as_str).unwrap_or("").to_owned()),
                    Some("int") | Some("float") => t.ints.extend(c.value(1).and_then(Value::as_f64)),
                    _ => {}
                },
                "context" => {
                    let id = |v: &Value| v.as_i64().map(|i| i as u32).or_else(|| u32::from_str_radix(v.as_str()?.trim_start_matches("0x"), 16).ok());
                    t.context.extend(c.values().skip(1).filter_map(id));
                }
                _ => {}
            }
        }
        t
    }
    /// Frames of commands that suspend (five values: node, flags, state).
    fn suspended(&self) -> usize {
        self.evals.iter().filter(|e| e.len() >= 5).count()
    }
}

/// Is `c` a command that suspends a thread (a delay or a message box)?
pub(super) fn suspends(c: &m2_game::mission::Cmd) -> bool {
    use m2_game::mission::Cmd;
    matches!(c, Cmd::Delay(_) | Cmd::DelayDays(_)) || matches!(c, Cmd::Action(a) if a.name == "message box")
}

/// The running script threads (`trigger.script_threads`, eStack load
/// script.dll 0x100166a0 via eInstance::Load 0x10017a50, scene
/// 0x100d64e0). The list pushes a frame for each command after the
/// current one (last first), and the frames of `delay` / `delay_days`
/// carry a fifth value even unstarted, as does the current command's
/// frame (orignodes.rs) [O]: so a thread waiting on the i-th suspending
/// command of a list with S of them has S - i five-valued frames
/// [S: three saves, mission_start at its message box and at its second
/// `delay_days`, 4houses and 5houses at their message boxes]. The owner is
/// the list whose command there matches the data stack (a box's title and
/// message, a delay's length).
fn read_threads(w: &mut World, save: &OrigSave, notes: &mut Vec<String>) -> Vec<SavedThread> {
    use m2_game::mission::Cmd;
    let mut out = Vec::new();
    let Some(st) = OrigSave::block(&save.state, "trigger.script_threads") else { return out };
    let Some(inh) = st.child("inherited") else { return out };
    // The thread nodes' text, in order, for writing them back.
    let tree = m2_origsave::edit::Tree::parse(&save.texts[2]);
    let spans: Vec<&m2_origsave::edit::Span> = tree
        .nodes
        .iter()
        .find(|n| n.head == "trigger.script_threads")
        .and_then(|n| n.child("inherited"))
        .map(|i| i.children.iter().filter(|c| c.head == "thread").collect())
        .unwrap_or_default();
    let script = w.mission.script.clone();
    let mut lists: Vec<(String, &Vec<Cmd>, bool)> = Vec::new();
    for (i, t) in script.triggers.iter().enumerate() {
        lists.push((t.name.clone(), &t.actions, w.mission.triggers[i].on));
    }
    for (i, q) in script.quests.iter().enumerate() {
        let done = w.mission.quests[i].state != m2_game::mission::QuestState::Active;
        lists.push((q.name.clone(), &q.on_victory, done));
        lists.push((q.name.clone(), &q.on_defeat, done));
    }
    let now = w.now();
    for (k, tn) in inh.children().filter(|c| c.name == "thread").enumerate() {
        let t = ThreadNode::parse(tn);
        let s = t.suspended();
        let deep = t.evals.last().cloned().unwrap_or_default();
        // The data stack fits the command: a box's message, a delay's length.
        let fits = |c: &Cmd| match c {
            Cmd::Action(a) => a.props.str("message").is_some_and(|m| t.strings.get(1).is_some_and(|d| d.eq_ignore_ascii_case(&m))),
            Cmd::Delay(d) | Cmd::DelayDays(d) => t.ints.last().is_some_and(|v| v == d),
            _ => false,
        };
        let matches = |cmds: &Vec<Cmd>| -> Option<usize> {
            let at: Vec<usize> = cmds.iter().enumerate().filter(|(_, c)| suspends(c)).map(|(i, _)| i).collect();
            if s == 0 || at.len() < s {
                return None;
            }
            let i = at[at.len() - s];
            fits(&cmds[i]).then_some(i)
        };
        // By the atom numbers (orignodes.rs): the root frame names the
        // trigger, the deepest frame the command, also inside `if` /
        // `while` bodies.
        let by_ids = (|| {
            let root = *t.evals.first()?.first()? as u32;
            let ti = super::orignodes::trigger_roots(&script).iter().position(|r| *r == Some(root))?;
            let cmds = &script.triggers[ti].actions;
            let ids = super::orignodes::command_ids(root, cmds)?;
            let path = super::orignodes::find_path(cmds, &ids, *deep.first()? as u32)?;
            let mut list: &[Cmd] = cmds;
            for &i in &path[..path.len() - 1] {
                list = match &list[i] {
                    Cmd::If { body, .. } | Cmd::While { body, .. } | Cmd::ForEach { body, .. } => body,
                    _ => return None,
                };
            }
            let c = &list[*path.last()?];
            (suspends(c) && fits(c)).then_some((ti, path))
        })();
        let pick = by_ids.or_else(|| {
            let found: Vec<(usize, usize)> = lists.iter().enumerate().filter_map(|(li, l)| matches(l.1).map(|i| (li, i))).collect();
            found.iter().find(|(li, _)| lists[*li].2).or(found.first()).copied().map(|(li, i)| (li, vec![i]))
        });
        let Some((li, path)) = pick else {
            notes.push(format!("script thread {k} (frames {:?}) matches no action list: not restored", t.evals.iter().map(|e| e[0] as i64).collect::<Vec<_>>()));
            continue;
        };
        let (owner, cmds) = (lists[li].0.clone(), Arc::new(lists[li].1.clone()));
        let mut list: &[Cmd] = &cmds;
        for &j in &path[..path.len() - 1] {
            if let Cmd::If { body, .. } | Cmd::While { body, .. } | Cmd::ForEach { body, .. } = &list[j] {
                list = body;
            }
        }
        let i = *path.last().unwrap();
        // The entity of each `entity.for_each` on the way, from `{context}`
        // (0xffff once the body deleted it, so no entity) [R: one level].
        // The save keeps none of the entities still to come, so the loaded
        // loop ends with this one [R list; I that the game's does too].
        let fors = {
            let mut l: &[Cmd] = &cmds;
            let mut n = 0;
            for &j in &path[..path.len() - 1] {
                if let Cmd::ForEach { .. } = &l[j] {
                    n += 1;
                }
                if let Cmd::If { body, .. } | Cmd::While { body, .. } | Cmd::ForEach { body, .. } = &l[j] {
                    l = body;
                }
            }
            n
        };
        if fors != t.context.len() {
            notes.push(format!("script thread {k} of {owner}: inside {fors} entity.for_each with context {:?}: not restored", t.context));
            continue;
        }
        let subjects: Vec<(u32, Vec<u32>)> = t.context.iter().map(|&id| (id, Vec::new())).collect();
        let resume = |w: &mut World, until: i64, waiting: bool| {
            if path.len() == 1 {
                w.mission.resume(cmds.clone(), owner.clone(), i + 1, until, waiting);
            } else {
                w.mission.resume_path_in(cmds.clone(), owner.clone(), &path, &subjects, until, waiting);
            }
        };
        // The state of the suspending command (the frame's fifth value).
        let state = deep.get(4).copied().unwrap_or(0.0);
        match &list[i] {
            Cmd::Action(a) => {
                let title = a.props.str("title").unwrap_or_default();
                let msg = a.props.str("message").unwrap_or_default();
                let pic = a.props.str("picture").unwrap_or_default();
                w.script.boxes.push((title, msg, pic));
                resume(w, now, true);
            }
            Cmd::DelayDays(d) => {
                // State = days already counted [S: 1 of 2 two days after it
                // started]; the rest end on day changes from the next one.
                let left = (*d as i64 - state.max(0.0) as i64).max(1);
                let n = w.mission.day_waits().len();
                resume(w, 0, false);
                if w.mission.day_waits().len() > n {
                    let day = w.days.day as i64 + left;
                    w.mission.set_last_wait_day(day);
                }
            }
            Cmd::Delay(d) => {
                // State = seconds already waited [S: `delay 90` at 17.528 in
                // a game quick save].
                let left = (*d as f64 - state.max(0.0)).max(0.0);
                resume(w, now + (left * 1000.0).round() as i64, false);
            }
            _ => {}
        }
        // A template thread stands in for later ones of its list only at
        // the top level.
        if let (Some(sp), 1) = (spans.get(k), path.len()) {
            out.push(SavedThread { owner, index: i, text: save.texts[2][sp.start..=sp.end].to_vec() });
        }
    }
    out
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
                // The emotion (EmotionsManager Load 0x4ed9b0).
                if let Some(m) = e.unit.as_ref().and_then(|u| u.emotions.as_ref()) {
                    let saved = quoted(n, ".emotiocons").and_then(|b| b.child("emotion")).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("");
                    assert_eq!(m.cur.map_or("", |i| super::super::emotion::NAMES[i as usize]), saved, "{id:#x} emotion");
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
            // Items: every inventory entry is in the unit's item list.
            for x in save.mission.nodes().filter(|n| n.name == "extenders") {
                let (Some(id), Some(all)) = (x.value(0).and_then(Value::as_i64), quoted(x, "m2inventory").and_then(|i| i.child("allitems"))) else { continue };
                let Some(e) = w.ents.get(&(id as Id)) else { continue };
                assert_eq!(e.fighter.items.len(), all.children().count(), "{id:#x} items {:?}", e.fighter.items);
            }
            // Script threads: every saved thread found its action list or
            // is named in the notes.
            let saved = OrigSave::block(&save.state, "trigger.script_threads").and_then(|t| t.child("inherited")).map(|i| i.children().count()).unwrap_or(0);
            let lost = l.notes.iter().filter(|n| n.starts_with("script thread ")).count();
            assert_eq!(l.template.threads.len() + lost, saved, "threads {:?}", l.template.threads.iter().map(|t| (&t.owner, t.index)).collect::<Vec<_>>());
            assert!(w.mission.threads.len() >= l.template.threads.len());
            eprintln!("threads {:?}, stats {:?}", l.template.threads.iter().map(|t| (&t.owner, t.index)).collect::<Vec<_>>(), l.stats);
            eprintln!("{dir}: {} entities, {heroes} heroes, notes: {:?}", w.ents.len(), l.notes);
            for _ in 0..400 {
                w.quant(super::super::TICK_MS);
            }
            assert!(w.now() > save.quant().unwrap());
        }
    }
}
