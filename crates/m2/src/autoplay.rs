//! The headless autoplayer: plays a mission like a reasonable player to
//! find crashes, hangs and quests that cannot be completed (docs/playthrough.md).
//!
//! ```text
//! m2 --headless --autoplay MISSION [--expansion N] [--minutes M] [--seed S] [--report OUT.json]
//!    [--stall-minutes M] [--no-desync] [--no-save-check]
//! m2 --playthrough [--jobs N] [--minutes M] [--out DIR] [--only TEXT]
//! ```
//!
//! The bot ([`Bot`]) only gives the commands a player can give (build,
//! recruit, upgrade, research, flags, spells, close message boxes, skip
//! cut-scenes), chosen from the world as the HUD shows it and from the
//! goals of the quest log (the victory conditions of launched quests).
//! A run checks, besides the result:
//!
//! * panics (caught, with the message and place);
//! * stalls: no quest or trigger progress for `--stall-minutes` of game
//!   time, and a clock that stops advancing (a hang of the script);
//! * script errors (references in the `.mi` to zones, quests, kingdoms or
//!   tags that do not exist) and `Event::Unsupported`;
//! * desync: a second world of the same seed fed the same commands, hashes
//!   compared every game minute;
//! * save/load: half way through, the state is saved and loaded into a
//!   third world that runs on beside the first for two game minutes with
//!   the same commands; the hashes must stay equal.
//!
//! `--playthrough` runs every mission of the install (base, campaigns and
//! the three expansions, without the movie-only intros) as child processes
//! in parallel, without windows, and writes the summary table.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::magic::Target;
use m2_game::mission::{Action, Cmd, Cond, QuestState, Term};
use m2_game::targets::flags::FlagKind;
use m2_sim::loco::V2;
use m2_vfs::{Edition, Vfs};
use serde::{Deserialize, Serialize};

use crate::world::build::Offer;
use crate::world::{self, Command, Event, Id, Kind, World};

/// Ticks between two decisions of the bot (one game second).
const THINK_TICKS: u64 = 20;
/// Hashes of the twin worlds are compared this often (one game minute).
const HASH_TICKS: u64 = 1200;
/// The save/load twin runs this long beside the first world.
const SAVE_TWIN_TICKS: u64 = 2400;

