//! The mission's `"Mission start"` trigger: its action list, run in order
//! with its delays.
//!
//! Actions the world carries out: Play ambient, Play music, Message box
//! (as events for the presentation), Spawn (zone spawn), Set spawn prog
//! and Update spawner (by tag), Go safety building (the tagged unit takes
//! the tagged lair as home), Change player gold, delay and delay_days.
//! Others (Waypoint, Fog of war, quests, camera moves) are skipped. Triggers
//! with other conditions (Arrival, Annihilation, timers) are not run yet.

use m2_game::tasks::geom::disc_point;
use m2_sdl::{Node, Value};
use m2_sim::loco::V2;

use super::{Event, World, LONG_DAY};

#[derive(Debug, Clone, Default)]
pub struct Script {
    pub actions: Vec<Node>,
    pub next: usize,
    /// Game ms before which the next action waits.
    pub wait_until: i64,
    /// Quests whose victory the world checks.
    pub quests: Vec<Quest>,
}

/// An active quest with an `Annihilation` victory over a tag ("All
/// tagged"): won when no living entity carries the tag. Its
/// `victory_reaction` actions then run like trigger actions.
#[derive(Debug, Clone)]
pub struct Quest {
    pub name: String,
    pub tag: String,
    pub reaction: Vec<Node>,
    pub done: bool,
}

impl Quest {
    /// The children of `helper/quests`.
    pub fn parse(nodes: &[Node]) -> Vec<Quest> {
        let mut out = Vec::new();
        for q in nodes {
            let active = q.child("state").and_then(|s| s.value(0)).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("active"));
            let at_start = q.child("launch_condition").is_some_and(|c| c.children().any(|x| x.name.eq_ignore_ascii_case("mission start")));
            let Some(v) = q.child("victory_condition").and_then(|c| c.children().find(|x| x.name.eq_ignore_ascii_case("annihilation"))) else { continue };
            let Some(tag) = prop(v, "Tag") else { continue };
            if !(active && at_start) {
                continue;
            }
            let reaction = q.child("victory_reaction").map(|r| r.children().cloned().collect()).unwrap_or_default();
            out.push(Quest { name: q.name.clone(), tag: tag.to_owned(), reaction, done: false });
        }
        out
    }
}

/// Check the quests' victories.
pub fn quests(w: &mut World, now: i64) {
    for i in 0..w.script.quests.len() {
        if w.script.quests[i].done {
            continue;
        }
        let tag = w.script.quests[i].tag.clone();
        let tagged = w.ents.values().any(|e| e.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)));
        let alive = w.ents.values().any(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)));
        if tagged && !alive {
            w.script.quests[i].done = true;
            let reaction = w.script.quests[i].reaction.clone();
            w.events.push(Event::QuestDone(w.script.quests[i].name.clone()));
            for a in &reaction {
                act(w, a, now);
            }
        }
    }
}

fn prop<'a>(a: &'a Node, key: &str) -> Option<&'a str> {
    let p = a.child("properties")?;
    p.children().find(|c| c.name.eq_ignore_ascii_case(key))?.value(0).and_then(Value::as_str)
}

fn prop_num(a: &Node, key: &str) -> Option<f64> {
    let p = a.child("properties")?;
    let v = p.children().find(|c| c.name.eq_ignore_ascii_case(key))?.value(0)?;
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

impl Script {
    /// From the children of `helper/triggers`: the triggers whose condition
    /// is "Mission start".
    pub fn new(triggers: &[Node]) -> Script {
        let mut actions = Vec::new();
        for t in triggers {
            let start = t.child("condition").is_some_and(|c| c.children().any(|x| x.name.eq_ignore_ascii_case("mission start")));
            if start {
                if let Some(a) = t.child("actions") {
                    actions.extend(a.children().cloned());
                }
            }
        }
        Script { actions, next: 0, wait_until: 0, quests: Vec::new() }
    }
}

/// Run the actions that are due.
pub fn run(w: &mut World, now: i64) {
    while w.script.next < w.script.actions.len() && now >= w.script.wait_until {
        let a = w.script.actions[w.script.next].clone();
        w.script.next += 1;
        act(w, &a, now);
    }
}

fn tagged(w: &World, tag: &str) -> Vec<super::Id> {
    w.ents.values().filter(|e| e.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))).map(|e| e.id).collect()
}

