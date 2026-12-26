//! The mission's triggers and quests (`m2_game::mission`), run against the
//! world: [`MissionWorld`] for the terms and actions the world can answer.
//!
//! Terms: Arrival (player units, tagged entities, entity models, any unit in
//! a zone), Annihilation (tagged, all tagged), Building exist, Building
//! upgrade, Tags count, Check health, Check player gold, Counter (days in
//! m2-game, raw here). Every term and action of the install's missions is
//! carried out (docs/missions.md §4-5): orders through `orders`, the script
//! state (locks, links, autofog, cut-scenes) in `mstate`. Anything else is
//! reported once as unsupported (`Event::Unsupported`).

use m2_game::mission::run::{Mission, MissionEvent, MissionWorld};
use m2_game::mission::{compare, Action, Props, QuestState, Term};
use m2_game::tasks::geom::disc_point;
use m2_sdl::Node;
use m2_sim::loco::V2;
use m2_sim::num::Lcg;

use super::mstate::ScriptFx;
use super::{ai, Event, Id, Kind, World, LONG_DAY};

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

pub(crate) fn has_tag(e: &super::Ent, tag: &str) -> bool {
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
            return self.w.script_player().or_else(|| self.w.kingdoms.find("player"));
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
                let raws: Vec<String> = p.list("units").into_iter().chain(p.list("unit")).collect();
                self.w
                    .ents
                    .values()
                    .filter(|e| e.alive && ok_k(e) && in_zone(e.pos, z) && (raws.is_empty() || raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r) || e.has_class(r))))
                    .map(|e| e.id)
                    .collect()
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
            // A building def goes down as a building (a lair, a spawner),
            // anything else as a unit [I: eSpawn makes whatever the def is].
            let vfs = self.w.vfs.clone();
            let building = self.w.defs.get(&vfs, &raw).is_some_and(|d| d.is_building());
            let id = if building { self.w.spawn_building_at(&raw, at, V2::new(1.0, 0.0), kingdom) } else { self.w.spawn_unit_at(&raw, at, kingdom, None) };
            if let Some(id) = id {
                if let Some(e) = self.w.ents.get_mut(&id) {
                    if let Some(t) = &tag {
                        e.tags.push(t.clone());
                    }
                    // A spawned def with a spawner extender (08_exp_03's
                    // `null_spawner`, then given programs by "Set spawn
                    // prog") runs it like a map building's [I].
                    if let Some((l, g)) = e.def.spawner.clone() {
                        e.spawner = Some(m2_game::buildings::spawn::exec::SpawnerExtender::new(&l, &g));
                        e.spawner_on = true;
                    }
                }
            }
        }
        true
    }

    /// The cut-scene mode for `secs` (StartCSS 0x5516f0; one at a time).
    /// StartCSS (0x5516f0; nothing while one plays, state 1 or 2):
    /// `{m2SetGameSpeed 1}{m2ClipCam 0}{m2GlobalHealthLock 1}{m2FadeOut
    /// <m2CSSFadeTime>}` and the GUI hidden, shuttered and locked (0x551630).
    /// Returns false when a cinematic is already on.
    fn cinematic(&mut self, name: &str, secs: f32) -> bool {
        if self.w.script.cinematic.is_some() {
            return false;
        }
        let start = self.w.now();
        let until = start + (secs.max(0.0) as f64 * 1000.0) as i64;
        self.w.script.cinematic = Some(super::mstate::Cinematic { name: name.to_owned(), until, start, skipping: false });
        self.w.clock.stack.clear();
        self.w.clock.speed = 1.0;
        // Hiding the GUI (StartCSS's 0x551630) refreshes the entity card
        // (0x5d9540 from 0x623aad), whose tax counters' first sync pushes
        // their captions into the local kingdom (`Kingdom::sync_hud_caps`)
        // [R caps-tp-42012: 0x551630 -> 0x5d9540 -> batch 0x7b4250 ->
        // SetIndex 0x7b41a0 -> 0x7b3d40 -> 0x7b3820 -> listener 0x5d9430
        // "25$" / "10$" in the first StartCSS's quant; FinishCSS and later
        // castle-card openings fire nothing. caps-s3-44428 (single_03, no
        // cut-scene): no fire in 100 s with the castle card opened twice].
        self.w.sync_hud_caps();
        true
    }

    /// Entities with `tag_key`'s tag, filtered by `raw_key`'s defs when given.
    fn tagged_raw(&self, p: &Props, tag_key: &str, raw_key: &str) -> Vec<Id> {
        let raws = p.list(raw_key);
        let Some(tag) = p.str(tag_key).filter(|t| !t.is_empty()) else { return Vec::new() };
        self.w
            .ents
            .values()
            .filter(|e| e.alive && has_tag(e, &tag) && (raws.is_empty() || raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r) || e.has_class(r))))
            .map(|e| e.id)
            .collect()
    }

    /// `Attack entity`: by zone, AttackEntityInZone on the zone circle with
    /// r and 1.25 r (0x4c7d10 / 0x4c7e30); by raw or tag, attacker i takes
    /// target i mod n (0x682ae0) [O; the target order: I, nearest first].
    fn attack(&mut self, p: &Props) {
        use super::orders::{give, Order};
        let attackers = self.tagged_raw(p, "attacker_tag", "attacker_raw");
        let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
        let zone = self.zone(p, "attacking_zone");
        if ty == "zone" {
            let Some(z) = zone else { return };
            for id in attackers {
                give(self.w, id, Order::AttackZone { center: z.center, internal: z.radius, external: z.radius * 1.25 });
            }
            return;
        }
        let mut targets: Vec<Id> = if ty == "raw" {
            let k = p.str("attacking_kingdom").and_then(|k| self.kingdom(&k));
            let raws = p.list("attacking_raw");
            self.w.ents.values().filter(|e| ai::attackable(e) && (k.is_none() || e.kingdom == k) && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r) || e.has_class(r))).map(|e| e.id).collect()
        } else {
            self.tagged_raw(p, "attacking_tag", "attacking_raw").into_iter().filter(|t| self.w.ents.get(t).is_some_and(ai::attackable)).collect()
        };
        if let Some(z) = zone {
            targets.retain(|t| self.w.ents.get(t).is_some_and(|e| in_zone(e.pos, z)));
        }
        if targets.is_empty() || attackers.is_empty() {
            return;
        }
        let from = self.w.ents[&attackers[0]].pos;
        targets.sort_by(|a, b| {
            let (pa, pb) = (self.w.ents[a].pos, self.w.ents[b].pos);
            super::nav::dist(pa, from).total_cmp(&super::nav::dist(pb, from)).then(a.cmp(b))
        });
        for (i, id) in attackers.into_iter().enumerate() {
            give(self.w, id, Order::Attack { target: targets[i % targets.len()] });
        }
    }

    /// `Protect entity`: each protector protects the nearest protected
    /// entity (0x6815.. loop above 0x4c7f20) with the radius [O].
    fn protect(&mut self, p: &Props) {
        use super::orders::{give, Order};
        let radius = p.num("protect_radius").unwrap_or(20.0) as f32;
        let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
        let zone = self.zone(p, "protected_zone");
        let protected: Vec<Id> = if ty == "raw" {
            let k = p.str("protected_kingdom").and_then(|k| self.kingdom(&k));
            let raws = p.list("protected_raw");
            self.w.ents.values().filter(|e| e.alive && (k.is_none() || e.kingdom == k) && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r) || e.has_class(r))).map(|e| e.id).collect()
        } else {
            self.tagged(&p.str("protected_tag").unwrap_or_default()).into_iter().filter(|t| self.w.ents.get(t).is_some_and(|e| e.alive)).collect()
        };
        let protected: Vec<Id> = protected.into_iter().filter(|t| zone.is_none_or(|z| self.w.ents.get(t).is_some_and(|e| in_zone(e.pos, z)))).collect();
        for id in self.tagged_raw(p, "protector_tag", "protector_raw") {
            let from = self.w.ents[&id].pos;
            let target = protected
                .iter()
                .filter(|t| **t != id)
                .min_by(|a, b| super::nav::dist(self.w.ents[a].pos, from).total_cmp(&super::nav::dist(self.w.ents[b].pos, from)).then(a.cmp(b)))
                .copied();
            if let Some(target) = target {
                give(self.w, id, Order::Protect { target, radius });
            }
        }
    }

    /// SC_SetSpawnProg / SC_SetRndSpawnProg (0x6b9aa0 script subject,
    /// 0x6b9b70 tag, 0x6ba6a0 raw) [O]: the targets, only those inside `Zone`
    /// when it names a zone. Each gets a `spawner_extender` if it has none
    /// (0x6b9a50). Then both lists are set (0x689dd0 local, 0x68a340
    /// global), even to an empty name when the property is missing; each set
    /// drops the old executors (timers, spawned units, first wave). The random
    /// variant (0x6bbc40) draws per entity, `(r >> 8) % n` on the synced
    /// randomizer, local first, and leaves a side with an empty list as it was.
    fn set_spawn_prog(&mut self, p: &Props, subject: Option<u32>, random: bool) {
        let local = p.str("spawn_prog").unwrap_or_default();
        let global = p.str("global_prog").unwrap_or_default();
        let zone = self.zone(p, "zone");
        let mut ids = self.targets(p, subject);
        if let Some(z) = zone {
            ids.retain(|id| self.w.ents.get(id).is_some_and(|e| in_zone(e.pos, z)));
        }
        for id in ids {
            let mut pick = |s: &str| -> Option<String> {
                if !random {
                    return Some(s.to_owned());
                }
                let v: Vec<&str> = s.split_whitespace().collect();
                if v.is_empty() {
                    return None;
                }
                let r = (self.w.rng.next_raw() >> 8) as usize % v.len();
                Some(v[r].to_owned())
            };
            let (l, g) = (pick(&local), pick(&global));
            if let Some(e) = self.w.ents.get_mut(&id) {
                let sp = e.spawner.get_or_insert_with(|| m2_game::buildings::spawn::exec::SpawnerExtender::new("", ""));
                if let Some(l) = l {
                    sp.local_names = l;
                    sp.locals.clear();
                }
                if let Some(g) = g {
                    sp.global_names = g;
                    sp.globals.clear();
                }
            }
        }
    }
}