/// What one run does.
#[derive(Debug, Clone)]
pub struct Opts {
    pub minutes: u32,
    pub seed: u32,
    pub stall_minutes: u32,
    pub desync: bool,
    pub save_check: bool,
    /// Assist mode: besides the bot, the quest goals are forced (tagged
    /// targets killed, a scout put in zones to reach, the treasury topped
    /// up, inventions granted), to tell scripts that cannot be completed
    /// from a bot too weak to complete them.
    pub assist: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { minutes: 60, seed: 1, stall_minutes: 15, desync: true, save_check: true, assist: false }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuestLine {
    pub name: String,
    pub title: String,
    pub main: bool,
    /// active, won, lost, or "not launched".
    pub state: String,
    /// The victory condition, short.
    pub goal: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stall {
    /// Game seconds the stall began.
    pub from_s: f64,
    pub for_s: f64,
    pub what: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub mission: String,
    /// Played with [`Opts::assist`].
    pub assist: bool,
    pub edition: u32,
    /// win, loss, timeout, hang, panic, load-error.
    pub result: String,
    pub game_s: f64,
    pub wall_s: f64,
    pub quests_total: usize,
    pub quests_launched: usize,
    pub quests_won: usize,
    pub quests_lost: usize,
    pub triggers_total: usize,
    pub triggers_fired: usize,
    pub panic: Option<String>,
    pub stalls: Vec<Stall>,
    pub script_errors: Vec<String>,
    pub unsupported: Vec<String>,
    /// None: not checked; Some("ok") or where it went apart.
    pub desync: Option<String>,
    pub save_load: Option<String>,
    pub quests: Vec<QuestLine>,
    /// Commands the bot gave, by kind.
    pub commands: BTreeMap<String, u32>,
    /// Command kinds the world refused (a `cannot ...` message).
    pub refused: BTreeMap<String, u32>,
    pub heroes_max: usize,
    pub buildings_built: usize,
    pub hash: String,
    pub log: Vec<String>,
}

// ------------------------------------------------------------------ goals

/// Something a quest asks of the player.
#[derive(Debug, Clone, PartialEq)]
enum Goal {
    /// Kill everything with this tag.
    Kill(String),
    /// Keep the tagged entities alive (protect flags).
    Protect(String),
    /// Get a player unit into the zone.
    Reach(String),
    /// Own `count` of this building (at level `level`).
    Build { raw: String, count: u32, level: u32, zone: Option<String> },
    /// Own `count` of these heroes.
    Hire { raws: Vec<String>, count: u32 },
    /// Hold this much gold.
    Gold(f32),
    Invent(String),
    Cast(String),
    /// A flag of this kind on these targets or in a zone.
    Flag { kind: FlagKind, cost: f32, tag: String, zone: String, raws: Vec<String> },
    /// Kill units of these defs (raw counters going down).
    KillRaw(Vec<String>),
    /// A player unit of this def at this level.
    Level { raw: String, level: u32 },
}

fn kind_of(s: &str) -> FlagKind {
    let s = s.to_ascii_lowercase();
    if s.contains("prot") {
        FlagKind::Protect
    } else if s.contains("fear") {
        FlagKind::Fear
    } else if s.contains("expl") {
        FlagKind::Explore
    } else {
        FlagKind::Attack
    }
}

fn goals_of(c: &Cond, neg: bool, w: &World, depth: u32, out: &mut Vec<Goal>) {
    match c {
        Cond::True | Cond::False => {}
        Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| goals_of(c, neg, w, depth, out)),
        Cond::Not(c) => goals_of(c, !neg, w, depth, out),
        Cond::Term(t) => term_goals(t, neg ^ t.inverse, w, depth, out),
    }
}

fn term_goals(t: &Term, neg: bool, w: &World, depth: u32, out: &mut Vec<Goal>) {
    let p = &t.props;
    let player = |k: Option<String>| k.is_none_or(|k| k.eq_ignore_ascii_case("player") || w.kingdoms.find(&k) == w.player);
    match t.name.as_str() {
        "annihilation" => {
            let tag = p.str("tag").unwrap_or_default();
            if !tag.is_empty() {
                out.push(if neg { Goal::Protect(tag) } else { Goal::Kill(tag) });
            }
        }
        "arrival" if !neg => {
            let observe = p.str("observe type").unwrap_or_default().to_ascii_lowercase();
            if let Some(z) = p.str("zone").filter(|z| !z.is_empty()) {
                if observe == "tagged entity" {
                    // An escort: protect the tagged one; heroes nearby
                    // help it along.
                    if let Some(tag) = p.str("tag") {
                        out.push(Goal::Protect(tag));
                    }
                }
                out.push(Goal::Reach(z));
            }
        }
        "building exist" | "building upgrade" if !neg && player(p.str("kingdom")) => {
            if let Some(raw) = p.str("building").filter(|b| !b.is_empty()) {
                let count = p.num("count").unwrap_or(1.0).max(1.0) as u32;
                let level = p.num("upgrade").unwrap_or(0.0).max(0.0) as u32;
                let zone = p.str("zone").filter(|z| !z.is_empty());
                out.push(Goal::Build { raw, count, level, zone });
            }
        }
        // An enemy's buildings of a def gone (single_02's `destroy_boss_logos`:
        // `building exist[kingdom=enemy building=logovo_dragon count=0 operation===]`).
        "building exist" if !neg && !player(p.str("kingdom")) && p.num("count").unwrap_or(1.0) == 0.0 && p.str("operation").is_none_or(|o| o.contains("==") || o.contains('<')) => {
            if let Some(raw) = p.str("building").filter(|b| !b.is_empty()) {
                out.push(Goal::KillRaw(vec![raw]));
            }
        }
        "counter" if !neg => {
            let raws = p.list("raw");
            let ty = p.str("type").unwrap_or_default().to_ascii_lowercase();
            let want = p.num("count").unwrap_or(0.0);
            if ty == "tags" || ty == "tag" {
                if want == 0.0 {
                    if let Some(tag) = p.str("tag") {
                        out.push(Goal::Kill(tag));
                    }
                }
            } else if !raws.is_empty() {
                if player(p.str("kingdom")) && want > 0.0 {
                    out.push(Goal::Hire { raws, count: want as u32 });
                } else if want == 0.0 {
                    out.push(Goal::KillRaw(raws));
                }
            }
        }
        "tags count" if !neg => {
            let op = p.str("operation").unwrap_or_default();
            let v = p.num("value").unwrap_or(0.0);
            if op.contains('<') || (op.contains("==") && v == 0.0) {
                if let Some(tag) = p.str("tag") {
                    out.push(Goal::Kill(tag));
                }
            }
        }
        "check health" => {
            let op = p.str("operation").unwrap_or_default();
            if let Some(tag) = p.str("tag") {
                out.push(if op.contains('<') != neg { Goal::Kill(tag) } else { Goal::Protect(tag) });
            }
        }
        "check player gold" if !neg && player(p.str("kingdom")) => {
            let op = p.str("operation").unwrap_or_default();
            if op.contains('>') {
                out.push(Goal::Gold(p.num("value").unwrap_or(0.0) as f32));
            }
        }
        "check level" if !neg && player(p.str("kingdom")) => {
            if let Some(raw) = p.str("unit") {
                let level = p.num("level").unwrap_or(1.0) as u32;
                out.push(Goal::Hire { raws: vec![raw.clone()], count: 1 });
                out.push(Goal::Level { raw, level });
            }
        }
        "invention exist" if !neg && player(p.str("kingdom")) => {
            if let Some(i) = p.str("invention") {
                out.push(Goal::Invent(i));
            }
        }
        "player spell casted" if !neg => {
            if let Some(s) = p.str("spell") {
                out.push(Goal::Cast(s));
            }
        }
        "flag exist" if !neg && player(p.str("kingdom")) => out.push(Goal::Flag {
            kind: kind_of(&p.str("flag_type").unwrap_or_default()),
            cost: p.num("cost").unwrap_or(0.0) as f32,
            tag: p.str("tag").unwrap_or_default(),
            zone: p.str("zone").unwrap_or_default(),
            raws: p.list("raw"),
        }),
        "trigger complete" if depth < 4 => {
            let m = &w.mission;
            if let Some(name) = p.str("trigger") {
                if let Some(t) = m.script.triggers.iter().find(|t| t.name.eq_ignore_ascii_case(&name)) {
                    if !m.trigger_on(&t.name) {
                        goals_of(&t.cond, neg, w, depth + 1, out);
                    }
                }
            }
        }
        "quest complete" if depth < 4 => {
            let m = &w.mission;
            if let Some(name) = p.str("quest") {
                if let Some(i) = m.script.quest(&name) {
                    if m.quests[i].state == QuestState::Active {
                        goals_of(&m.script.quests[i].victory, neg, w, depth + 1, out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// A condition written short for the report.
fn cond_text(c: &Cond) -> String {
    match c {
        Cond::True => "true".into(),
        Cond::False => "false".into(),
        Cond::And(v) => format!("and({})", v.iter().map(cond_text).collect::<Vec<_>>().join(", ")),
        Cond::Or(v) => format!("or({})", v.iter().map(cond_text).collect::<Vec<_>>().join(", ")),
        Cond::Not(c) => format!("not {}", cond_text(c)),
        Cond::Term(t) => {
            let props: Vec<String> = t.props.0.iter().filter(|(k, _)| !k.is_empty()).map(|(k, _)| format!("{k}={}", t.props.str(k).unwrap_or_default())).collect();
            format!("{}{}[{}]", if t.inverse { "!" } else { "" }, t.name, props.join(" "))
        }
    }
}

// -------------------------------------------------------------- the bot

/// A reasonable player.
#[derive(Default)]
pub struct Bot {
    turn: u64,
    /// Next game ms each spell may be tried again.
    spell_next: BTreeMap<String, i64>,
    /// Game ms of the last flag on each target / spot key.
    flagged: BTreeMap<String, i64>,
    /// Failed placements per raw (skip for a while).
    place_fail: BTreeMap<String, u64>,
    /// Flags first seen without heroes (game ms), for raising.
    flag_seen: BTreeMap<Id, i64>,
}

fn d2(a: V2, b: V2) -> f32 {
    (a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)
}

impl Bot {
    pub fn new() -> Bot {
        Bot::default()
    }

    /// The commands of this turn.
    pub fn think(&mut self, w: &mut World) -> Vec<Command> {
        self.turn += 1;
        let mut out = Vec::new();
        // The interface first: message boxes and cut-scenes.
        if w.mission.messages_open() > 0 || !w.script.boxes.is_empty() {
            out.push(Command::CloseMessage);
        }
        if w.script.cinematic.as_ref().is_some_and(|c| !c.skipping) {
            out.push(Command::SkipCinematic);
        }
        let Some(k) = w.player else { return out };
        let mut goals = self.goals(w);
        prerequisite_goals(w, k, &mut goals);
        let heroes = Self::heroes(w, k).len();
        // Saving up: for a gold goal, and, once there are a few heroes and
        // something to fight, for bounties (a player keeps money for flags).
        let fights = goals.iter().any(|g| matches!(g, Goal::Kill(_) | Goal::KillRaw(_) | Goal::Reach(_) | Goal::Protect(_)));
        // A gold goal is saved for only once half of it is there: a
        // 35,000 goal held back from the start froze the bot (32_robin_must_die,
        // exp02_02); until then the town grows and pays taxes.
        let treasury = w.treasury(Some(k));
        let flag_purse = if heroes >= 3 { 400.0 } else { 0.0 };
        let mut reserve = goals
            .iter()
            .filter_map(|g| if let Goal::Gold(v) = g { Some(if treasury >= *v * 0.5 { *v } else { v.min(1000.0) }) } else { None })
            .fold(if heroes >= 4 && fights { 700.0f32 } else { flag_purse }, f32::max);
        let castle = w.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| (e.id, e.pos));
        // A quest building (or its upgrade) that waits only on money is
        // saved for, for at most two minutes per step.
        if let Some(c) = castle {
            if let Some(cost) = self.quest_saving(w, k, c.0, &goals) {
                reserve = reserve.max(cost);
            }
        }
        let spare = |w: &World| w.treasury(Some(k)) - reserve;
        let guilds = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && self.sells_heroes(w, e.id)).count();
        // An opening: a hero guild and heroes before anything else.
        if spare(w) > 0.0 {
            let econ: Option<Command> = if guilds == 0 {
                // When no hero guild is on sale yet (11_tutorial's guilds wait
                // on quests through the mission's `quest_helper`), the quest
                // buildings and the rest that are come first; the bot never
                // waits on a building the castle does not offer.
                castle.and_then(|c| self.build(w, k, c, &goals, true).or_else(|| self.build(w, k, c, &goals, false)))
            } else {
                let quest_upgrade = if goals.iter().any(|g| matches!(g, Goal::Build { level, .. } if *level > 0)) { self.upgrade(w, k, &goals, true) } else { None };
                let quest_upgrade = quest_upgrade.or_else(|| self.research(w, k, &goals).filter(|c| matches!(c, Command::Invent { invention, .. } if goals.iter().any(|g| matches!(g, Goal::Invent(i) if i.replace(' ', "_").eq_ignore_ascii_case(&invention.replace(' ', "_")))))));
                quest_upgrade.or_else(|| match self.turn % 4 {
                    0 | 2 => self.recruit(w, k, &goals).or_else(|| castle.and_then(|c| self.build(w, k, c, &goals, false))),
                    1 => castle.and_then(|c| self.build(w, k, c, &goals, false)).or_else(|| self.recruit(w, k, &goals)),
                    _ if heroes >= 4 => self.upgrade(w, k, &goals, false).or_else(|| self.research(w, k, &goals)),
                    _ => self.recruit(w, k, &goals),
                })
            };
            out.extend(econ);
        }
        // Flags once there are heroes to take them, at most one open
        // flag per two heroes (and two more).
        let open = w.flags.iter().filter(|f| f.kingdom == k).count();
        if heroes >= 2 && open < 2 + heroes / 2 && self.turn % 2 == 0 {
            if let Some(c) = self.quest_flags(w, k, &goals).or_else(|| if self.turn % 4 == 0 { self.defence_flags(w, k).or_else(|| self.lair_flags(w, k, castle.map(|c| c.1))) } else { None }) {
                out.push(c);
            }
        }
        // A bounty nobody takes is raised.
        if heroes >= 2 && self.turn % 5 == 0 {
            out.extend(self.raise(w, k));
        }
        if self.turn % 3 == 0 && heroes > 0 {
            out.extend(self.spell(w, k, &goals));
        }
        out
    }

    fn raise(&mut self, w: &World, k: usize) -> Option<Command> {
        let now = w.now();
        let t = w.treasury(Some(k));
        if t < 400.0 {
            return None;
        }
        let f = w
            .flags
            .iter()
            .filter(|f| f.kingdom == k && f.heroes.is_empty() && f.reward < 3000.0)
            .filter(|f| *self.flag_seen.entry(f.id).or_insert(now) + 60_000 <= now)
            .min_by(|a, b| a.reward.total_cmp(&b.reward).then(a.id.cmp(&b.id)))?;
        let by = (t * 0.3).min(500.0).trunc();
        self.flag_seen.insert(f.id, now);
        Some(Command::RaiseFlag { flag: f.id, by })
    }

    /// The goals of the quest log: victory conditions of launched active
    /// quests, then launch conditions of quests not launched yet.
    fn goals(&self, w: &World) -> Vec<Goal> {
        quest_goals(w, true)
    }
}

/// A quest building the castle does not offer yet: its shop
/// prerequisites (`buildings market_1`, inventions) become goals too.
fn prerequisite_goals(w: &World, k: usize, goals: &mut Vec<Goal>) {
    let Some(castle) = w.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")) else { return };
    let Some(shop) = w.shops.by_entity(&castle.def.name) else { return };
    let mut extra = Vec::new();
    for g in goals.iter() {
        let Goal::Build { raw, .. } = g else { continue };
        for c in shop.list(CommodityType::Buildings) {
            let CommodityKind::Building { entity, prerequisites, .. } = &c.kind else { continue };
            if !entity.eq_ignore_ascii_case(raw) || w.prerequisites_met(k, Some(castle.id), prerequisites) {
                continue;
            }
            for b in &prerequisites.buildings {
                let (name, level) = world::build::split_level(b);
                extra.push(Goal::Build { raw: name.to_owned(), count: 1, level: level.unwrap_or(0).max(0) as u32, zone: None });
            }
            for i in &prerequisites.inventions {
                extra.push(Goal::Invent(i.clone()));
            }
        }
    }
    for e in extra {
        if !goals.contains(&e) {
            goals.push(e);
        }
    }
}

/// The goals of the quest log (see [`Bot::goals`]).
fn quest_goals(w: &World, launch: bool) -> Vec<Goal> {
    {
        let m = &w.mission;
        let mut out = Vec::new();
        for (i, q) in m.script.quests.iter().enumerate() {
            let r = &m.quests[i];
            if r.state != QuestState::Active || r.disabled {
                continue;
            }
            if r.launched {
                goals_of(&q.victory, false, w, 0, &mut out);
                // What the defeat condition must not see (pp13's
                // `defend_smithy`: annihilation of the smithy) is guarded.
                goals_of(&q.defeat, true, w, 0, &mut out);
            }
        }
        for (i, q) in m.script.quests.iter().enumerate() {
            let r = &m.quests[i];
            if launch && r.state == QuestState::Active && !r.disabled && !r.launched {
                goals_of(&q.launch, false, w, 0, &mut out);
            }
        }
        out
    }
}

impl Bot {
    fn tagged(w: &World, tag: &str) -> Vec<Id> {
        w.ents.values().filter(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))).map(|e| e.id).collect()
    }

    fn reward(w: &World, k: usize, kind: FlagKind, min: f32) -> f32 {
        let base = w.flag_cost(kind).max(min).max(100.0);
        let t = w.treasury(Some(k));
        let share = if kind == FlagKind::Explore { 0.15 } else { 0.4 };
        (base.max((t * share).min(1500.0))).min(t).trunc()
    }

    /// A point on the way from `from` to `to` that the kingdom has explored
    /// (explore flags go on explored land).
    fn explored_toward(w: &World, k: usize, from: V2, to: V2) -> Option<V2> {
        let fog = |p: V2| w.fog.as_ref().is_some_and(|f| f.fogged(k, p.x, p.y));
        if !fog(to) {
            return Some(to);
        }
        let mut best = None;
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            let p = V2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            if !fog(p) {
                best = Some(p);
            }
        }
        best
    }

    fn has_flag(w: &World, k: usize, target: Option<Id>, at: V2, kind: FlagKind) -> bool {
        w.flags.iter().any(|f| f.kingdom == k && f.kind == kind && (target.is_some() && f.target == target || target.is_none() && d2(f.pos, at) < 15.0 * 15.0))
    }

    fn heroes(w: &World, k: usize) -> Vec<Id> {
        w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.is_unit() && e.has_class("hero")).map(|e| e.id).collect()
    }

    /// Flags for the quest goals: attack on targets to kill, protect on
    /// those to keep, explore on zones to reach.
    fn quest_flags(&mut self, w: &World, k: usize, goals: &[Goal]) -> Option<Command> {
        let now = w.now();
        let home = w.caster_point(k);
        for g in goals {
            match g {
                Goal::Kill(tag) | Goal::Protect(tag) => {
                    let kind = if matches!(g, Goal::Kill(_)) { FlagKind::Attack } else { FlagKind::Protect };
                    let mut ids = Self::tagged(w, tag);
                    ids.sort_by(|a, b| d2(w.ents[a].pos, home).total_cmp(&d2(w.ents[b].pos, home)));
                    for id in ids.into_iter().take(4) {
                        let e = &w.ents[&id];
                        if Self::has_flag(w, k, Some(id), e.pos, kind) {
                            continue;
                        }
                        if kind == FlagKind::Attack && !Self::beatable_by(w, k, id, 2.0) {
                            continue;
                        }
                        let enemy = world::ai::at_war(w, Some(k), e.kingdom);
                        if (kind == FlagKind::Attack) != enemy {
                            // Not attackable (neutral, or our own): go and look.
                            if kind == FlagKind::Attack {
                                if let Some(c) = self.explore_at(w, k, home, e.pos, &format!("x{id}")) {
                                    return Some(c);
                                }
                            }
                            continue;
                        }
                        let key = format!("{kind:?}{id}");
                        if self.flagged.get(&key).is_some_and(|t| now - t < 30_000) {
                            continue;
                        }
                        let reward = Self::reward(w, k, kind, 0.0);
                        if w.treasury(Some(k)) < reward || reward < 100.0 {
                            return None;
                        }
                        self.flagged.insert(key, now);
                        return Some(Command::Flag { kind: kind as u8, x: e.pos.x, y: e.pos.y, target: Some(id), reward });
                    }
                }
                Goal::KillRaw(raws) => {
                    let id = w
                        .ents
                        .values()
                        .filter(|e| e.alive && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r)) && world::ai::at_war(w, Some(k), e.kingdom) && Self::beatable_by(w, k, e.id, 2.0))
                        .filter(|e| !Self::has_flag(w, k, Some(e.id), e.pos, FlagKind::Attack))
                        .min_by(|a, b| d2(a.pos, home).total_cmp(&d2(b.pos, home)))
                        .map(|e| (e.id, e.pos));
                    if let Some((id, pos)) = id {
                        let reward = Self::reward(w, k, FlagKind::Attack, 0.0);
                        let key = format!("a{id}");
                        if w.treasury(Some(k)) >= reward && reward >= 100.0 && !self.flagged.get(&key).is_some_and(|t| now - t < 30_000) {
                            self.flagged.insert(key, now);
                            return Some(Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(id), reward });
                        }
                    }
                }
                Goal::Build { zone: Some(zone), .. } => {
                    let Some(z) = w.zones.get(zone).copied() else { continue };
                    if w.fog.as_ref().is_some_and(|f| f.fogged(k, z.center.x, z.center.y)) {
                        if let Some(c) = self.explore_at(w, k, home, z.center, zone) {
                            return Some(c);
                        }
                    }
                }
                Goal::Reach(zone) => {
                    let Some(z) = w.zones.get(zone).copied() else { continue };
                    let k_units = w.ents.values().any(|e| e.alive && e.is_unit() && e.kingdom == Some(k) && d2(e.pos, z.center) <= z.radius * z.radius);
                    if k_units {
                        continue;
                    }
                    if let Some(c) = self.explore_at(w, k, home, z.center, zone) {
                        return Some(c);
                    }
                }
                Goal::Flag { kind, cost, tag, zone, raws } => {
                    let target = if !tag.is_empty() {
                        Self::tagged(w, tag).first().copied()
                    } else if !raws.is_empty() {
                        w.ents.values().find(|e| e.alive && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r))).map(|e| e.id)
                    } else {
                        None
                    };
                    let at = target.map(|t| w.ents[&t].pos).or_else(|| w.zones.get(zone).map(|z| z.center));
                    // A flag of any place (raw term with no raw): an explore or
                    // fear flag at home.
                    let at = at.or_else(|| (tag.is_empty() && zone.is_empty() && raws.is_empty() && matches!(kind, FlagKind::Explore | FlagKind::Fear)).then_some(home));
                    let Some(at) = at else { continue };
                    if Self::has_flag(w, k, target, at, *kind) {
                        continue;
                    }
                    let key = format!("f{zone}{tag}");
                    if self.flagged.get(&key).is_some_and(|t| now - t < 20_000) {
                        continue;
                    }
                    let reward = Self::reward(w, k, *kind, *cost);
                    if w.treasury(Some(k)) < reward {
                        continue;
                    }
                    self.flagged.insert(key, now);
                    let at = if matches!(kind, FlagKind::Explore | FlagKind::Fear) { Self::explored_toward(w, k, home, at).unwrap_or(at) } else { at };
                    return Some(Command::Flag { kind: *kind as u8, x: at.x, y: at.y, target: target.filter(|_| matches!(kind, FlagKind::Attack | FlagKind::Protect)), reward });
                }
                _ => {}
            }
        }
        None
    }

    fn explore_at(&mut self, w: &World, k: usize, home: V2, to: V2, key: &str) -> Option<Command> {
        let now = w.now();
        let key = format!("e{key}");
        if self.flagged.get(&key).is_some_and(|t| now - t < 60_000) {
            return None;
        }
        let at = Self::explored_toward(w, k, home, to)?;
        if Self::has_flag(w, k, None, at, FlagKind::Explore) {
            return None;
        }
        let reward = Self::reward(w, k, FlagKind::Explore, 0.0);
        if w.treasury(Some(k)) < reward || reward < 100.0 {
            return None;
        }
        self.flagged.insert(key, now);
        Some(Command::Flag { kind: FlagKind::Explore as u8, x: at.x, y: at.y, target: None, reward })
    }

    /// Lairs and enemy buildings near the castle get attack flags once
    /// there are heroes; otherwise explore flags at the edge of the fog.
    fn lair_flags(&mut self, w: &World, k: usize, home: Option<V2>) -> Option<Command> {
        let home = home?;
        let heroes = Self::heroes(w, k).len();
        if heroes < 2 {
            return None;
        }
        let now = w.now();
        let fog = |p: V2| w.fog.as_ref().is_some_and(|f| f.fogged(k, p.x, p.y));
        let target = w
            .ents
            .values()
            .filter(|e| e.alive && e.kind == Kind::Building && e.spawner.is_some() && !fog(e.pos) && world::ai::at_war(w, Some(k), e.kingdom) && Self::beatable(w, k, e.id))
            .filter(|e| !Self::has_flag(w, k, Some(e.id), e.pos, FlagKind::Attack))
            .min_by(|a, b| d2(a.pos, home).total_cmp(&d2(b.pos, home)).then(a.id.cmp(&b.id)))
            .map(|e| (e.id, e.pos));
        if let Some((id, pos)) = target {
            let reward = Self::reward(w, k, FlagKind::Attack, 0.0);
            let key = format!("l{id}");
            if reward >= 100.0 && w.treasury(Some(k)) >= reward && !self.flagged.get(&key).is_some_and(|t| now - t < 60_000) {
                self.flagged.insert(key, now);
                return Some(Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(id), reward });
            }
        }
        // Explore: a direction that turns with the turn count.
        let ang = (self.turn as f32) * 2.399;
        let r = 60.0 + (self.turn % 7) as f32 * 25.0;
        let to = V2::new(home.x + r * ang.cos(), home.y + r * ang.sin());
        if w.clip_world[2] > w.clip_world[0] && (to.x < w.clip_world[0] || to.x > w.clip_world[2] || to.y < w.clip_world[1] || to.y > w.clip_world[3]) {
            return None;
        }
        if !fog(to) {
            return None;
        }
        self.explore_at(w, k, home, to, &format!("r{}", self.turn % 13))
    }

    /// Whether the kingdom's heroes can take `target` on: a unit at most
    /// four levels above the best hero and with at most twice their summed
    /// health; a building (lairs included) with at most four times their
    /// summed health. A player sees both on the target's card.
    fn beatable(w: &World, k: usize, target: Id) -> bool {
        Self::beatable_by(w, k, target, 1.0)
    }

    /// [`Self::beatable`] with the margins scaled by `m` (quest targets get
    /// twice the margin: the mission is not won without them).
    fn beatable_by(w: &World, k: usize, target: Id, m: f32) -> bool {
        let Some(t) = w.ents.get(&target) else { return false };
        let heroes = Self::heroes(w, k);
        let best = heroes.iter().map(|h| w.ents[h].level).max().unwrap_or(0);
        let hp: f32 = heroes.iter().map(|h| w.ents[h].max_hp).sum();
        if t.kind == Kind::Building {
            // A lair is as strong as the units it keeps around it.
            t.hp <= hp * 4.0 * m
                && w.ents.values().filter(|u| u.alive && u.is_unit() && u.home == Some(target)).all(|u| u.level as f32 <= best as f32 + 4.0 * m && u.max_hp <= hp * 2.0 * m)
        } else {
            t.level as f32 <= best as f32 + 4.0 * m && t.max_hp <= hp * 2.0 * m
        }
    }

    /// Bounties on enemy units close to the town (what a player does when
    /// monsters walk in): the nearest beatable one within 30 m of an own
    /// building, a small reward.
    fn defence_flags(&mut self, w: &World, k: usize) -> Option<Command> {
        let now = w.now();
        let own: Vec<V2> = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building).map(|e| e.pos).collect();
        let near = |p: V2| own.iter().map(|b| d2(*b, p)).fold(f32::MAX, f32::min);
        let (id, pos) = w
            .ents
            .values()
            .filter(|e| e.alive && e.is_unit() && e.visible() && world::ai::at_war(w, Some(k), e.kingdom) && near(e.pos) < 30.0 * 30.0)
            .filter(|e| !w.fog.as_ref().is_some_and(|f| f.fogged(k, e.pos.x, e.pos.y)))
            .filter(|e| !Self::has_flag(w, k, Some(e.id), e.pos, FlagKind::Attack) && Self::beatable(w, k, e.id))
            .min_by(|a, b| near(a.pos).total_cmp(&near(b.pos)).then(a.id.cmp(&b.id)))
            .map(|e| (e.id, e.pos))?;
        let key = format!("d{id}");
        if self.flagged.get(&key).is_some_and(|t| now - t < 30_000) {
            return None;
        }
        let t = w.treasury(Some(k));
        let reward = w.flag_cost(FlagKind::Attack).max(100.0).max((t * 0.15).min(400.0)).trunc();
        if t < reward + 100.0 {
            return None;
        }
        self.flagged.insert(key, now);
        Some(Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(id), reward })
    }

    /// The cost to save for: the cheapest quest building (or quest
    /// upgrade) the castle or building would sell but for the money, for
    /// two minutes per step.
    fn quest_saving(&mut self, w: &World, k: usize, castle: Id, goals: &[Goal]) -> Option<f32> {
        let now = w.now();
        let t = w.treasury(Some(k));
        let mut best: Option<(f32, String)> = None;
        for g in goals {
            let Goal::Build { raw, count, level, .. } = g else { continue };
            let mine: Vec<&world::Ent> = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && e.def.name.eq_ignore_ascii_case(raw)).collect();
            let st = if (mine.len() as u32) < *count {
                w.build_offer(castle, raw)
            } else if *level > 0 {
                match mine.iter().filter(|e| !e.in_build && e.upgrade.unwrap_or(0) < *level as i64).map(|e| w.upgrade_offer(e.id)).find(|o| o.offer != Offer::Hidden) {
                    Some(o) => o,
                    None => continue,
                }
            } else {
                continue;
            };
            let (Offer::Inactive, Some(cost)) = (st.offer, st.cost) else { continue };
            if cost <= t || cost > 5000.0 {
                continue;
            }
            let key = format!("s{raw}{}", mine.len());
            let since = *self.flagged.entry(key).or_insert(now);
            if now - since > 120_000 {
                continue;
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, raw.clone()));
            }
        }
        best.map(|b| b.0)
    }

    fn sells_heroes(&self, w: &World, b: Id) -> bool {
        w.shops.by_entity(&w.ents[&b].def.name).is_some_and(|s| s.list(CommodityType::Units).iter().any(|c| matches!(c.kind, CommodityKind::Unit { .. })))
    }

    fn recruit(&mut self, w: &World, k: usize, goals: &[Goal]) -> Option<Command> {
        let wanted: Vec<String> = goals.iter().filter_map(|g| if let Goal::Hire { raws, .. } = g { Some(raws.clone()) } else { None }).flatten().collect();
        let guilds: Vec<Id> = w.ents.values().filter(|e| e.alive && !e.in_build && e.kingdom == Some(k) && e.kind == Kind::Building).map(|e| e.id).collect();
        let mut options = Vec::new();
        for g in guilds {
            let Some(shop) = w.shops.by_entity(&w.ents[&g].def.name) else { continue };
            for c in shop.list(CommodityType::Units) {
                if let CommodityKind::Unit { entity, .. } = &c.kind {
                    if w.hire_offer(g, entity).offer == Offer::Active {
                        options.push((g, entity.clone()));
                    }
                }
            }
        }
        if options.is_empty() {
            return None;
        }
        if let Some((g, raw)) = options.iter().find(|(_, r)| wanted.iter().any(|x| x.eq_ignore_ascii_case(r))) {
            return Some(Command::Hire { guild: *g, raw: raw.clone() });
        }
        // Spread over the guilds; fewer heroes than buildings x 3.
        let heroes = Self::heroes(w, k).len();
        if heroes >= 24 {
            return None;
        }
        let (g, raw) = options[(self.turn as usize / 4) % options.len()].clone();
        Some(Command::Hire { guild: g, raw })
    }

    fn build(&mut self, w: &mut World, k: usize, castle: (Id, V2), goals: &[Goal], guild_only: bool) -> Option<Command> {
        let shop = w.shops.by_entity(&w.ents[&castle.0].def.name)?;
        let mut raws: Vec<(String, Option<i64>)> = shop
            .list(CommodityType::Buildings)
            .iter()
            .filter_map(|c| match &c.kind {
                CommodityKind::Building { entity, max_count, .. } => Some((entity.clone(), *max_count)),
                _ => None,
            })
            .collect();
        let want: Vec<(String, u32)> = goals.iter().filter_map(|g| if let Goal::Build { raw, count, .. } = g { Some((raw.clone(), *count)) } else { None }).collect();
        let owned = |w: &World, r: &str| w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && e.def.name.eq_ignore_ascii_case(r)).count() as u32;
        // Priority: quest buildings; the first guild of a kind and the
        // first market (its 250 a day is the town's income); the blacksmith
        // and tavern; towers, temples and second guilds; then the rest.
        // Second guilds wait for eight heroes, a second market for the first.
        let heroes = Self::heroes(w, k).len();
        let prio = |w: &World, r: &str| -> u32 {
            let r = r.to_ascii_lowercase();
            let n = owned(w, &r);
            if want.iter().any(|(x, _)| x.eq_ignore_ascii_case(&r)) {
                0
            } else if (r.starts_with("guild") || r.contains("market")) && n == 0 {
                1
            } else if r.contains("blacksmith") || r.contains("tavern") || (r.contains("tower") && n == 0) {
                2
            } else if r.contains("temple") || r.contains("tower") || r.starts_with("guild") || r.contains("market") {
                3
            } else {
                4
            }
        };
        raws.sort_by_key(|(r, _)| (prio(w, r), !r.to_ascii_lowercase().contains("market")));
        let busy = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && e.in_build).count();
        if busy >= 2 {
            return None;
        }
        for (raw, max) in raws {
            if guild_only && !w.shops.by_entity(&raw).is_some_and(|s| !s.list(CommodityType::Units).is_empty()) {
                continue;
            }
            let n = owned(w, &raw);
            let quest_n = want.iter().filter(|(x, _)| x.eq_ignore_ascii_case(&raw)).map(|(_, c)| *c).reduce(|a, b| a + b);
            let lower = raw.to_ascii_lowercase();
            // Two guild kinds to start; more once six heroes are out (a
            // third guild's 1,000+ early leaves nothing for heroes).
            let kinds = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && e.def.name.to_ascii_lowercase().starts_with("guild")).map(|e| e.def.name.to_ascii_lowercase()).collect::<BTreeSet<_>>().len();
            if lower.starts_with("guild") && n == 0 && quest_n.is_none() && kinds >= 2 && (heroes < 6 || kinds >= 4) {
                continue;
            }
            // A second guild of a kind once eight heroes are out, or when
            // it is the only kind (its residents are full).
            let cap = quest_n.unwrap_or(if lower.contains("market") || lower.contains("tower") || (lower.starts_with("guild") && (heroes >= 8 || kinds < 2)) { 2 } else { 1 });
            if n >= cap || max.is_some_and(|m| n as i64 >= m) {
                continue;
            }
            if self.place_fail.get(&raw).is_some_and(|t| self.turn < *t) {
                continue;
            }
            if std::env::var_os("M2_AUTOPLAY_DEBUG").is_some() && prio(w, &raw) == 0 && self.turn % 60 == 1 {
                let fog = goals.iter().filter_map(|g| if let Goal::Build { raw: r, zone: Some(z), .. } = g { r.eq_ignore_ascii_case(&raw).then(|| z.clone()) } else { None }).map(|z| (z.clone(), w.zones.get(&z).map(|zz| w.fog.as_ref().is_some_and(|f| f.fogged(k, zz.center.x, zz.center.y))))).collect::<Vec<_>>();
                eprintln!("quest building {raw}: offer {:?}, owned {n}, zones fogged {fog:?}", w.build_offer(castle.0, &raw));
                for (z, _) in &fog {
                    if let Some(zz) = w.zones.get(z).copied() {
                        let near: Vec<String> = w.ents.values().filter(|e| e.kind == Kind::Building && e.alive && d2(e.pos, zz.center) < 20.0 * 20.0).map(|e| format!("{} r{:.1} at {:.1}", e.def.name, e.def.radius, d2(e.pos, zz.center).sqrt())).collect();
                        eprintln!("  zone {z} r {:.1}: walkable {} near {near:?}", zz.radius, w.walkable(zz.center));
                    }
                }
            }
            if w.build_offer(castle.0, &raw).offer != Offer::Active {
                continue;
            }
            // A quest building wanted in a zone goes there.
            let zones: Vec<world::Zone> = goals
                .iter()
                .filter_map(|g| match g {
                    Goal::Build { raw: r, zone: Some(z), .. } if r.eq_ignore_ascii_case(&raw) => w.zones.get(z).copied(),
                    _ => None,
                })
                .filter(|z| !w.ents.values().any(|e| e.alive && e.kingdom == Some(k) && e.def.name.eq_ignore_ascii_case(&raw) && d2(e.pos, z.center) <= z.radius * z.radius))
                .collect();
            if let Some(z) = zones.first() {
                for ring in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                    let n = if ring == 0.0 { 1 } else { 12 };
                    for a in 0..n {
                        let ang = a as f32 * std::f32::consts::TAU / n as f32;
                        let p = V2::new(z.center.x + ring * z.radius * ang.cos(), z.center.y + ring * z.radius * ang.sin());
                        if w.can_place(&raw, p) {
                            let f = V2::new(castle.1.x - p.x, castle.1.y - p.y);
                            let l = (f.x * f.x + f.y * f.y).sqrt().max(1e-3);
                            return Some(Command::Build { seller: castle.0, raw, x: p.x, y: p.y, fx: f.x / l, fy: f.y / l });
                        }
                    }
                }
                self.place_fail.insert(raw, self.turn + 60);
                continue;
            }
            for ring in [24.0f32, 32.0, 40.0, 48.0, 58.0, 70.0] {
                for a in 0..16 {
                    let ang = (a as f32 + self.turn as f32 * 0.37) * std::f32::consts::TAU / 16.0;
                    let p = V2::new(castle.1.x + ring * ang.cos(), castle.1.y + ring * ang.sin());
                    if w.can_place(&raw, p) {
                        return Some(Command::Build { seller: castle.0, raw, x: p.x, y: p.y, fx: -ang.cos(), fy: -ang.sin() });
                    }
                }
            }
            self.place_fail.insert(raw, self.turn + 120);
        }
        None
    }

    fn upgrade(&mut self, w: &World, k: usize, goals: &[Goal], quest_only: bool) -> Option<Command> {
        let want: Vec<&String> = goals.iter().filter_map(|g| if let Goal::Build { raw, level, .. } = g { (*level > 0).then_some(raw) } else { None }).collect();
        let mut list: Vec<(u32, Id)> = w
            .ents
            .values()
            .filter(|e| e.alive && !e.in_build && e.kingdom == Some(k) && e.kind == Kind::Building)
            .map(|e| {
                let n = e.def.name.to_ascii_lowercase();
                let p = if want.iter().any(|r| r.eq_ignore_ascii_case(&n)) {
                    0
                } else if e.has_class("castle") {
                    1
                } else if n.starts_with("guild") || n.contains("market") || n.contains("blacksmith") {
                    2
                } else {
                    3
                };
                (p, e.id)
            })
            .collect();
        list.sort();
        list.into_iter().filter(|(p, _)| !quest_only || *p == 0).find(|(_, id)| w.upgrade_offer(*id).offer == Offer::Active).map(|(_, id)| Command::Upgrade { building: id })
    }

    fn research(&mut self, w: &World, k: usize, goals: &[Goal]) -> Option<Command> {
        let want: Vec<String> = goals.iter().filter_map(|g| if let Goal::Invent(i) = g { Some(i.replace(' ', "_")) } else { None }).collect();
        let mut best: Option<(bool, f32, Id, String)> = None;
        for b in w.ents.values().filter(|e| e.alive && !e.in_build && e.kingdom == Some(k) && e.kind == Kind::Building) {
            let Some(shop) = w.shops.by_entity(&b.def.name) else { continue };
            for c in shop.list(CommodityType::Inventions) {
                let CommodityKind::Invention { invention, .. } = &c.kind else { continue };
                let st = w.invent_offer(b.id, invention);
                if st.offer != Offer::Active {
                    continue;
                }
                let q = !want.iter().any(|x| x.eq_ignore_ascii_case(invention) || x.eq_ignore_ascii_case(&invention.replace(' ', "_")));
                let cand = (q, st.cost.unwrap_or(0.0), b.id, invention.clone());
                if best.as_ref().is_none_or(|bb| (cand.0, cand.1) < (bb.0, bb.1)) {
                    best = Some(cand);
                }
            }
        }
        let (_, _, building, invention) = best?;
        Some(Command::Invent { building, invention })
    }

    fn spell(&mut self, w: &World, k: usize, goals: &[Goal]) -> Option<Command> {
        let now = w.now();
        let heroes = Self::heroes(w, k);
        let wanted: Vec<&String> = goals.iter().filter_map(|g| if let Goal::Cast(s) = g { Some(s) } else { None }).collect();
        // What the player can cast: the magic panel (spell_list) and the
        // regalia the script gave; scenario spells are the script's own.
        let regal = w.script.regal.get(&k);
        let mut spells: Vec<&m2_game::magic::Spell> = w
            .spells
            .spells
            .iter()
            .filter(|s| w.spell_known(k, s) && (s.invention.is_some() || s.special && regal.is_some_and(|r| r.iter().any(|x| x.eq_ignore_ascii_case(&s.name)))))
            .collect();
        spells.sort_by_key(|s| !wanted.iter().any(|x| x.eq_ignore_ascii_case(&s.name)));
        for s in spells {
            if self.spell_next.get(&s.name).is_some_and(|t| now < *t) || w.cooldowns(k).is_some_and(|c| !c.ready(s, w.now_s())) {
                continue;
            }
            if w.treasury(Some(k)) < (s.cost as f32 * 2.0).max(400.0) {
                continue;
            }
            let quest = wanted.iter().any(|x| x.eq_ignore_ascii_case(&s.name));
            // Where: an enemy near a hero for harm, a wounded hero for
            // help, a hero for perks; the castle for instant spells.
            let pick: Option<(V2, Option<Id>)> = match s.target {
                Target::Enemy => w
                    .ents
                    .values()
                    .filter(|e| e.alive && e.is_unit() && w.spell_target_ok(k, s, e.id) && heroes.iter().any(|h| d2(w.ents[h].pos, e.pos) < 20.0 * 20.0))
                    .map(|e| (e.pos, Some(e.id)))
                    .next(),
                Target::Friend | Target::Caster => heroes
                    .iter()
                    .filter(|h| w.spell_target_ok(k, s, **h))
                    .filter(|_| s.strength >= 0.0)
                    .filter(|h| quest || (s.strength == 0.0 && (s.perk.is_some() || s.spawn.is_some())) || w.ents[h].hp < w.ents[h].max_hp * 0.5)
                    .map(|h| (w.ents[h].pos, Some(*h)))
                    .next(),
                Target::Grave => None,
                Target::Any => {
                    if quest || s.spawn.is_some() {
                        heroes.first().map(|h| (w.ents[h].pos, None)).or(Some((w.caster_point(k), None)))
                    } else {
                        None
                    }
                }
            };
            let Some((at, target)) = pick.or_else(|| quest.then(|| (w.caster_point(k), None))) else { continue };
            self.spell_next.insert(s.name.clone(), now + (s.cooldown.max(5.0) * 1000.0) as i64);
            return Some(Command::Cast { kingdom: k as u8, spell: s.name.clone(), x: at.x, y: at.y, target });
        }
        None
    }
}

