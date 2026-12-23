//! The mission's triggers and quests (`m2_game::mission`), run against the
//! world: [`MissionWorld`] for the terms and actions the world can answer.
//!
//! Terms: Arrival (player units, tagged entities, entity models, any unit in
//! a zone), Annihilation (tagged, all tagged), Building exist, Building
//! upgrade, Tags count, Check health, Check player gold, Counter (days in
//! m2-game, raw here). Actions: music and ambience, Message box and Show
//! Advisor (advisor messages), Spawn (zone and random zone), Set spawn prog
//! and Set rnd spawn prog, Update spawner, Go safety building, gold, Change
//! fraction, Delete entity, Diplomacy. Camera moves, fog of war, cut-scenes,
//! effects and interface locks are accepted and do nothing (the port has no
//! fog reveal or cut-scene player yet). Everything else is reported once as
//! unsupported (`Event::Unsupported`).

use m2_game::mission::run::{Mission, MissionEvent, MissionWorld};
use m2_game::mission::{compare, Action, Props, QuestState, Term};
use m2_game::tasks::geom::disc_point;
use m2_sdl::Node;
use m2_sim::loco::V2;
use m2_sim::num::Lcg;

use super::{Event, Id, Kind, World, LONG_DAY};

/// Run the mission script for this quant and turn what it reports into
/// world events.
pub fn run(w: &mut World, now: i64) {
    let mut m = std::mem::replace(&mut w.mission, Mission::new(Default::default()));
    m.quant(&mut Adapter { w }, now);
    for ev in std::mem::take(&mut m.events) {
        let title = |name: &str| m.script.quest(name).map(|i| m.script.quests[i].data.title.clone()).unwrap_or_default();
        match ev {
            MissionEvent::QuestLaunched(q) => {
                let title = title(&q);
                w.events.push(Event::Quest { name: q, title, state: None });
            }
            MissionEvent::QuestDone { name, state } => {
                let title = title(&name);
                w.events.push(Event::Quest { name, title, state: Some(state == QuestState::Victory) });
            }
            MissionEvent::End { victory } => {
                w.outcome = Some(victory);
                w.events.push(Event::MissionEnd { victory });
            }
            MissionEvent::Unsupported(what) => w.events.push(Event::Unsupported(what)),
            MissionEvent::TriggerOn(_) | MissionEvent::Console(_) => {}
        }
    }
    w.mission = m;
}

/// A uniform pick in `0..n` from the synced generator.
fn draw(rng: &mut Lcg, n: usize) -> usize {
    ((rng.unit() * n as f64) as usize).min(n.saturating_sub(1))
}

struct Adapter<'a> {
    w: &'a mut World,
}

/// Whether `Building exist` counts a building (0x6eea00, REA
/// procedure_assembly ev_9c29a7d2...): one that is not `in_build` always
/// counts, and so does one being upgraded (upgrade count +0x208 > 0,
/// 0x544400). A building under its first construction (0x544290) counts
/// only when `completely_built` is off.
fn counts_as_built(in_build: bool, upgrades: i64, completely_built: bool) -> bool {
    !in_build || upgrades > 0 || !completely_built
}