impl MissionWorld for Adapter<'_> {
    fn randomization(&self) -> bool {
        self.w.randomization
    }

    fn term(&mut self, t: &Term, _subject: Option<u32>) -> Option<bool> {
        let p = &t.props;
        let w = &*self.w;
        let op = p.str("operation").unwrap_or_else(|| ">=".into());
        Some(match t.name.as_str() {
            "arrival" => {
                let observe = p.str("observe type").unwrap_or_default().to_ascii_lowercase();
                let Some(zone) = self.zone(p, "zone") else {
                    // 0x6fab70 packs true when eZones::Find finds no zone,
                    // but in the game single_01's visit_mage (an `or` with a
                    // zone-less, name-less Named entity arrival) stays
                    // unlaunched for 400 s (oracle record_quests.js) [O]; why
                    // the empty zone id is not "not found" there is [U].
                    return Some(false);
                };
                let kingdom = p.str("kingdom").and_then(|k| self.kingdom(&k));
                let inside = |e: &&super::Ent| e.alive && e.visible() && in_zone(e.pos, zone);
                let n = match observe.as_str() {
                    "player unit" => {
                        let k = kingdom.or(w.script_player());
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
                // SC_CheckHealth (0x6f7bb0): the percent rounded; == and !=
                // with a 0.05 tolerance; every tagged entity re-packs the
                // result, so the last one decides [O].
                let mut r = false;
                for e in w.ents.values().filter(|e| has_tag(e, &tag)) {
                    let pct = (e.hp as f64 / (e.max_hp as f64).max(1e-6) * 100.0).round();
                    r = match op.trim() {
                        "==" => (pct - want).abs() < 0.05,
                        "!=" => (pct - want).abs() >= 0.05,
                        _ => compare(&op, pct, want.round()),
                    };
                }
                r
            }
            "check player gold" => {
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k)).or(w.script_player());
                compare(&op, w.treasury(k) as f64, p.num("value").unwrap_or(0.0))
            }
            // raw_counter (0x7071f0 / 0x706bf0): the kingdom's living
            // entities of the defs plus those ordered at its guilds equal
            // `count`; tags_counter (0x7064c0, 0x705e00): the entities with
            // the tag (units only while alive) equal `count` [O].
            "counter" => {
                let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
                let want = p.num("count").unwrap_or(0.0);
                if ty == "tags" || ty == "tag" {
                    let tag = p.str("tag").unwrap_or_default();
                    let n = w.ents.values().filter(|e| has_tag(e, &tag) && (!e.is_unit() || e.alive)).count();
                    return Some(n as f64 == want);
                }
                let raws = p.list("raw");
                if raws.is_empty() {
                    return None;
                }
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k));
                let is = |r: &str| raws.iter().any(|x| x.eq_ignore_ascii_case(r));
                let n = w.ents.values().filter(|e| e.alive && (k.is_none() || e.kingdom == k) && is(&e.def.name)).count();
                let queued = w.ents.values().filter(|b| b.alive && (k.is_none() || b.kingdom == k)).flat_map(|b| b.hire.iter()).filter(|o| is(&o.name)).count();
                (n + queued) as f64 == want
            }
            // SC_CheckUnitLevel (tag 0x6f5e10, name 0x6f5fd0, raw 0x6f6070):
            // some matching entity has at least `level` [O].
            "check level" => {
                let want = p.num("level").unwrap_or(1.0);
                self.targets(p, _subject).iter().filter_map(|id| w.ents.get(id)).any(|e| e.alive && e.level as f64 >= want)
            }
            // SC_CheckAITaskType{All,Any}Tag (0x6f8a30 / 0x6f8b00, count
            // 0x6f8eb0): the tagged entities (in the zone) running the task;
            // all: every one of them (and at least one), any: one [O].
            "ai task active" => {
                let tag = p.str("tag").unwrap_or_default();
                let zone = self.zone(p, "zone");
                let task = p.str("task").unwrap_or_default().to_ascii_lowercase();
                let list: Vec<&super::Ent> = w.ents.values().filter(|e| has_tag(e, &tag) && zone.is_none_or(|z| in_zone(e.pos, z))).collect();
                let pass = list.iter().filter(|e| ai_task_is(e, &task)).count();
                let all = p.str("type").is_some_and(|s| s.to_ascii_lowercase().starts_with("all"));
                !list.is_empty() && if all { pass == list.len() } else { pass > 0 }
            }
            // SC_FlagExist{Raw,Tag,Zone} (raw 0x700060; entity walk 0x700ad0, prize
            // functor 0x700a50): a
            // flag of the kingdom, of the type, worth at least `cost`, on a
            // matching entity (or in the zone) [O].
            "flag exist" => {
                let Some(k) = p.str("kingdom").and_then(|k| self.kingdom(&k)) else { return Some(false) };
                let kind = p.str("flag_type").unwrap_or_default().to_ascii_lowercase();
                let cost = p.num("cost").unwrap_or(0.0);
                let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
                let zone = self.zone(p, "zone");
                let tag = p.str("tag").unwrap_or_default();
                let raws = p.list("raw");
                w.flags.iter().filter(|f| f.kingdom == k && flag_kind_is(f.kind, &kind) && f.reward as f64 >= cost).any(|f| {
                    let t = f.target.and_then(|t| w.ents.get(&t));
                    match ty.as_str() {
                        "zone" => zone.is_some_and(|z| in_zone(f.pos, z)),
                        // The raw walk 0x700060 -> 0x700ad0 visits every entity whose
                        // raw matches, all of them when no raw is given (the eId is
                        // then invalid and the test skipped), and the functor
                        // 0x700a50 asks each for the kingdom's prize of that flag
                        // type (orders 0x429440 for attack / protect, the flag
                        // entity's own extender 0x4d0ee0 / 0x4d0ea0 for explore and
                        // fear) [O]: so with no raw any such flag counts
                        // (11_tutorial's quest "flag").
                        "raw" => raws.is_empty() || t.is_some_and(|t| raws.iter().any(|r| t.def.name.eq_ignore_ascii_case(r))),
                        _ => t.is_some_and(|t| has_tag(t, &tag)),
                    }
                })
            }
            // SC_InventionExist{Raw,Tag} (0x6f17e0 / 0x6f18c0, functor
            // 0x6f1bd0): some matching building of the kingdom has the
            // invention in its own lab [O].
            "invention exist" => {
                let Some(k) = p.str("kingdom").and_then(|k| self.kingdom(&k)) else { return Some(false) };
                let inv = p.str("invention").unwrap_or_default();
                let inv = inv.trim();
                self.targets(p, _subject)
                    .iter()
                    .filter_map(|id| w.ents.get(id))
                    .any(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k) && (w.invented_at(e.id, inv) || w.invented_at(e.id, &inv.replace(' ', "_"))))
            }
            // SC_PalyerSpellCasted (0x703f00..0x704180): the last spell cast
            // (event 0x6ddd29) is this one; never reset [O].
            "player spell casted" => {
                let s = p.str("spell").unwrap_or_default();
                w.script.last_spell.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&s))
            }
            _ => return None,
        })
    }

    fn action(&mut self, a: &Action, subject: Option<u32>) -> bool {
        let p = &a.props;
        match a.name.as_str() {
            "play ambient" => {
                if let Some(s) = p.str("ambient") {
                    self.w.script.ambient_now = Some(s.clone());
                    self.w.events.push(Event::Ambient(s));
                }
            }
            // type action: sc_play_action_music (0x6e8120); fallback or
            // none: sc_play_fallback_music (0x6e8490).
            "play music" if p.str("type").is_some_and(|t| t.eq_ignore_ascii_case("action")) => {
                if let Some(track) = p.list("music").into_iter().next() {
                    let fade_in = p.num("fade_in").unwrap_or(0.0) as f32;
                    let fade_out = p.num("fade_out").unwrap_or(0.0) as f32;
                    self.w.events.push(Event::MusicAction { track, fade_in, fade_out });
                }
            }
            "play music" => {
                let tracks = p.list("music");
                let pause_min = p.num("pause_min").unwrap_or(20.0) as f32;
                let pause_max = p.num("pause_max").unwrap_or(40.0) as f32;
                self.w.script.music_now = Some((tracks.clone(), pause_min, pause_max));
                self.w.events.push(Event::Music { tracks, pause_min, pause_max });
            }
            // SC_MessageBox (0x6ea810): GAME_MSG (M2MessageBox, queued by
            // 0x5de410) for the local player's kingdom with the title, the
            // text and the picture; closing it runs CloseM2MsgBox [O].
            "message box" => {
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k));
                if k.is_some() && k == self.w.player {
                    let message = p.str("message").unwrap_or_default();
                    let title = p.str("title").unwrap_or_default();
                    // 0x6ea810: a `Video` takes the picture's place.
                    let picture = match p.str("video").filter(|v| !v.is_empty()) {
                        Some(v) => format!("{}{v}", super::VIDEO_PICTURE),
                        None => p.str("picture").unwrap_or_default(),
                    };
                    let waits = !self.w.script.multiplayer;
                    if waits {
                        self.w.script.boxes.push((title.clone(), message.clone(), picture.clone()));
                    }
                    self.w.events.push(Event::MessageBox { title, message, picture, waits });
                }
            }
            // eAtom_show_advisor 0x6e73c0 → 0x6e6da0: the same GAME_MSG box
            // as Message box (0x5de4d0 → queue 0x5de410), shown unless the
            // kingdom is found and is not the local player's; with
            // `pause_script` the script is suspended until the box's close
            // event 0x6ddd35 names it (0x6e7010 sets +0x2d) [O].
            "show advisor" => {
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k));
                if k.is_none() || k == self.w.player {
                    let message = p.str("message").unwrap_or_default();
                    let title = p.str("title").unwrap_or_default();
                    let picture = p.str("picture").unwrap_or_default();
                    let waits = p.flag("pause_script") && !self.w.script.multiplayer;
                    if waits {
                        self.w.script.boxes.push((title.clone(), message.clone(), picture.clone()));
                    }
                    self.w.events.push(Event::MessageBox { title, message, picture, waits });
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
                // 0x4c7c30: a golem GoSafetyBuildingTask order into the
                // lair (the game's ogre walks in and waits there until its
                // waypoint order, record_ogre.js) [O][R].
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        e.home = Some(home);
                    }
                    super::orders::give(self.w, id, super::orders::Order::GoSafety { building: home });
                }
            }
            "change player gold" | "player.change_gold" | "add gold" => {
                let gold = p.num("gold").or_else(|| p.num("value")).unwrap_or(0.0) as f32;
                let k = p.str("kingdom").and_then(|k| self.kingdom(&k)).or(self.w.script_player());
                if let Some((ki, k)) = k.and_then(|ki| self.w.kingdoms.list.get_mut(ki).map(|k| (ki, k))) {
                    let _ = m2_game::economy::treasure::Keeper::add(k, m2_game::economy::treasure::Kind::Money, gold);
                    self.w.events.push(super::Event::Gold { kingdom: ki, amount: gold });
                }
            }
            "change fraction" => {
                let Some(k) = p.str("new_kingdom").and_then(|k| self.kingdom(&k)) else { return true };
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        e.kingdom = Some(k);
                        self.w.events.push(super::Event::KingdomChanged { id, kingdom: k });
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
            // Orders (golem strategy): AI/Tasks/Utils/Functional.cpp, `orders`.
            "waypoint" => {
                let Some(path) = p.str("path") else { return true };
                let mode = super::orders::waypoint_mode(&p.str("mode").unwrap_or_default());
                for id in self.targets(p, subject) {
                    super::orders::give(self.w, id, super::orders::Order::Waypoint { path: path.clone(), mode });
                }
            }
            "attack entity" => self.attack(p),
            "protect entity" => self.protect(p),
            // eAtom_sc_everyday_behaviour_* (0x6a1670 / 0x6a1920 / 0x6a1a00):
            // SetStrategy(1), back to the unit's own life [O].
            "update behaviour" => {
                for id in self.targets(p, subject) {
                    self.w.script.orders.remove(&id);
                    if let Some(b) = self.w.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.behaviour.as_mut()) {
                        if b.current_strategy != m2_game::behaviour::ids::Strategy::Everyday {
                            b.new_strategy = m2_game::behaviour::ids::Strategy::Everyday;
                            b.has_order = false;
                        }
                    }
                }
            }
            // SC_Eperience: LevelExt::AddXP(count) with its level-ups (0x56a460) [O].
            "experience" => {
                let xp = p.num("count").unwrap_or(0.0) as f32;
                for id in self.targets(p, subject) {
                    self.w.add_experience(id, xp);
                }
            }
            // SC_HealthLock (0x6c7680): lock sets Health +0x2d, unlock clears
            // it; a locked health ignores every change [O].
            "health lock" => {
                let lock = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("unlock"));
                for id in self.targets(p, subject) {
                    if lock {
                        self.w.script.health_locked.insert(id);
                    } else {
                        self.w.script.health_locked.remove(&id);
                    }
                }
            }
            // SC_UnitPerk (0x6a44d0): PerkExt::Add 0x66dfc0 / Remove 0x66d9f0 [O].
            "unit perk" => {
                let Some(perk) = p.str("perk") else { return true };
                let add = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("remove"));
                let now = self.w.now();
                let db = self.w.defs.perks.clone();
                for id in self.targets(p, subject) {
                    if let Some(e) = self.w.ents.get_mut(&id) {
                        if add {
                            e.fighter.perks.add(&db, &perk, now);
                        } else {
                            e.fighter.perks.list.retain(|a| !a.name.eq_ignore_ascii_case(&perk));
                        }
                        e.fighter.refresh_cache(&db);
                    }
                }
            }
            // SC_UnitAction (0x6b0830): ActionManager add 0x70d110 / remove
            // 0x70c900 [O]. The port switches the def's action on or off;
            // an action the def does not list is kept aside.
            "unit action" => {
                let Some(act) = p.str("action") else { return true };
                let add = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("remove"));
                for id in self.targets(p, subject) {
                    let Some(e) = self.w.ents.get_mut(&id) else { continue };
                    match e.def.actions.iter().position(|a| a.name.eq_ignore_ascii_case(&act)) {
                        Some(i) if i < e.fighter.active.len() => e.fighter.active[i] = add,
                        _ => self.w.script.given.entry(id).or_default().push(format!("action {act}")),
                    }
                }
            }
            // SC_UnitArtefact (0x6ac4e0 / 0x6ab920): add = 0x47c530 (make
            // the artefact by name 0x47c3a0, AddItem 0x6483c0, Activate
            // vt+0x28 puts its perk on), remove = 0x47c5a0 (0x648930 by
            // name). SC_UnitElixir (0x6a9f80): mode 0 makes the elixir by
            // name (0x6a7950) and AddItem, mode 1 removes it by name
            // (0x6a7800). Only units with an M2Inventory take them [O].
            "unit artefact" | "unit elixir" => {
                let key = if a.name == "unit artefact" { "artefact" } else { "elixir" };
                let items = p.list(key);
                let add = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("remove"));
                let db = self.w.defs.perk_items.clone();
                for id in self.targets(p, subject) {
                    if self.w.ents.get(&id).is_none_or(|e| e.unit.is_none()) {
                        continue;
                    }
                    for it in &items {
                        if add {
                            match db.item(it) {
                                Some(item) => self.w.give_item(id, item),
                                None => self.w.script.given.entry(id).or_default().push(format!("{key} {it}")),
                            }
                        } else {
                            self.w.remove_item_named(id, it);
                        }
                    }
                }
            }
            // SC_Pocket (0x6c25f0): the unit goes into the nearest
            // `in_logovo` lair and comes out of a random `out_logovo` one
            // [I: the teleport steps were not fully read].
            "pocket" => {
                let out = p.str("out_logovo_tag").filter(|t| !t.eq_ignore_ascii_case("null"));
                let Some(out) = out else { return true };
                let lairs: Vec<Id> = self.tagged(&out).into_iter().filter(|l| self.w.ents.get(l).is_some_and(|e| e.alive)).collect();
                if lairs.is_empty() {
                    return true;
                }
                for id in self.targets(p, subject) {
                    let l = lairs[draw(&mut self.w.rng, lairs.len())];
                    let at = self.w.ents.get(&l).map(|b| b.approach.or(b.door).unwrap_or(b.pos));
                    if let (Some(at), Some(e)) = (at, self.w.ents.get_mut(&id)) {
                        e.pos = at;
                        if let Some(u) = e.unit.as_mut() {
                            u.motion.cur = None;
                        }
                    }
                }
            }
            // SC_CastSpell (core 0x6ddf20): the spell's effects for the
            // current player at each tagged entity, a random zone of the
            // list, or the script entity; no mana or gold [O].
            "cast spell" => {
                let Some(s) = p.str("spell").and_then(|n| self.w.spells.get(&n).cloned()) else { return true };
                let Some(k) = self.w.script_player() else { return true };
                let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
                let at: Vec<(V2, Option<Id>)> = match ty.as_str() {
                    "zone" | "zones" => {
                        let zs: Vec<_> = p.list("zone").iter().filter_map(|z| self.w.zones.get(z.as_str()).copied()).collect();
                        if zs.is_empty() {
                            Vec::new()
                        } else {
                            vec![(zs[draw(&mut self.w.rng, zs.len())].center, None)]
                        }
                    }
                    _ => self.targets(p, subject).into_iter().filter_map(|id| self.w.ents.get(&id).filter(|e| e.alive).map(|e| (e.pos, Some(id)))).collect(),
                };
                for (pos, picked) in at {
                    let targets = self.w.spell_targets(k, &s, pos, picked);
                    self.w.cast_effects(k, &s, pos, &targets);
                }
            }
            // eAtom_SC_Regal_Artefact (0x6dd0c0): RegalList add (at most 50)
            // or remove [O].
            "player.regal_artefact" => {
                let (Some(k), Some(art)) = (p.str("kingdom").and_then(|k| self.kingdom(&k)), p.str("artefact")) else { return true };
                let add = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("remove"));
                let l = self.w.script.regal.entry(k).or_default();
                if add {
                    if !l.iter().any(|x| x.eq_ignore_ascii_case(&art)) && l.len() < 50 {
                        l.push(art);
                    }
                } else {
                    l.retain(|x| !x.eq_ignore_ascii_case(&art));
                }
            }
            // SC_LinkZone (0x6cae20): the zones move with the first tagged
            // entity (the "zone_linker" extender) [O; following: I].
            "link zone" => {
                let Some(e) = self.targets(p, subject).into_iter().next() else { return true };
                for z in p.list("zone") {
                    self.w.script.zone_links.insert(z, e);
                }
            }
            // SC_LinkFx (0x6cca00): an effect on a bone; presentation only.
            "link fx" => {
                let fx = p.str("fx").unwrap_or_default();
                let bone = p.str("bone").unwrap_or_else(|| "root".into());
                let add = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("remove"));
                for id in self.targets(p, subject) {
                    self.w.events.push(Event::Script(ScriptFx::LinkFx { entity: id, fx: fx.clone(), bone: bone.clone(), add }));
                }
            }
            // gui.lock_item (0x6dc330): interface buttons locked or unlocked.
            "gui.lock_item" => {
                let buttons = p.list("button");
                let lock = !p.str("mode").is_some_and(|m| m.eq_ignore_ascii_case("unlock"));
                for b in &buttons {
                    if lock {
                        self.w.script.gui_locked.insert(b.clone());
                    } else {
                        self.w.script.gui_locked.remove(b);
                    }
                }
                self.w.events.push(Event::Script(ScriptFx::GuiLock { buttons, lock }));
            }
            // entity.spawn "name": an effect entity at the script entity.
            "entity.spawn" => {
                let name = a.args.first().and_then(|v| v.as_str()).map(str::to_owned).or_else(|| p.str("name")).unwrap_or_default();
                let at = subject.and_then(|s| self.w.ents.get(&s)).map(|e| e.pos).or_else(|| self.w.script_player().map(|k| self.w.caster_point(k))).unwrap_or(V2::new(0.0, 0.0));
                self.w.events.push(Event::Script(ScriptFx::SpawnFx { name, at }));
            }
            // entity.delete: xEntity::Delete of the script entity [O].
            "entity.delete" => {
                for id in subject.into_iter().chain(self.targets(p, None).into_iter().filter(|_| p.str("type").is_some())) {
                    self.w.kill(id, None);
                }
            }
            // SC_FogOfWar (zones 0x6915c0, tag 0x6910c0): open the zones (their
            // circle) or each tagged entity's visor disc for the kingdom and
            // its allies, for good (OpenZone 0x59c920) [O].
            "fog of war" => {
                let Some(k) = p.str("kingdom").and_then(|k| self.kingdom(&k)) else { return true };
                let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
                if ty == "tag" || ty == "name" {
                    let discs: Vec<(V2, f32)> = self
                        .tagged(&p.str("tag").unwrap_or_default())
                        .into_iter()
                        .filter_map(|id| self.w.ents.get(&id))
                        .filter_map(|e| e.visor.filter(|v| !v.disabled).map(|v| (e.pos, v.radius)))
                        .collect();
                    for (at, r) in discs {
                        self.w.open_fog(k, at, r);
                    }
                } else {
                    for z in p.list("zone") {
                        if let Some(z) = self.w.zones.get(z.as_str()).copied() {
                            self.w.open_fog(k, z.center, z.radius);
                        }
                    }
                }
            }
            // SC_LinkedCameraTrajectory (0x6943e0): the first matching entity
            // carries the camera along the trajectory; the game goes into
            // the cut-scene mode (StartCSS 0x5516f0: HUD hidden, input locked,
            // speed 1, every health locked) until it ends [O].
            "camera.linked_trajectory" => {
                let trajectory = p.str("trajectory").unwrap_or_default();
                let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
                let entity = if ty == "raw" {
                    let raws = p.list("entities");
                    self.w.ents.values().find(|e| e.alive && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r))).map(|e| e.id)
                } else {
                    self.targets(p, subject).into_iter().next()
                };
                let keys = self.w.script.trajectories.get(&trajectory.to_ascii_lowercase()).cloned().unwrap_or_default();
                // LinkedCameraPlayer::Start (0x5506f0) restarts the camera
                // and calls StartCSS, which does nothing while one plays.
                self.cinematic(&format!("camera {trajectory}"), super::mstate::keys_len(&keys));
                self.w.events.push(Event::Script(ScriptFx::Camera { trajectory, entity, keys }));
            }
            // A cut-scene's camera keys (played by `css.play`).
            "css.play" | "camera.trajectory" | "branch" => {}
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

    /// The days counter's deadline (0x677a90 sends 0x6ad085 there), or a
    /// day from now while it restarts.
    fn next_day_ms(&self, now: i64) -> i64 {
        match self.w.days.deadline {
            0 => now + (LONG_DAY as f64 * 1000.0) as i64,
            d => d.max(now),
        }
    }

    /// `entity/css/NAME.def`: `{css <commands>}`; its camera keys go to the
    /// screen and the cut-scene mode lasts as long as they do.
    fn css_commands(&mut self, name: &str) -> Option<Vec<m2_game::mission::Cmd>> {
        let path = format!("entity/css/{}.def", name.trim().to_ascii_lowercase());
        let doc = self.w.vfs.read(&path).ok().and_then(|b| m2_sdl::parse(&b).ok())?;
        let css = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("css"))?;
        // Camera keys at the top or in a `branch` (the cut-scene's parallel
        // thread: in the install it only ever holds a camera.trajectory).
        let keys: Vec<_> = css
            .children()
            .flat_map(|c| if c.name.eq_ignore_ascii_case("branch") { c.children().collect::<Vec<_>>() } else { vec![c] })
            .filter(|c| c.name.eq_ignore_ascii_case("camera.trajectory"))
            .flat_map(super::mstate::camera_keys)
            .collect();
        let len = super::mstate::keys_len(&keys);
        self.cinematic(&format!("css {name}"), len);
        self.w.events.push(Event::Script(ScriptFx::CutScene { name: name.to_owned(), keys }));
        m2_game::mission::parse_commands(Some(css)).ok()
    }

    /// SC_MessageBox atom 0x6ea810: while a cut-scene plays the box waits
    /// (suspended, not shown) [O].
    fn holds(&mut self, a: &Action) -> bool {
        let fading = self.w.now() < self.w.script.fade_until;
        a.name == "message box" && (self.w.script.cinematic.is_some() || fading) && !self.w.script.multiplayer
    }

    /// 0x6ea810: a box for the local player suspends the script until the
    /// player closes it, outside multiplayer; a box for another kingdom
    /// shows nothing and goes on [O].
    fn waits_for_player(&mut self, a: &Action) -> bool {
        if self.w.script.multiplayer {
            return false;
        }
        if a.name == "show advisor" {
            let k = a.props.str("kingdom").and_then(|k| self.kingdom(&k));
            return a.props.flag("pause_script") && (k.is_none() || k == self.w.player);
        }
        if a.name != "message box" {
            return false;
        }
        // No kingdom: the box is not shown and nothing waits (0x654bb0
        // finds no player).
        let k = a.props.str("kingdom").and_then(|k| self.kingdom(&k));
        k.is_some() && k == self.w.player
    }

    fn is_player_kingdom(&self, name: &str) -> bool {
        let k = self.kingdom(name);
        k.is_some() && k == self.w.player
    }
}