// ------------------------------------------------------------- assist

/// The assist of [`Opts::assist`], every 10 game seconds: a pure function
/// of the world, so twin worlds stay equal.
fn assist(w: &mut World, log: &mut Vec<String>) {
    use m2_game::economy::treasure::{Keeper, Kind as Treasure};
    let Some(k) = w.player else { return };
    // Only what launched quests ask: a launch condition may be a trap
    // (10_exp_03's `do_not_destroy_enemy_castle`).
    let goals = quest_goals(w, false);
    let want = goals.iter().filter_map(|g| if let Goal::Gold(v) = g { Some(*v + 1000.0) } else { None }).fold(20_000.0f32, f32::max);
    let t = w.treasury(Some(k));
    if t < want {
        let _ = w.kingdoms.list[k].add(Treasure::Money, want - t);
    }
    let now = w.now();
    for g in goals {
        match g {
            Goal::Kill(tag) => {
                // The player's own tagged entities are not the target.
                let ids: Vec<Id> = w.ents.values().filter(|e| e.alive && e.kingdom.is_none_or(|x| Some(x) != w.player) && e.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag))).map(|e| e.id).collect();
                for id in ids {
                    log.push(format!("{:.0}s assist: kill {} #{id} (tag {tag})", now as f64 / 1000.0, w.ents[&id].def.name));
                    w.kill(id, None);
                }
            }
            Goal::Protect(tag) => {
                // Escorts and charges are healed to full.
                let ids: Vec<Id> = w.ents.values().filter(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag))).map(|e| e.id).collect();
                for id in ids {
                    if w.script.health_locked.insert(id) {
                        log.push(format!("{:.0}s assist: health lock on {} #{id} (tag {tag})", now as f64 / 1000.0, w.ents[&id].def.name));
                    }
                }
            }
            // A quest building the castle does not sell (03_exp02's towers,
            // won by reaching their sites): the ones held are kept.
            Goal::Build { raw, .. } => {
                let castle = w.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| e.id);
                if castle.is_none_or(|c| w.build_offer(c, &raw) != world::build::OfferState::HIDDEN) {
                    continue;
                }
                let ids: Vec<Id> = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building && e.def.name.eq_ignore_ascii_case(&raw)).map(|e| e.id).collect();
                for id in ids {
                    if w.script.health_locked.insert(id) {
                        log.push(format!("{:.0}s assist: health lock on {} #{id}", now as f64 / 1000.0, w.ents[&id].def.name));
                    }
                }
            }
            Goal::KillRaw(raws) => {
                let ids: Vec<Id> = w.ents.values().filter(|e| e.alive && world::ai::at_war(w, Some(k), e.kingdom) && raws.iter().any(|r| e.def.name.eq_ignore_ascii_case(r))).map(|e| e.id).collect();
                for id in ids {
                    w.kill(id, None);
                }
            }
            Goal::Reach(zone) => {
                let Some(z) = w.zones.get(&zone).copied() else { continue };
                let inside = w.ents.values().any(|e| e.alive && e.is_unit() && e.kingdom == Some(k) && d2(e.pos, z.center) <= z.radius * z.radius);
                if !inside {
                    if let Some(id) = w.ents.values().filter(|e| e.alive && e.is_unit() && e.kingdom == Some(k) && e.has_class("hero")).map(|e| e.id).next() {
                        // Teleport a hero.
                        let e = w.ents.get_mut(&id).unwrap();
                        e.pos = z.center;
                        log.push(format!("{:.0}s assist: hero #{id} to zone {zone}", now as f64 / 1000.0));
                    } else if let Some(id) = w.spawn_unit_at("hero_warrior", z.center, Some(k), None) {
                        log.push(format!("{:.0}s assist: hero #{id} spawned in zone {zone}", now as f64 / 1000.0));
                    }
                }
            }
            Goal::Level { raw, level } => {
                // Experience to the best unit of the def until it is there.
                let best = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.def.name.eq_ignore_ascii_case(&raw)).max_by_key(|e| (e.level, std::cmp::Reverse(e.id))).map(|e| (e.id, e.level));
                if let Some((id, l)) = best {
                    if l < level as i64 {
                        w.add_experience(id, 20_000.0);
                        log.push(format!("{:.0}s assist: experience to {raw} #{id} (level {l} of {level})", now as f64 / 1000.0));
                    }
                }
            }
            Goal::Invent(i) => {
                if !w.invented(k, &i) {
                    w.invent(k, &i.replace(' ', "_"));
                    w.invent(k, &i);
                    // Every own building's lab, as the shops ask theirs.
                    let own: Vec<Id> = w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k)).map(|e| e.id).collect();
                    for b in own {
                        w.invent_at(b, &i.replace(' ', "_"));
                        w.invent_at(b, &i);
                    }
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------- script errors