fn has_tag(e: &super::Ent, tag: &str) -> bool {
    e.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

fn in_zone(p: V2, z: super::Zone) -> bool {
    let (dx, dy) = (p.x - z.center.x, p.y - z.center.y);
    dx * dx + dy * dy <= z.radius * z.radius
}

impl Adapter<'_> {
    fn kingdom(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        if name.eq_ignore_ascii_case("player") {
            return self.w.player.or_else(|| self.w.kingdoms.find("player"));
        }
        self.w.kingdoms.find(name)
    }

    fn zone(&self, p: &Props, key: &str) -> Option<super::Zone> {
        p.str(key).and_then(|z| self.w.zones.get(z.trim()).copied())
    }

    fn tagged(&self, tag: &str) -> Vec<Id> {
        self.w.ents.values().filter(|e| has_tag(e, tag)).map(|e| e.id).collect()
    }

    /// The entities an action's `type` names: tag, zone, raw (def), script
    /// (the `entity.for_each` subject).
    fn targets(&self, p: &Props, subject: Option<u32>) -> Vec<Id> {
        let ty = p.str("type").unwrap_or_else(|| "tag".into()).to_ascii_lowercase();
        let kingdom = p.str("kingdom").and_then(|k| self.kingdom(&k));
        let ok_k = |e: &super::Ent| kingdom.is_none() || e.kingdom == kingdom;
        match ty.as_str() {
            "script" => subject.into_iter().collect(),
            "zone" | "zones" => {
                let Some(z) = self.zone(p, "zone") else { return Vec::new() };
                self.w.ents.values().filter(|e| e.alive && ok_k(e) && in_zone(e.pos, z)).map(|e| e.id).collect()
            }
            "raw" | "class" | "name" => {
                let raws: Vec<String> = p.list("raw").into_iter().chain(p.list("entities")).chain(p.list("units")).chain(p.list("unit")).collect();
                self.w.ents.values().filter(|e| e.alive && ok_k(e) && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r) || e.has_class(r))).map(|e| e.id).collect()
            }
            _ => match p.str("tag") {
                Some(t) if !t.is_empty() => self.tagged(&t),
                _ => Vec::new(),
            },
        }
    }

    fn spawn(&mut self, p: &Props) -> bool {
        let ty = p.str("spawn type").unwrap_or_default().to_ascii_lowercase();
        let zone = match ty.as_str() {
            "zone spawn" => self.zone(p, "zone"),
            "random zone" => {
                let zs: Vec<_> = p.list("zones").iter().filter_map(|z| self.w.zones.get(z.as_str()).copied()).collect();
                if zs.is_empty() {
                    None
                } else {
                    Some(zs[draw(&mut self.w.rng, zs.len())])
                }
            }
            // Effects only (no gameplay).
            "fx spawn" => return true,
            _ => return false,
        };
        let Some(zone) = zone else { return true };
        let count = p.num("count").unwrap_or(1.0).max(0.0) as usize;
        let Some(raw) = p.str("entities") else { return true };
        let kingdom = p.str("nationality").and_then(|k| self.kingdom(&k));
        let tag = p.str("tag").filter(|t| !t.is_empty());
        for _ in 0..count {
            let mut at = zone.center;
            for _ in 0..8 {
                let q = disc_point(&mut self.w.rng, (zone.center.x, zone.center.y), zone.radius);
                let q = V2::new(q.0, q.1);
                if self.w.walkable(q) {
                    at = q;
                    break;
                }
            }
            if let Some(id) = self.w.spawn_unit_at(&raw, at, kingdom, None) {
                if let (Some(t), Some(e)) = (&tag, self.w.ents.get_mut(&id)) {
                    e.tags.push(t.clone());
                }
            }
        }
        true
    }

    fn set_spawn_prog(&mut self, p: &Props, subject: Option<u32>, random: bool) {
        let mut pick = |s: String| -> String {
            let v: Vec<&str> = s.split_whitespace().collect();
            if !random || v.is_empty() {
                return s;
            }
            v[draw(&mut self.w.rng, v.len())].to_owned()
        };
        let local = p.str("spawn_prog").map(&mut pick);
        let global = p.str("global_prog").map(&mut pick);
        for id in self.targets(p, subject) {
            if let Some(e) = self.w.ents.get_mut(&id) {
                // Buildings without a spawner extender in their def get one ([I]:
                // the mission sets programs on them and expects units to appear).
                let sp = e.spawner.get_or_insert_with(|| m2_game::buildings::spawn::exec::SpawnerExtender::new("", ""));
                if let Some(l) = &local {
                    sp.local_names = l.clone();
                    sp.locals.clear();
                }
                if let Some(g) = &global {
                    sp.global_names = g.clone();
                    sp.globals.clear();
                }
            }
        }
    }
}