/// AITaskType checkers (0x6f93e0): protect → ProtectEntityTask, sleep →
/// SleepTask, aggressive → the strategy's attack mode [O; names I].
fn ai_task_is(e: &super::Ent, task: &str) -> bool {
    use m2_game::behaviour::ids::TaskKind as K;
    let Some(u) = e.unit.as_ref() else { return false };
    let cur = u.task.as_ref().map(|t| t.kind);
    match task {
        "protect" | "protect_entity" => cur == Some(K::ProtectEntity),
        "sleep" => cur == Some(K::Sleep),
        _ => u.task.as_ref().is_some_and(|t| t.fight.is_some()) || cur == Some(K::AttackEntity) || cur == Some(K::AttackEntityInZone),
    }
}

/// SC_FlagType: `attack`, `protect`, `fear`, `explore`.
fn flag_kind_is(k: m2_game::targets::flags::FlagKind, s: &str) -> bool {
    use m2_game::targets::flags::FlagKind as F;
    matches!((k, s), (F::Attack, "attack") | (F::Protect, "protect") | (F::Fear, "fear") | (F::Explore, "explore"))
}

/// Terms the mission runner answers itself (`m2_game::mission::run`).
const RUNNER_TERMS: &[&str] = &["mission start", "autolaunch", "randomization", "trigger complete", "quest complete", "random"];
/// Actions the mission runner carries out itself.
const RUNNER_ACTIONS: &[&str] = &["update trigger", "update quest", "win mission", "lose mission"];