/// References of the mission script to things that do not exist: zones,
/// quests, kingdoms, tags nothing has or gets.
pub fn script_errors(w: &World) -> Vec<String> {
    let script = w.mission.script.clone();
    let mut tags: BTreeSet<String> = w.ents.values().flat_map(|e| e.tags.iter().map(|t| t.to_ascii_lowercase())).collect();
    let mut errs = BTreeSet::new();
    // Tags given by actions (spawns, tag changes).
    fn walk_cmds(cmds: &[Cmd], f: &mut dyn FnMut(&Action)) {
        for c in cmds {
            match c {
                Cmd::If { body, .. } | Cmd::While { body, .. } | Cmd::ForEach { body, .. } => walk_cmds(body, f),
                Cmd::Rnd(v) => walk_cmds(v, f),
                Cmd::Action(a) => f(a),
                _ => {}
            }
        }
    }
    fn walk_cond(c: &Cond, f: &mut dyn FnMut(&Term)) {
        match c {
            Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| walk_cond(c, f)),
            Cond::Not(c) => walk_cond(c, f),
            Cond::Term(t) => f(t),
            _ => {}
        }
    }
    let mut cmds_all: Vec<&[Cmd]> = script.triggers.iter().map(|t| t.actions.as_slice()).collect();
    for q in &script.quests {
        cmds_all.push(&q.on_victory);
        cmds_all.push(&q.on_defeat);
    }
    let mut conds: Vec<(&str, &Cond)> = Vec::new();
    for t in &script.triggers {
        conds.push((&t.name, &t.cond));
    }
    for q in &script.quests {
        conds.push((&q.name, &q.launch));
        conds.push((&q.name, &q.victory));
        conds.push((&q.name, &q.defeat));
    }
    for c in &cmds_all {
        walk_cmds(c, &mut |a: &Action| {
            for key in ["tag", "tags", "new_tag", "spawn_tag", "add_tag"] {
                for t in a.props.list(key) {
                    tags.insert(t.to_ascii_lowercase());
                }
            }
        });
    }
    // Spawn programs can tag what they raise: their names are not known
    // here, so tags given only there are not flagged (spawn data lists).
    fn json_tags(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, v) in m {
                    if k.contains("tag") {
                        if let Some(s) = v.as_str() {
                            out.extend(s.split_whitespace().map(|t| t.to_ascii_lowercase()));
                        }
                    }
                    json_tags(v, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| json_tags(v, out)),
            _ => {}
        }
    }
    for p in w.globals.programs.iter().chain(w.locals.programs.iter()) {
        if let Ok(v) = serde_json::to_value(p) {
            json_tags(&v, &mut tags);
        }
    }
    let zone_ok = |z: &str| z.is_empty() || w.zones.contains_key(z);
    for (owner, c) in &conds {
        walk_cond(c, &mut |t: &Term| {
            let p = &t.props;
            if let Some(z) = p.str("zone") {
                if !zone_ok(&z) {
                    errs.insert(format!("{owner}: {} names zone '{z}' that the map lacks", t.name));
                }
            }
            if t.name == "quest complete" {
                if let Some(q) = p.str("quest") {
                    if script.quest(&q).is_none() {
                        errs.insert(format!("{owner}: quest complete names unknown quest '{q}'"));
                    }
                }
            }
            if let Some(k) = p.str("kingdom") {
                if !k.eq_ignore_ascii_case("player") && !k.is_empty() && w.kingdoms.find(&k).is_none() {
                    errs.insert(format!("{owner}: {} names unknown kingdom '{k}'", t.name));
                }
            }
            if matches!(t.name.as_str(), "annihilation" | "check health" | "tags count") {
                if let Some(tag) = p.str("tag").filter(|s| !s.is_empty()) {
                    if !tags.contains(&tag.to_ascii_lowercase()) {
                        errs.insert(format!("{owner}: {} on tag '{tag}' that nothing has", t.name));
                    }
                }
            }
        });
    }
    for c in &cmds_all {
        walk_cmds(c, &mut |a: &Action| {
            for key in ["zone", "zones", "protected_zone"] {
                for z in a.props.list(key) {
                    if !zone_ok(&z) {
                        errs.insert(format!("{}: names zone '{z}' that the map lacks", a.name));
                    }
                }
            }
            if a.name == "update quest" || a.name == "quest" {
                if let Some(q) = a.props.str("quest").or_else(|| a.props.str("name")) {
                    if script.quest(&q).is_none() {
                        errs.insert(format!("{}: unknown quest '{q}'", a.name));
                    }
                }
            }
        });
    }
    errs.into_iter().collect()
}