impl MissionWorld for Adapter<'_> {
    fn term(&mut self, t: &Term, _subject: Option<u32>) -> Option<bool> {
        let p = &t.props;
        let w = &*self.w;
        let op = p.str("operation").unwrap_or_else(|| ">=".into());
        Some(match t.name.as_str() {
            "arrival" => {
                let observe = p.str("observe type").unwrap_or_default().to_ascii_lowercase();
                let Some(zone) = self.zone(p, "zone") else {
                    // A named-entity arrival without a zone holds (0x6fab70
                    // packs true when the zone is not found).
                    return Some(observe == "named entity");
                };
                let kingdom = p.str("kingdom").and_then(|k| self.kingdom(&k));
                let inside = |e: &&super::Ent| e.alive && e.visible() && in_zone(e.pos, zone);
                let n = match observe.as_str() {
                    "player unit" => {
                        let k = kingdom.or(w.player);
                        w.ents.values().filter(inside).filter(|e| e.is_unit() && e.kingdom.is_some() && e.kingdom == k).count()
                    }
                    "tagged entity" => {
                        let tag = p.str("tag").unwrap_or_default();
                        w.ents.values().filter(inside).filter(|e| has_tag(e, &tag)).count()
                    }
                    "entity model" => {
                        let raws: Vec<String> = p.list("raw").into_iter().chain(p.list("entities")).collect();
                        w.ents.values().filter(inside).filter(|e| raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r))).count()
                    }
                    _ => w.ents.values().filter(inside).filter(|e| e.is_unit()).count(),
                };
                n as f64 >= p.num("count").unwrap_or(1.0).max(1.0)
            }
            // eAtom_SC_AllTagAnnihilation 0x6fd320: true unless a tagged
            // entity is alive; eAtom_SC_TagAnnihilation 0x6fd120: true when a
            // tagged entity is dead.
            "annihilation" => {
                let tag = p.str("tag").unwrap_or_default();
                let all = p.str("entity type").is_some_and(|s| s.eq_ignore_ascii_case("all tagged"));
                let mut tagged = w.ents.values().filter(|e| has_tag(e, &tag));
                if all {
                    !tagged.any(|e| e.alive)
                } else {
                    tagged.any(|e| !e.alive)
                }
            }
            "building exist" | "building upgrade" => {
                let kingdom = p.str("kingdom").and_then(|k| self.kingdom(&k));
                let b = p.str("building").unwrap_or_default();
                let zone = self.zone(p, "zone");
                // 0x6eea00: a named zone that is not found logs an error and
                // leaves the result false.
                if zone.is_none() && p.str("zone").is_some_and(|z| !z.is_empty()) {
                    return Some(false);
                }
                let completely = t.name == "building exist" && p.flag("completely_built");
                let level = p.num("upgrade");
                let n = w
                    .ents
                    .values()
                    .filter(|e| e.kind == Kind::Building && e.alive && e.kingdom.is_some() && (kingdom.is_none() || e.kingdom == kingdom))
                    .filter(|e| b.is_empty() || e.def.name.eq_ignore_ascii_case(&b) || e.has_class(&b))
                    .filter(|e| zone.is_none_or(|z| in_zone(e.pos, z)))
                    .filter(|e| counts_as_built(e.in_build, e.upgrade.unwrap_or(0), completely))
                    .filter(|e| level.is_none_or(|l| e.upgrade.unwrap_or(0) as f64 + 1.0 >= l))
                    .count();
                let want = p.num("count").unwrap_or(1.0);
                if t.name == "building upgrade" {
                    n as f64 >= want
                } else {
                    compare(&op, n as f64, want)
                }
            }
            "tags count" => {
                let tag = p.str("tag").unwrap_or_default();
                let n = w.ents.values().filter(|e| e.alive && has_tag(e, &tag)).count();
                compare(&op, n as f64, p.num("value").unwrap_or(0.0))
            }
            "check health" => {
                let tag = p.str("tag").unwrap_or_default();
                let want = p.num("health").unwrap_or(0.0);
                w.ents.values().filter(|e| e.alive && has_tag(e, &tag)).any(|e| compare(&op, (e.hp / e.max_hp.max(1e-6) * 100.0) as f64, want))
            }
            "check player gold" => {
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k)).or(w.player);
                compare(&op, w.treasury(k) as f64, p.num("value").unwrap_or(0.0))
            }
            "counter" => {
                // `{type raw}`: the kingdom's living entities of a def reach `count`.
                let raws = p.list("raw");
                if raws.is_empty() {
                    return None;
                }
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k));
                let n = w.ents.values().filter(|e| e.alive && (k.is_none() || e.kingdom == k) && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r))).count();
                n as f64 >= p.num("count").unwrap_or(1.0)
            }
            _ => return None,
        })
    }

    fn action(&mut self, a: &Action, subject: Option<u32>) -> bool {
        let p = &a.props;
        match a.name.as_str() {
            "play ambient" => {
                if let Some(s) = p.str("ambient") {
                    self.w.events.push(Event::Ambient(s));
                }
            }
            "play music" => {
                let tracks = p.list("music");
                let pause_min = p.num("pause_min").unwrap_or(20.0) as f32;
                let pause_max = p.num("pause_max").unwrap_or(40.0) as f32;
                self.w.events.push(Event::Music { tracks, pause_min, pause_max });
            }
            "message box" | "show advisor" => {
                // Messages for another kingdom are not the local player's.
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k));
                if k.is_none() || k == self.w.player {
                    if let Some(m) = p.str("message") {
                        self.w.events.push(Event::Message(m));
                    }
                }
            }
            "spawn" => return self.spawn(p),
            "set spawn prog" => self.set_spawn_prog(p, subject, false),
            "set rnd spawn prog" => self.set_spawn_prog(p, subject, true),
            "update spawner" => {
                let on = !p.str("state").is_some_and(|s| s.eq_ignore_ascii_case("off"));
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        e.spawner_on = on;
                    }
                }
            }
            "go safety building" => {
                let Some(lair) = p.str("logovo_tag") else { return true };
                let Some(home) = self.tagged(&lair).into_iter().next() else { return true };
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        e.home = Some(home);
                    }
                }
            }
            "change player gold" | "player.change_gold" | "add gold" => {
                let gold = p.num("gold").or_else(|| p.num("value")).unwrap_or(0.0) as f32;
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k)).or(self.w.player);
                if let Some(k) = k.and_then(|k| self.w.kingdoms.list.get_mut(k)) {
                    let _ = m2_game::economy::treasure::Keeper::add(k, m2_game::economy::treasure::Kind::Money, gold);
                }
            }
            "change fraction" => {
                let Some(k) = p.str("new_kingdom").and_then(|k| self.kingdom(&k)) else { return true };
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        e.kingdom = Some(k);
                    }
                }
            }
            "delete entity" => {
                for id in self.targets(p, subject) {
                    self.w.kill(id, None);
                }
            }
            "diplomacy" => {
                let (Some(a), Some(b)) = (p.str("first").and_then(|k| self.kingdom(&k)), p.str("second").and_then(|k| self.kingdom(&k))) else { return true };
                let war = p.str("relation").is_some_and(|r| r.eq_ignore_ascii_case("enemy") || r.eq_ignore_ascii_case("war") || r == "1");
                if a != b && a < self.w.war.len() && b < self.w.war.len() {
                    self.w.war[a][b] = war;
                    self.w.war[b][a] = war;
                }
            }
            // Presentation the port does not have yet: accepted, no effect.
            "fog of war" | "camera.linked_trajectory" | "css.play" | "entity.spawn" | "link fx" | "gui.lock_item" => {}
            _ => return false,
        }
        true
    }

    fn select(&mut self, selector: &Node) -> Vec<u32> {
        // `{selector {source step_select} {items {tag {tag X}} ...}}`.
        let mut out = Vec::new();
        if let Some(items) = selector.child("items") {
            for it in items.children() {
                if it.name.eq_ignore_ascii_case("tag") {
                    if let Some(tag) = it.child("tag").and_then(|t| t.value(0)).and_then(|v| v.as_str()) {
                        out.extend(self.tagged(tag).into_iter().filter(|id| self.w.ents.get(id).is_some_and(|e| e.alive)));
                    }
                }
            }
        }
        out
    }

    fn random(&mut self, n: u32) -> u32 {
        draw(&mut self.w.rng, n.max(1) as usize) as u32
    }

    fn day_seconds(&self) -> f64 {
        LONG_DAY as f64
    }

    fn day(&self) -> i64 {
        (self.w.now() as f64 / (LONG_DAY as f64 * 1000.0)) as i64
    }

    fn is_player_kingdom(&self, name: &str) -> bool {
        let k = self.kingdom(name);
        k.is_some() && k == self.w.player
    }
}

#[cfg(test)]
mod tests {
    use super::counts_as_built;

    #[test]
    fn building_exist_completely_built() {
        // Finished buildings and upgrades in progress always count.
        assert!(counts_as_built(false, 0, true));
        assert!(counts_as_built(true, 1, true));
        // A first construction counts only without `completely_built`.
        assert!(!counts_as_built(true, 0, true));
        assert!(counts_as_built(true, 0, false));
    }
}