/// Every term and action of the mission's script, tried once against this
/// world: the names the world does not know (for the install test that
/// runs every mission).
pub fn coverage(w: &mut World) -> Vec<String> {
    use m2_game::mission::{Cmd, Cond};
    fn conds<'a>(c: &'a Cond, out: &mut Vec<&'a Term>) {
        match c {
            Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| conds(c, out)),
            Cond::Not(c) => conds(c, out),
            Cond::Term(t) => out.push(t),
            _ => {}
        }
    }
    fn cmds<'a>(l: &'a [Cmd], ts: &mut Vec<&'a Term>, acts: &mut Vec<&'a Action>) {
        for c in l {
            match c {
                Cmd::If { cond, body } | Cmd::While { cond, body } => {
                    conds(cond, ts);
                    cmds(body, ts, acts);
                }
                Cmd::ForEach { body, .. } | Cmd::Rnd(body) => cmds(body, ts, acts),
                Cmd::Action(a) => acts.push(a),
                _ => {}
            }
        }
    }
    let script = w.mission.script.clone();
    let (mut ts, mut acts) = (Vec::new(), Vec::new());
    for t in &script.triggers {
        conds(&t.cond, &mut ts);
        cmds(&t.actions, &mut ts, &mut acts);
    }
    for q in &script.quests {
        for c in [&q.launch, &q.victory, &q.defeat] {
            conds(c, &mut ts);
        }
        cmds(&q.on_victory, &mut ts, &mut acts);
        cmds(&q.on_defeat, &mut ts, &mut acts);
    }
    let mut missing = Vec::new();
    let mut ad = Adapter { w };
    for t in ts {
        let days = t.name == "counter" && t.props.str("type").is_some_and(|s| s.eq_ignore_ascii_case("days"));
        if !RUNNER_TERMS.contains(&t.name.as_str()) && !days && ad.term(t, None).is_none() {
            missing.push(format!("term {}", t.name));
        }
    }
    for a in acts {
        if !RUNNER_ACTIONS.contains(&a.name.as_str()) && !ad.action(a, None) {
            missing.push(format!("action {}", a.name));
        }
    }
    missing.sort();
    missing.dedup();
    missing
}
#[cfg(test)]
mod tests {
    use super::counts_as_built;