// --------------------------------------------------------------- a run

fn edition_num(e: Edition) -> u32 {
    match e {
        Edition::Base => 0,
        Edition::Expansion(n) => n as u32,
    }
}

fn label(c: &Command) -> &'static str {
    match c {
        Command::Recruit { .. } | Command::Hire { .. } => "hire",
        Command::Build { .. } => "build",
        Command::Upgrade { .. } => "upgrade",
        Command::Flag { kind: 0, .. } => "attack flag",
        Command::Flag { kind: 1, .. } => "protect flag",
        Command::Flag { kind: 2, .. } => "fear flag",
        Command::Flag { .. } => "explore flag",
        Command::Invent { .. } => "research",
        Command::Cast { .. } => "cast",
        Command::CloseMessage => "close message",
        Command::SkipCinematic => "skip cut-scene",
        _ => "other",
    }
}

/// The last panic's message and place (set by the hook of [`run_caught`]).
static PANIC: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// [`run`] with panics caught into the report.
pub fn run_caught(vfs: Arc<Vfs>, edition: Edition, dir: &str, o: &Opts) -> Report {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        *PANIC.lock().unwrap() = Some(format!("{msg}{at}"));
    }));
    let report = std::cell::RefCell::new(Report { mission: dir.into(), edition: edition_num(edition), ..Default::default() });
    let t0 = std::time::Instant::now();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(vfs, dir, o, &report)));
    std::panic::set_hook(prev);
    let mut rep = report.into_inner();
    rep.wall_s = t0.elapsed().as_secs_f64();
    match r {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            rep.result = "load-error".into();
            rep.log.push(format!("{e:#}"));
        }
        Err(_) => {
            rep.result = "panic".into();
            rep.panic = PANIC.lock().unwrap().take().or(Some("panic".into()));
        }
    }
    rep
}