fn act(w: &mut World, a: &Node, now: i64) {
    let name = a.name.to_ascii_lowercase();
    match name.as_str() {
        "delay" => {
            let s = a.value(0).and_then(Value::as_f64).unwrap_or(0.0);
            w.script.wait_until = now + (s * 1000.0) as i64;
        }
        "delay_days" => {
            let d = a.value(0).and_then(Value::as_f64).unwrap_or(0.0);
            w.script.wait_until = now + (d * LONG_DAY as f64 * 1000.0) as i64;
        }
        "play ambient" => {
            if let Some(s) = prop(a, "ambient") {
                w.events.push(Event::Ambient(s.to_owned()));
            }
        }
        "play music" => {
            let tracks = prop(a, "music").unwrap_or("").split_whitespace().map(str::to_owned).collect();
            let pause_min = prop_num(a, "pause_min").unwrap_or(20.0) as f32;
            let pause_max = prop_num(a, "pause_max").unwrap_or(40.0) as f32;
            w.events.push(Event::Music { tracks, pause_min, pause_max });
        }
        "message box" => {
            if let Some(m) = prop(a, "message") {
                w.events.push(Event::Message(m.to_owned()));
            }
        }
        "spawn" => {
            let count = prop_num(a, "count").unwrap_or(1.0).max(0.0) as usize;
            let Some(raw) = prop(a, "entities").map(str::to_owned) else { return };
            let Some(zone) = prop(a, "zone").and_then(|z| w.zones.get(z.trim())).copied() else { return };
            let kingdom = prop(a, "nationality").and_then(|k| w.kingdoms.find(k));
            let tag = prop(a, "tag").map(str::to_owned);
            for _ in 0..count {
                let mut p = zone.center;
                for _ in 0..8 {
                    let q = disc_point(&mut w.rng, (zone.center.x, zone.center.y), zone.radius);
                    let q = V2::new(q.0, q.1);
                    if w.walkable(q) {
                        p = q;
                        break;
                    }
                }
                if let Some(id) = w.spawn_unit_at(&raw, p, kingdom, None) {
                    if let (Some(t), Some(e)) = (&tag, w.ents.get_mut(&id)) {
                        e.tags.push(t.clone());
                    }
                }
            }
        }
        "set spawn prog" => {
            let (Some(tag), Some(progs)) = (prop(a, "tag"), prop(a, "spawn_prog")) else { return };
            // Guilds without a spawner extender in their def get one ([I]: the
            // mission sets programs on them and expects their units to appear).
            for id in tagged(w, tag) {
                if let Some(e) = w.ents.get_mut(&id) {
                    let sp = e.spawner.get_or_insert_with(|| m2_game::buildings::spawn::exec::SpawnerExtender::new("", ""));
                    sp.local_names = progs.to_owned();
                    sp.locals.clear();
                }
            }
        }
        "update spawner" => {
            let Some(tag) = prop(a, "tag") else { return };
            let on = !prop(a, "state").is_some_and(|s| s.eq_ignore_ascii_case("off"));
            for id in tagged(w, tag) {
                if let Some(e) = w.ents.get_mut(&id) {
                    e.spawner_on = on;
                }
            }
        }
        "go safety building" => {
            let (Some(tag), Some(lair)) = (prop(a, "tag"), prop(a, "logovo_tag")) else { return };
            let Some(home) = tagged(w, lair).into_iter().next() else { return };
            for id in tagged(w, tag) {
                if let Some(e) = w.ents.get_mut(&id) {
                    e.home = Some(home);
                }
            }
        }
        "change player gold" | "add gold" => {
            let gold = prop_num(a, "gold").or_else(|| prop_num(a, "value")).unwrap_or(0.0) as f32;
            let k = prop(a, "kingdom").and_then(|k| w.kingdoms.find(k)).or(w.player);
            if let Some(k) = k.and_then(|k| w.kingdoms.list.get_mut(k)) {
                let _ = m2_game::economy::treasure::Keeper::add(k, m2_game::economy::treasure::Kind::Money, gold);
            }
        }
        _ => {}
    }
}