    /// A script's Spawn of a building def puts down a building, with its
    /// spawner (08_exp_03's `null_spawner`), not a unit.
    #[test]
    fn install_script_spawns_buildings() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = crate::world::World::load(std::sync::Arc::new(vfs), "map/single_missions/single_01", 0.0, 1).unwrap();
        let z = crate::world::Zone { center: m2_sim::loco::V2::new(40.0, 40.0), radius: 3.0 };
        w.zones.insert("probe_zone".into(), z);
        let before = w.ents.len();
        let s = |k: &str, v: &str| (k.to_owned(), Some(m2_sdl::Value::Str(v.to_owned())));
        let props = m2_game::mission::Props(vec![s("spawn type", "zone spawn"), s("zone", "probe_zone"), s("entities", "logovo_wolf")]);
        assert!(super::Adapter { w: &mut w }.spawn(&props));
        assert_eq!(w.ents.len(), before + 1);
        let e = w.ents.values().max_by_key(|e| e.id).unwrap();
        assert_eq!((e.def.name.as_str(), e.kind), ("logovo_wolf", crate::world::Kind::Building));
        assert!(e.spawner.is_some());
    }

    /// Set spawn prog (0x6b9b70 / 0x6ba6a0, 0x689dd0, 0x68a340): only the
    /// targets inside `Zone`, both lists set (a missing one emptied), old
    /// executors dropped; the random variant keeps a side with no list.
    #[test]
    fn install_set_spawn_prog_sets_both_lists_in_the_zone() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = crate::world::World::load(std::sync::Arc::new(vfs), "map/single_missions/single_01", 0.0, 1).unwrap();
        let s = |k: &str, v: &str| (k.to_owned(), Some(m2_sdl::Value::Str(v.to_owned())));
        let mut lairs = Vec::new();
        for (name, x) in [("za", 40.0), ("zb", 60.0)] {
            w.zones.insert(name.into(), crate::world::Zone { center: m2_sim::loco::V2::new(x, 40.0), radius: 3.0 });
            let props = m2_game::mission::Props(vec![s("spawn type", "zone spawn"), s("zone", name), s("entities", "logovo_wolf")]);
            assert!(super::Adapter { w: &mut w }.spawn(&props));
            let id = w.ents.values().max_by_key(|e| e.id).unwrap().id;
            let sp = w.ents.get_mut(&id).unwrap().spawner.as_mut().unwrap();
            sp.local_names = "old_local".into();
            sp.global_names = "old_global".into();
            lairs.push(id);
        }
        let names = |w: &crate::world::World, id| {
            let sp = w.ents[&id].spawner.as_ref().unwrap();
            (sp.local_names.clone(), sp.global_names.clone())
        };
        let set = m2_game::mission::Props(vec![s("type", "raw"), s("raw", "logovo_wolf"), s("zone", "za"), s("spawn_prog", "wolves")]);
        super::Adapter { w: &mut w }.set_spawn_prog(&set, None, false);
        assert_eq!(names(&w, lairs[0]), ("wolves".into(), String::new()));
        assert_eq!(names(&w, lairs[1]), ("old_local".into(), "old_global".into()));
        let rnd = m2_game::mission::Props(vec![s("type", "raw"), s("raw", "logovo_wolf"), s("zone", "zb"), s("global_prog", "a b c")]);
        super::Adapter { w: &mut w }.set_spawn_prog(&rnd, None, true);
        let (l, g) = names(&w, lairs[1]);
        assert_eq!(l, "old_local");
        assert!(["a", "b", "c"].contains(&g.as_str()), "{g}");
    }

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