fn quest_lines(w: &World) -> Vec<QuestLine> {
    let m = &w.mission;
    m.script
        .quests
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let r = &m.quests[i];
            QuestLine {
                name: q.name.clone(),
                title: q.data.title.clone(),
                main: q.data.main,
                state: match (r.state, r.launched) {
                    (QuestState::Victory, _) => "won".into(),
                    (QuestState::Defeat, _) => "lost".into(),
                    (_, true) if r.disabled => "disabled".into(),
                    (_, true) => "active".into(),
                    (_, false) => "not launched".into(),
                },
                goal: {
                    let mut s = cond_text(if r.launched { &q.victory } else { &q.launch });
                    if s.len() > 300 {
                        s.truncate(300);
                        s.push('…');
                    }
                    s
                },
            }
        })
        .collect()
}

fn fill(rep: &mut Report, w: &World) {
    rep.game_s = w.now() as f64 / 1000.0;
    let m = &w.mission;
    rep.quests_total = m.quests.len();
    rep.quests_launched = m.quests.iter().filter(|q| q.launched || q.state != QuestState::Active).count();
    rep.quests_won = m.quests.iter().filter(|q| q.state == QuestState::Victory).count();
    rep.quests_lost = m.quests.iter().filter(|q| q.state == QuestState::Defeat).count();
    rep.triggers_total = m.triggers.len();
    rep.triggers_fired = m.triggers.iter().filter(|t| t.on).count();
    rep.quests = quest_lines(w);
    rep.hash = format!("{:016x}", w.hash());
}

/// Play mission `dir` headless; the report is filled as it goes (so a
/// panic leaves what was known).
pub fn run(vfs: Arc<Vfs>, dir: &str, o: &Opts, report: &std::cell::RefCell<Report>) -> Result<()> {
    let water = crate::mprun::water(&vfs, dir)?;
    let mut a = World::load(vfs.clone(), dir, water, o.seed).with_context(|| format!("loading {dir}"))?;
    let mut b = if o.desync { Some(World::load(vfs.clone(), dir, water, o.seed)?) } else { None };
    report.borrow_mut().script_errors = script_errors(&a);
    report.borrow_mut().assist = o.assist;
    report.borrow_mut().desync = o.desync.then(|| "ok".into());
    let mut bot = Bot::new();
    let mut kbot = crate::kingdom_bot::KingdomBot::from_env();
    let end_ms = o.minutes as i64 * 60_000;
    let save_at_ms = end_ms / 2;
    let mut save_twin: Option<(World, u64)> = None;
    let mut saved = false;
    let mut unsupported = BTreeSet::new();
    let mut last_progress = 0i64;
    let mut progress_mark = (0usize, 0usize, 0usize);
    let mut stall_open = false;
    let mut frozen = 0u32;
    let mut built = 0usize;
    let mut tick = 0u64;
    let stall_ms = o.stall_minutes as i64 * 60_000;
    let debug = std::env::var_os("M2_AUTOPLAY_DEBUG").is_some();
    let mut trig_on: BTreeSet<usize> = BTreeSet::new();
    let mut castle_q = 4;
    let probe = std::env::var("M2_AUTOPLAY_PROBE").ok();
    if debug {
        if let Some(k) = a.player {
            for s in a.spells.spells.iter().filter(|s| a.spell_known(k, s)) {
                report.borrow_mut().log.push(format!("    spell {} target {:?} strength {} perk {:?} spawn {:?} cost {} area {} filter {:?} inv {:?}", s.name, s.target, s.strength, s.perk, s.spawn, s.cost, s.area, s.filter, s.invention));
            }
        }
    }
    loop {
        // Decisions, applied to every twin through the lockstep encoding.
        if o.assist && tick % 200 == 0 {
            let mut log = Vec::new();
            assist(&mut a, &mut log);
            if let Some(b) = &mut b {
                assist(b, &mut Vec::new());
            }
            if let Some((t, _)) = &mut save_twin {
                assist(t, &mut Vec::new());
            }
            report.borrow_mut().log.extend(log);
        }
        let cmds = match kbot.as_mut() {
            // The game's own Kingdom Bot instead of the port's (M2_KINGDOM_AI).
            Some(kb) => kb.quant(&mut a),
            None if tick % THINK_TICKS == 0 => bot.think(&mut a),
            None => Vec::new(),
        };
        for c in &cmds {
            let c = Command::decode(&c.encode()).expect("command round trip");
            *report.borrow_mut().commands.entry(label(&c).into()).or_default() += 1;
            if debug && !matches!(c, Command::CloseMessage | Command::SkipCinematic) {
                report.borrow_mut().log.push(format!("    {:.0}s {c:?} (gold {:.0})", a.now() as f64 / 1000.0, a.treasury(a.player)));
            }
            a.command(&c);
            if let Some(b) = &mut b {
                b.command(&c);
            }
            if let Some((t, _)) = &mut save_twin {
                t.command(&c);
            }
        }
        let q0 = a.quants;
        a.quant(world::TICK_MS);
        if let Some(b) = &mut b {
            b.quant(world::TICK_MS);
        }
        if let Some((t, _)) = &mut save_twin {
            t.quant(world::TICK_MS);
        }
        tick += 1;
        // Events of the first world.
        for ev in std::mem::take(&mut a.events) {
            match ev {
                Event::Unsupported(what) => {
                    unsupported.insert(what);
                }
                Event::Quest { name, state, .. } => {
                    let s = match state {
                        None => "launched",
                        Some(true) => "won",
                        Some(false) => "lost",
                    };
                    report.borrow_mut().log.push(format!("{:.0}s quest {name} {s}", a.now() as f64 / 1000.0));
                }
                Event::MissionEnd { victory } => report.borrow_mut().log.push(format!("{:.0}s mission {}", a.now() as f64 / 1000.0, if victory { "won" } else { "lost" })),
                Event::Built(_) => built += 1,
                Event::Died(id) if debug => {
                    if let Some(e) = a.ents.get(&id).filter(|e| e.kingdom.is_some() && e.kingdom == a.player && e.has_class("hero")) {
                        let near = a
                            .ents
                            .values()
                            .filter(|x| x.alive && x.is_unit() && world::ai::at_war(&a, a.player, x.kingdom))
                            .min_by(|x, y| d2(x.pos, e.pos).total_cmp(&d2(y.pos, e.pos)))
                            .map(|x| format!("{} L{} {:.0} m", x.def.name, x.level, d2(x.pos, e.pos).sqrt()));
                        report.borrow_mut().log.push(format!("    {:.0}s {} L{} died at ({:.0},{:.0}); nearest enemy {near:?}", a.now() as f64 / 1000.0, e.def.name, e.level, e.pos.x, e.pos.y));
                    }
                }
                Event::Message(m) if m.starts_with("cannot") || m.starts_with("not enough") => {
                    let k = m.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                    *report.borrow_mut().refused.entry(k).or_default() += 1;
                }
                _ => {}
            }
        }
        if let Some(b) = &mut b {
            b.events.clear();
        }
        if let Some((t, _)) = &mut save_twin {
            t.events.clear();
        }
        {
            let mut r = report.borrow_mut();
            let k = a.player;
            let h = k.map_or(0, |k| Bot::heroes(&a, k).len());
            r.heroes_max = r.heroes_max.max(h);
            r.buildings_built = built;
        }
        // Progress and stalls.
        let mark = (
            a.mission.quests.iter().filter(|q| q.launched || q.state != QuestState::Active).count(),
            a.mission.quests.iter().filter(|q| q.state != QuestState::Active).count(),
            a.mission.triggers.iter().filter(|t| t.on).count(),
        );
        let now = a.now();
        if let Some(c) = a.player.and_then(|k| a.ents.values().find(|e| e.kingdom == Some(k) && e.has_class("castle"))) {
            let pct = (c.hp / c.max_hp.max(1.0) * 4.0) as i32;
            if pct < castle_q {
                castle_q = pct;
                let mut near: BTreeMap<String, usize> = BTreeMap::new();
                for e in a.ents.values().filter(|e| e.alive && e.is_unit() && d2(e.pos, c.pos) < 30.0 * 30.0 && world::ai::at_war(&a, a.player, e.kingdom)) {
                    let home = e.home.and_then(|h| a.ents.get(&h)).map(|h| h.def.name.clone()).unwrap_or_default();
                    let kn = e.kingdom.and_then(|k| a.kingdoms.list.get(k)).map(|k| k.name.clone()).unwrap_or_default();
                    *near.entry(format!("{} L{} [{kn}, home {home}]", e.def.name, e.level)).or_default() += 1;
                }
                report.borrow_mut().log.push(format!("{:.0}s castle at {:.0}/{:.0}; enemies within 30 m {near:?}", now as f64 / 1000.0, c.hp, c.max_hp));
            }
        }
        if mark.2 != progress_mark.2 {
            for (i, t) in a.mission.triggers.iter().enumerate() {
                if t.on && !trig_on.contains(&i) {
                    trig_on.insert(i);
                    let castle = a.player.and_then(|k| a.ents.values().find(|e| e.kingdom == Some(k) && e.has_class("castle"))).map(|e| format!("{:.0}/{:.0}", e.hp, e.max_hp));
                    report.borrow_mut().log.push(format!("{:.0}s trigger {} (castle {})", now as f64 / 1000.0, a.mission.script.triggers[i].name, castle.unwrap_or("gone".into())));
                }
            }
        }
        if mark != progress_mark {
            progress_mark = mark;
            if stall_open {
                let mut r = report.borrow_mut();
                if let Some(s) = r.stalls.last_mut() {
                    s.for_s = (now - last_progress) as f64 / 1000.0;
                }
                stall_open = false;
            }
            last_progress = now;
        } else if !stall_open && now - last_progress >= stall_ms {
            stall_open = true;
            let waiting: Vec<String> = a.mission.threads.iter().map(|t| format!("{}{}", t.owner, if t.waiting { " (waits for the player)" } else { "" })).collect();
            let open: Vec<String> = quest_lines(&a).into_iter().filter(|q| q.state == "active").map(|q| q.name).collect();
            report.borrow_mut().stalls.push(Stall {
                from_s: last_progress as f64 / 1000.0,
                for_s: (now - last_progress) as f64 / 1000.0,
                what: format!("no quest or trigger progress; active quests {open:?}; script threads {waiting:?}"),
            });
        } else if stall_open {
            if let Some(s) = report.borrow_mut().stalls.last_mut() {
                s.for_s = (now - last_progress) as f64 / 1000.0;
            }
        }
        if a.quants == q0 {
            frozen += 1;
            if frozen >= 2400 {
                let mut r = report.borrow_mut();
                r.stalls.push(Stall { from_s: now as f64 / 1000.0, for_s: 0.0, what: format!("the clock stopped (paused: {})", a.clock.paused()) });
                r.result = "hang".into();
                break;
            }
        } else {
            frozen = 0;
        }
        // Twins.
        if tick % HASH_TICKS == 0 {
            if let Some(bw) = &b {
                if bw.hash() != a.hash() {
                    report.borrow_mut().desync = Some(format!("hashes differ at {:.0} s (tick {tick})", now as f64 / 1000.0));
                    b = None;
                }
            }
        }
        if o.save_check && !saved && now >= save_at_ms {
            saved = true;
            let bytes = a.state()?;
            let mut t = World::restore(vfs.clone(), water, &bytes)?;
            t.events.clear();
            let msg = if t.hash() != a.hash() { Some(format!("loaded hash differs at {:.0} s", now as f64 / 1000.0)) } else { None };
            report.borrow_mut().save_load = Some(msg.unwrap_or_else(|| "ok".into()));
            save_twin = Some((t, tick));
        }
        if let Some((t, at)) = &save_twin {
            let n = tick - at;
            if n % 200 == 0 || n >= SAVE_TWIN_TICKS {
                if t.hash() != a.hash() {
                    report.borrow_mut().save_load = Some(format!("saved at {:.0} s, differs {:.0} s later", *at as f64 * 0.05, n as f64 * 0.05));
                    save_twin = None;
                } else if n >= SAVE_TWIN_TICKS {
                    save_twin = None;
                }
            }
        }
        if a.outcome.is_some() || now >= end_ms {
            break;
        }
        if let Some(tag) = &probe {
            if tick % if now < 25_000 { 10 } else { 200 } == 0 {
                for e in a.ents.values().filter(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))) {
                    let u = e.unit.as_ref();
                    let t = u.and_then(|u| u.task.as_ref()).map(|t| world::ai::label(t.kind)).unwrap_or("-");
                    let strat = u.and_then(|u| u.behaviour.as_ref()).map(|b| format!("{:?}", b.current_strategy)).unwrap_or_default();
                    report.borrow_mut().log.push(format!("    probe {:.0}s {} #{} at ({:.0},{:.0}) task {t} {strat} order {:?} L{} hp {:.0}/{:.0} k{:?}", now as f64 / 1000.0, e.def.name, e.id, e.pos.x, e.pos.y, a.script.orders.get(&e.id), e.level, e.hp, e.max_hp, e.kingdom));
                }
            }
        }
        if tick % 6000 == 0 {
            if let Some(k) = a.player {
                let heroes: Vec<String> = Bot::heroes(&a, k).iter().map(|h| format!("{}@{}", a.ents[h].def.name, a.ents[h].level)).collect();
                let own = a.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.kind == Kind::Building).count();
                let hiring: usize = a.ents.values().filter(|e| e.alive && e.kingdom == Some(k)).map(|e| e.hire.len()).sum();
                report.borrow_mut().log.push(format!(
                    "{:.0}s gold {:.0}, {own} buildings, heroes {heroes:?}, {hiring} ordered, {} flags",
                    now as f64 / 1000.0,
                    a.treasury(Some(k)),
                    a.flags.iter().filter(|f| f.kingdom == k).count()
                ));
                if std::env::var_os("M2_AUTOPLAY_DEBUG").is_some() {
                    for f in a.flags.iter().filter(|f| f.kingdom == k) {
                        let t = f.target.and_then(|t| a.ents.get(&t)).map(|e| format!("{} hp {:.0}/{:.0} k{:?}", e.def.name, e.hp, e.max_hp, e.kingdom));
                        report.borrow_mut().log.push(format!("    flag {:?} {:.0} at ({:.0},{:.0}) on {t:?}, heroes {:?}, days {}", f.kind, f.reward, f.pos.x, f.pos.y, f.heroes, f.days));
                    }
                    let tasks: BTreeMap<String, usize> = Bot::heroes(&a, k).iter().map(|h| a.ents[h].unit.as_ref().and_then(|u| u.task.as_ref()).map_or("-".to_string(), |t| world::ai::label(t.kind).to_string())).fold(BTreeMap::new(), |mut m, t| {
                        *m.entry(t).or_default() += 1;
                        m
                    });
                    report.borrow_mut().log.push(format!("    hero tasks {tasks:?}"));
                }
            }
        }
        if tick % 1200 == 0 {
            let mut r = report.borrow_mut();
            fill(&mut r, &a);
            r.unsupported = unsupported.iter().cloned().collect();
        }
    }
    let mut r = report.borrow_mut();
    fill(&mut r, &a);
    r.unsupported = unsupported.into_iter().collect();
    if r.result.is_empty() {
        r.result = match a.outcome {
            Some(true) => "win",
            Some(false) => "loss",
            None => "timeout",
        }
        .into();
    }
    Ok(())
}

// ------------------------------------------------------- every mission

/// A mission of the install: its folder and the edition that mounts it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub edition: u32,
    pub dir: String,
}

/// The 58 missions: single missions, the shop missions and the campaign
/// levels of the base game, then the campaign of each expansion (the
/// movie-only intros, the multiplayer maps and `map/testing` left out).
pub fn all_missions(game: &std::path::Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for ed in [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)] {
        let Ok(vfs) = Vfs::mount_install(game, ed) else { continue };
        let mut names: Vec<String> = vfs.names().into_iter().filter(|n| n.starts_with("map/") && n.ends_with(".mi")).map(str::to_owned).collect();
        names.sort();
        for n in names {
            let dir = n.rsplit_once('/').map_or("", |d| d.0).to_owned();
            let low = dir.to_ascii_lowercase();
            if low.contains("multiplayer") || low.starts_with("map/testing") || low.ends_with("/intro") {
                continue;
            }
            if !world::mission_file(&vfs, &dir).eq_ignore_ascii_case(&n) || !seen.insert(low) {
                continue;
            }
            out.push(Entry { edition: edition_num(ed), dir });
        }
    }
    out
}

/// One line of the summary table.
pub fn table_row(r: &Report) -> String {
    let name = r.mission.trim_start_matches("map/");
    let ed = if r.edition == 0 { "base".to_string() } else { format!("exp{}", r.edition) };
    let main: Vec<&QuestLine> = r.quests.iter().filter(|q| q.main).collect();
    let main_s = if main.is_empty() { "-".into() } else { format!("{}/{}", main.iter().filter(|q| q.state == "won").count(), main.len()) };
    let stalls = if r.stalls.is_empty() { "-".to_string() } else { r.stalls.iter().map(|s| format!("{:.0}s+{:.0}s", s.from_s, s.for_s)).collect::<Vec<_>>().join(" ") };
    format!(
        "| {name} | {ed} | {} | {:.0} | {}/{}/{} of {} | {main_s} | {} | {stalls} | {} | {} | {} | {} |",
        r.result,
        r.game_s / 60.0,
        r.quests_launched,
        r.quests_won,
        r.quests_lost,
        r.quests_total,
        r.panic.as_deref().map_or("-".into(), |p| p.replace('|', "/").chars().take(120).collect::<String>()),
        r.script_errors.len(),
        if r.unsupported.is_empty() { "-".into() } else { r.unsupported.join("; ") },
        r.desync.as_deref().unwrap_or("-"),
        r.save_load.as_deref().unwrap_or("-"),
    )
}

pub const TABLE_HEAD: &str = "| mission | ed. | result | game min | quests launched/won/lost of all | main won | panic | stalls (start+length) | script errors | unsupported | desync | save/load |\n|---|---|---|---|---|---|---|---|---|---|---|---|";

/// `--playthrough`: every mission as a child process (`--headless
/// --autoplay`), `jobs` at a time, each killed after `wall` seconds; the
/// reports land in `out` with `summary.md`.
pub fn playthrough(exe: &std::path::Path, game: &std::path::Path, jobs: usize, minutes: u32, out: &std::path::Path, only: Option<&str>, wall: u64, assist: bool) -> Result<Vec<Report>> {
    std::fs::create_dir_all(out)?;
    let list: Vec<Entry> = all_missions(game).into_iter().filter(|e| only.is_none_or(|o| e.dir.contains(o))).collect();
    eprintln!("{} missions, {jobs} at a time, {minutes} game minutes each", list.len());
    let queue = std::sync::Mutex::new(list.clone().into_iter().collect::<std::collections::VecDeque<_>>());
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let Some(e) = queue.lock().unwrap().pop_front() else { break };
                let file = out.join(format!("{}.json", e.dir.trim_start_matches("map/").replace('/', "__")));
                let mut cmd = std::process::Command::new(&exe);
                cmd.arg("--game").arg(game).arg("--headless").arg("--autoplay").arg(&e.dir).arg("--minutes").arg(minutes.to_string()).arg("--report").arg(&file);
                if assist {
                    cmd.arg("--assist");
                }
                if e.edition > 0 {
                    cmd.arg("--expansion").arg(e.edition.to_string());
                }
                cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
                }
                let _ = std::fs::remove_file(&file);
                let t0 = std::time::Instant::now();
                let status = match cmd.spawn() {
                    Ok(mut child) => loop {
                        if let Ok(Some(st)) = child.try_wait() {
                            break Some(st);
                        }
                        if t0.elapsed().as_secs() > wall {
                            let _ = child.kill();
                            let _ = child.wait();
                            break None;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    },
                    Err(_) => None,
                };
                let rep = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Report>(&b).ok()).unwrap_or_else(|| Report {
                    mission: e.dir.clone(),
                    edition: e.edition,
                    result: match status {
                        None => "hang (killed)".into(),
                        Some(st) => format!("crash ({st})"),
                    },
                    wall_s: t0.elapsed().as_secs_f64(),
                    ..Default::default()
                });
                eprintln!("{}", table_row(&rep));
                done.lock().unwrap().push(rep);
            });
        }
    });
    let mut reps = done.into_inner().unwrap();
    let order: Vec<Entry> = list;
    reps.sort_by_key(|r| order.iter().position(|e| e.dir == r.mission && e.edition == r.edition).unwrap_or(usize::MAX));
    let mut md = format!("{TABLE_HEAD}\n");
    for r in &reps {
        md.push_str(&table_row(r));
        md.push('\n');
    }
    std::fs::write(out.join("summary.md"), &md)?;
    Ok(reps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install() -> Option<std::path::PathBuf> {
        m2_launch::default_install()
    }

    /// A few missions for two game minutes each: no panic, no hang, no
    /// desync, and the bot gets something built and hired.
    #[test]
    fn autoplay_smoke() {
        let Some(game) = install() else {
            eprintln!("no install: skipping");
            return;
        };
        let o = Opts { minutes: 2, stall_minutes: 60, save_check: false, ..Default::default() };
        for (ed, dir) in [(Edition::Base, "map/single_missions/single_01"), (Edition::Base, "map/campaign_01/11_tutorial"), (Edition::Expansion(3), "map/campaign_exp_03/01_exp_03")] {
            let Ok(vfs) = Vfs::mount_install(&game, ed) else { continue };
            if !vfs.exists(&format!("{dir}/.heightmap")) {
                continue;
            }
            let r = run_caught(Arc::new(vfs), ed, dir, &o);
            eprintln!("{}", table_row(&r));
            assert!(r.panic.is_none(), "{dir}: {:?}", r.panic);
            assert!(matches!(r.result.as_str(), "win" | "loss" | "timeout"), "{dir}: {}", r.result);
            assert_eq!(r.desync.as_deref(), Some("ok"), "{dir}");
            assert!(r.commands.values().sum::<u32>() > 0, "{dir}: the bot gave no command");
        }
    }

    /// Every mission to the end or `M2_PLAYTHROUGH_MINUTES` (default 60),
    /// in parallel child processes of the release `m2` (set
    /// `M2_PLAYTHROUGH=1`; `M2_PLAYTHROUGH_ONLY` narrows the list).
    /// Fails on panics, hangs, desyncs and save/load mismatches.
    #[test]
    fn playthrough_all() {
        if std::env::var_os("M2_PLAYTHROUGH").is_none() {
            eprintln!("M2_PLAYTHROUGH not set: skipping");
            return;
        }
        let Some(game) = install() else { return };
        let minutes = std::env::var("M2_PLAYTHROUGH_MINUTES").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
        let only = std::env::var("M2_PLAYTHROUGH_ONLY").ok();
        let out = std::env::temp_dir().join("m2-playthrough");
        let jobs = std::thread::available_parallelism().map_or(4, |n| n.get().max(2) - 1);
        // The `m2` program next to this test binary (target/<profile>/deps/..).
        let exe = std::env::current_exe().unwrap().parent().and_then(|d| d.parent()).map(|d| d.join(if cfg!(windows) { "m2.exe" } else { "m2" })).unwrap();
        assert!(exe.exists(), "build the program first (cargo build -p m2 with the same profile): {}", exe.display());
        let assist = std::env::var_os("M2_PLAYTHROUGH_ASSIST").is_some();
        let reps = playthrough(&exe, &game, jobs, minutes, &out, only.as_deref(), 3600, assist).unwrap();
        let bad: Vec<String> = reps
            .iter()
            .filter(|r| r.panic.is_some() || !matches!(r.result.as_str(), "win" | "loss" | "timeout") || r.desync.as_deref().is_some_and(|d| d != "ok") || r.save_load.as_deref().is_some_and(|d| d != "ok"))
            .map(table_row)
            .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The bot on a mission list in this process (4 threads, no twins, no
    /// save check): `M2_FAIRSET="<edition>:map/<dir>,..."` (edition 0 base,
    /// N expansion N), `M2_FAIRMIN` minutes (90), `M2_FAIRLOG=1` prints the
    /// reports' logs. One `FAIR` line per mission and the win count.
    #[test]
    fn fair_set() {
        let Ok(list) = std::env::var("M2_FAIRSET") else { return };
        let game = install().unwrap();
        let minutes: u32 = std::env::var("M2_FAIRMIN").ok().and_then(|s| s.parse().ok()).unwrap_or(90);
        let items: Vec<String> = list.split(',').map(String::from).collect();
        let next = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let hs: Vec<_> = (0..4).map(|_| {
            let (items, next, out, game) = (items.clone(), next.clone(), out.clone(), game.clone());
            std::thread::spawn(move || loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(it) = items.get(i) else { break };
                let (ed, dir) = it.split_once(':').unwrap();
                let ed = match ed { "0" => Edition::Base, n => Edition::Expansion(n.parse().unwrap()) };
                let vfs = Arc::new(Vfs::mount_install(&game, ed).unwrap());
                let o = Opts { minutes, stall_minutes: 120, desync: false, save_check: false, ..Default::default() };
                let r = run_caught(vfs, ed, dir, &o);
                if std::env::var_os("M2_FAIRLOG").is_some() { for l in &r.log { println!("LOG {dir} {l}"); } }
                let fl = |k: &str| r.commands.get(k).copied().unwrap_or(0);
                out.lock().unwrap().push(format!("{dir} {} {:.0}s quests {}/{} heroes_max {} flags {} hire {}", r.result, r.game_s, r.quests_won, r.quests_total, r.heroes_max, fl("attack flag") + fl("explore flag") + fl("protect flag"), fl("hire")));
            })
        }).collect();
        for h in hs { h.join().unwrap(); }
        let mut v = out.lock().unwrap().clone();
        v.sort();
        for l in &v { println!("FAIR {l}"); }
        println!("FAIR wins {}", v.iter().filter(|l| l.contains(" win ")).count());
    }
}
