//! The port's side of `tools/oracle/record_siege.js`: a mission played with
//! no player action but message boxes closed at once (record_quests.js
//! `CLOSE_BOXES`), traced in the recorder's line format, and the comparison
//! of the two (docs/missions.md §8).
//!
//! `m2 --headless --siege DIR [--expansion N] --minutes M --out trace.jsonl`
//! writes the port's trace; `siege_replay` compares it with a game
//! recording.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::{Context, Result};
use m2_vfs::Vfs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::world::{self, Command, Kind, World};

/// One line of a siege trace (game or port).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "ev", rename_all = "lowercase")]
pub enum Line {
    New { t: i64, id: Value, n: String, x: f32, y: f32, hp: f32, max: f32, lvl: i64 },
    Gone { t: i64, id: Value, n: String, x: f32, y: f32, hp: f32 },
    Dead { t: i64, id: Value, n: String, x: f32, y: f32 },
    Castle { t: i64, hp: f32, max: f32 },
    Snap { t: i64, u: Vec<(Value, String, f32, f32, f32, f32, i64)> },
    /// The port only: a hit (attacker, target, the target's health lost in
    /// that quant).
    Hit {
        t: i64,
        an: String,
        tn: String,
        dmg: f32,
        #[serde(default)]
        a: u32,
        #[serde(default)]
        g: u32,
    },
    /// The port only: the synced generator [state, counter] each quant
    /// with a hit or a new entity.
    Rng { t: i64, rng: [u32; 2] },
    /// The player's treasury every 5 s (tools/oracle/record_gold.js).
    Gold { t: i64, g: f32 },
}

fn r1(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Play `dir` for `ms` game milliseconds without player actions (boxes
/// closed at once) and trace it.
pub fn play(vfs: Arc<Vfs>, dir: &str, seed: u32, ms: i64) -> Result<Vec<Line>> {
    let water = crate::mprun::water(&vfs, dir)?;
    // `M2_RNG_LOG=1`: the synced counter after the load and after each quant
    // that moved it, and the draws by port source line (any generator) at
    // the load and over the run, on stderr (compare tools/oracle/record_rng.js).
    let rng_log = std::env::var_os("M2_RNG_LOG").is_some();
    m2_sim::num::draw_sites::enable(rng_log);
    let mut w = World::load(vfs.clone(), dir, water, seed).with_context(|| format!("loading {dir}"))?;
    let mut out = Vec::new();
    let mut known: HashMap<u32, (String, f32, bool)> = HashMap::new();
    let mut castle_hp: Option<f32> = None;
    let mut last_snap = -1i64;
    let player = w.player;
    // `M2_SIEGE_PROBE=raw`: the units of that def every 2 s on stderr.
    let probe = std::env::var("M2_SIEGE_PROBE").ok();
    // `M2_SIEGE_TOWN=file`: once a second every peasant, guard and taxer
    // with its task and whether it is inside a building (compare with
    // tools/oracle/record_town.js).
    let mut town = std::env::var("M2_SIEGE_TOWN").ok().and_then(|f| std::fs::File::create(f).ok()).map(std::io::BufWriter::new);
    // `M2_SIEGE_KILL=raw@seconds`: kill every unit or building of that
    // def at that game time (an experiment, not a recording input).
    let kill = std::env::var("M2_SIEGE_KILL").ok().and_then(|s| s.split_once('@').map(|(r, t)| (r.to_owned(), t.parse::<f64>().unwrap_or(0.0) as i64 * 1000)));
    // `M2_SIEGE_SPAWN="raw n x y; ..."` at 2 s: units for the player, as
    // exec.js `spawnat raw player n x y` (SpawnCrowdUserAction 0x560610,
    // apply 0x5622c0) puts them, for an experiment with heroes.
    let spawns: Vec<(String, u32, m2_sim::loco::V2)> = std::env::var("M2_SIEGE_SPAWN")
        .ok()
        .map(|s| {
            s.split(';')
                .filter_map(|p| {
                    let f: Vec<&str> = p.split_whitespace().collect();
                    (f.len() == 4).then(|| (f[0].to_owned(), f[1].parse().unwrap_or(1), m2_sim::loco::V2::new(f[2].parse().unwrap_or(0.0), f[3].parse().unwrap_or(0.0))))
                })
                .collect()
        })
        .unwrap_or_default();
    // `M2_KINGDOM_AI=<delay>`: the game's own Kingdom Bot plays the player
    // (as `m2KingdomAI <delay>` in the game; crate::kingdom_bot).
    let mut kbot = crate::kingdom_bot::KingdomBot::from_env();
    let mut sites: BTreeMap<String, u64> = BTreeMap::new();
    if rng_log {
        eprintln!("rng load c={} s={}", w.rng.counter, w.rng.state);
        for (k, n) in m2_sim::num::draw_sites::take() {
            eprintln!("rng load site {k} {n}");
        }
    }
    let mut rng_c = w.rng.counter;
    loop {
        if let Some((raw, at)) = &kill {
            if w.now() <= *at && w.now() + world::TICK_MS as i64 > *at {
                let ids: Vec<_> = w.ents.values().filter(|e| e.alive && &e.def.name == raw).map(|e| e.id).collect();
                for id in ids {
                    w.kill(id, None);
                }
            }
        }
        if w.mission.messages_open() > 0 || !w.script.boxes.is_empty() {
            w.command(&Command::CloseMessage);
        }
        if w.now() < 2000 && w.now() + world::TICK_MS as i64 >= 2000 {
            for (raw, n, at) in &spawns {
                for _ in 0..*n {
                    if w.spawn_unit_at(raw, *at, player, None).is_none() {
                        eprintln!("siege spawn: no def {raw}");
                    }
                }
            }
        }
        if let Some(kb) = kbot.as_mut() {
            for c in kb.quant(&mut w) {
                if std::env::var_os("M2_SIEGE_DEBUG").is_some() {
                    eprintln!("{:.1}s {c:?} (gold {:.0})", w.now() as f64 / 1000.0, w.treasury(w.player));
                }
                w.command(&c);
            }
        }
        w.quant(world::TICK_MS);
        let t = w.now();
        if std::env::var_os("M2_REFLEX_DEBUG").is_some() {
            for e in w.ents.values().filter(|e| e.alive && e.def.name.starts_with("hero_")) {
                if let Some(u) = e.unit.as_ref().filter(|u| u.behaviour.as_ref().is_some_and(|b| b.is_safety_mode)) {
                    eprintln!("safe {t} {} {} ({:.2},{:.2}) hp {:.1} task {:?} target {:?} fight {} body {:?}", e.id, e.def.name, e.pos.x, e.pos.y, e.hp, u.task.as_ref().map(|t| t.kind), u.task.as_ref().and_then(|t| t.target), u.task.as_ref().is_some_and(|t| t.fight.is_some()), u.task.as_ref().map(|t| format!("{:?}", t.body).chars().take(120).collect::<String>()));
                }
            }
        }
        if rng_log && w.rng.counter != rng_c {
            eprintln!("rng t={t} c={} +{}", w.rng.counter, w.rng.counter.wrapping_sub(rng_c));
            rng_c = w.rng.counter;
        }
        if rng_log {
            let q = m2_sim::num::draw_sites::take();
            if t <= 2000 && !q.is_empty() {
                eprintln!("rng quant t={t} {}", q.iter().map(|(k, n)| format!("{}:{n}", k.rsplit(['/', '\\']).take(2).collect::<Vec<_>>().join("<"))).collect::<Vec<_>>().join(" "));
            }
            for (k, n) in q {
                *sites.entry(k).or_default() += n;
            }
        }
        let mut hit_seen = std::collections::HashSet::new();
        for ev in std::mem::take(&mut w.events) {
            if let world::Event::Hit { target, attacker } = ev {
                let (Some(a), Some(tg)) = (w.ents.get(&attacker), w.ents.get(&target)) else { continue };
                let before = known.get(&target).map_or(tg.hp, |k| k.1);
                let dmg = if hit_seen.insert(target) { (before - if tg.alive { tg.hp } else { 0.0 }).max(0.0) } else { 0.0 };
                out.push(Line::Hit { t, an: a.def.name.clone(), tn: tg.def.name.clone(), dmg: r1(dmg), a: attacker as u32, g: target as u32 });
            }
        }
        let mut seen = Vec::new();
        for e in w.ents.values() {
            if e.max_hp <= 0.0 || !(e.kind == Kind::Building || e.is_unit()) || e.def.name == "chest" {
                continue;
            }
            seen.push(e.id);
            match known.get_mut(&(e.id)) {
                None => {
                    known.insert(e.id, (e.def.name.clone(), e.hp, e.alive));
                    if e.alive {
                        out.push(Line::New { t, id: json!(e.id), n: e.def.name.clone(), x: r1(e.pos.x), y: r1(e.pos.y), hp: r1(e.hp), max: r1(e.max_hp), lvl: e.level as i64 });
                    }
                }
                Some(k) => {
                    if k.2 && !e.alive {
                        out.push(Line::Dead { t, id: json!(e.id), n: e.def.name.clone(), x: r1(e.pos.x), y: r1(e.pos.y) });
                    }
                    k.1 = e.hp;
                    k.2 = e.alive;
                }
            }
        }
        seen.sort_unstable();
        let gone: Vec<u32> = known.keys().filter(|k| seen.binary_search(k).is_err()).copied().collect();
        for g in gone {
            let (n, hp, _) = known.remove(&g).unwrap();
            out.push(Line::Gone { t, id: json!(g), n, x: 0.0, y: 0.0, hp: r1(hp) });
        }
        if let Some(c) = w.ents.values().filter(|e| e.kingdom.is_some() && e.kingdom == player && e.has_class("castle")).min_by_key(|e| e.id) {
            let hp = r1(if c.alive { c.hp } else { 0.0 });
            if castle_hp != Some(hp) {
                castle_hp = Some(hp);
                out.push(Line::Castle { t, hp, max: r1(c.max_hp) });
            }
        }
        if out.last().is_some_and(|l| matches!(l, Line::Hit { t: x, .. } | Line::New { t: x, .. } if *x == t)) {
            out.push(Line::Rng { t, rng: [w.rng.state, w.rng.counter] });
        }
        if let Some(f) = town.as_mut().filter(|_| t % 1000 == 0) {
            use std::io::Write;
            for e in w.ents.values().filter(|e| e.alive && matches!(e.def.name.as_str(), "peasant_male" | "peasant_female" | "guard_veteran" | "taxer")) {
                let u = e.unit.as_ref();
                let task = u.and_then(|u| u.task.as_ref()).map(|t| format!("{:?}", t.kind)).unwrap_or_default();
                let fight = u.and_then(|u| u.task.as_ref()).is_some_and(|t| t.fight.is_some());
                let _ = writeln!(f, "{}", json!({"ev": "q", "t": t, "e": e.id, "name": e.def.name, "pos": [r1(e.pos.x), r1(e.pos.y)], "task": task, "fight": fight, "in": e.inside.is_some(), "sm": u.and_then(|u| u.behaviour.as_ref()).is_some_and(|b| b.is_safety_mode), "safe": w.is_safe(e.id), "hp": r1(e.hp)}));
            }
        }
        if let Some(f) = town.as_mut().filter(|_| t % 1000 == 0) {
            use std::io::Write;
            for e in w.ents.values().filter(|e| e.alive && e.kind == world::Kind::Building && e.kingdom == w.player && e.max_hp > 0.0) {
                let _ = writeln!(f, "{}", json!({"ev": "b", "t": t, "e": e.id, "name": e.def.name, "hp": r1(e.hp), "mood": r1(e.mood), "f": e.mood_factor}));
            }
        }
        if let Some(raw) = probe.as_deref().filter(|_| t % 2000 == 0) {
            for e in w.ents.values().filter(|e| e.alive && e.def.name == raw) {
                let u = e.unit.as_ref();
                let task = u.and_then(|u| u.task.as_ref());
                let label = task.map(|t| world::ai::label(t.kind)).unwrap_or("-");
                let fight = task.and_then(|t| t.fight.as_ref()).and_then(|f| w.ents.get(&f.target)).map(|x| format!("{}#{}{} d{:.0}", x.def.name, x.id, if x.inside.is_some() { "(in)" } else { "" }, ((x.pos.x - e.pos.x).powi(2) + (x.pos.y - e.pos.y).powi(2)).sqrt()));
                let strat = u.and_then(|u| u.behaviour.as_ref()).map(|b| format!("{:?}", b.current_strategy)).unwrap_or_default();
                let mot = u.and_then(|u| u.motivator.as_ref()).map(|m| format!("{:?} c{:?} v[{:.0},{:.0}] r{:?}", m.current, m.counters, m.values[0].value, m.values[1].value, m.refresh)).unwrap_or_default();
                let offers: Vec<String> = world::ability::attack_offers(&w, e.id).iter().take(6).map(|(a, c)| format!("{}#{c}:{a:.1}", w.ents.get(c).map_or("?", |x| x.def.name.as_str()))).collect();
                eprintln!("  offers {offers:?}");
                eprintln!("{:.1}s {}#{} ({:.0},{:.0}) hp {:.0} task {label} target {:?} fight {fight:?} {strat} {mot} order {:?}", t as f64 / 1000.0, raw, e.id, e.pos.x, e.pos.y, e.hp, task.and_then(|t| t.target).and_then(|x| w.ents.get(&x)).map(|x| x.def.name.clone()), w.script.orders.get(&e.id).is_some());
            }
        }
        if last_snap < 0 || t - last_snap >= 5000 {
            last_snap = t;
            out.push(Line::Gold { t, g: r1(w.treasury(player)) });
            let mut u: Vec<_> = w
                .ents
                .values()
                .filter(|e| e.alive && e.max_hp > 0.0 && (e.kind == Kind::Building || e.is_unit()) && e.def.name != "chest")
                .map(|e| (json!(e.id), e.def.name.clone(), r1(e.pos.x), r1(e.pos.y), r1(e.hp), r1(e.max_hp), e.level as i64))
                .collect();
            u.sort_by(|a, b| a.1.cmp(&b.1));
            out.push(Line::Snap { t, u });
        }
        if t >= ms || w.outcome.is_some() {
            break;
        }
    }
    let mut v: Vec<_> = sites.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n) in v {
        eprintln!("rng run site {k} {n}");
    }
    m2_sim::num::draw_sites::enable(false);
    Ok(out)
}

pub fn read(path: &str) -> Result<Vec<Line>> {
    let text = std::fs::read_to_string(path).with_context(|| path.to_owned())?;
    Ok(text.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect())
}

pub fn write(path: &str, lines: &[Line]) -> Result<()> {
    let mut s = String::new();
    for l in lines {
        s.push_str(&serde_json::to_string(l)?);
        s.push('\n');
    }
    std::fs::write(path, s)?;
    Ok(())
}

/// What the comparison looks at.
#[derive(Debug, Default)]
pub struct Summary {
    /// When the player's castle died (its `dead` line; the game's castle
    /// health stops just above 0, e.g. 0.94).
    pub castle_fall: Option<i64>,
    /// Castle health at whole 30 s marks.
    pub castle_at: BTreeMap<i64, f32>,
    /// Units that appeared after the start, by name: (time, max health, level).
    pub spawns: BTreeMap<String, Vec<(i64, f32, i64)>>,
    /// Deaths by name: times.
    pub deaths: BTreeMap<String, Vec<i64>>,
    /// Spawn groups: units appearing within 1 s of each other.
    pub groups: Vec<(i64, Vec<String>)>,
}

pub fn summary(lines: &[Line]) -> Summary {
    let mut s = Summary::default();
    let mut hp = None;
    let mut next_mark = 0i64;
    let mut castle_series = Vec::new();
    for l in lines {
        match l {
            Line::Castle { t, hp: h, .. } => {
                castle_series.push((*t, *h));
                hp = Some(*h);
            }
            Line::New { t, n, max, lvl, .. } if *t > 1000 => {
                s.spawns.entry(n.clone()).or_default().push((*t, *max, *lvl));
                match s.groups.last_mut() {
                    Some((gt, g)) if *t - *gt <= 1000 => g.push(n.clone()),
                    _ => s.groups.push((*t, vec![n.clone()])),
                }
            }
            Line::Dead { t, n, .. } => {
                if n == "castle" && s.castle_fall.is_none() {
                    s.castle_fall = Some(*t);
                }
                s.deaths.entry(n.clone()).or_default().push(*t)
            }
            _ => {}
        }
    }
    let _ = hp;
    let end = castle_series.last().map_or(0, |c| c.0);
    let mut i = 0;
    let mut cur = castle_series.first().map_or(0.0, |c| c.1);
    while next_mark <= end {
        while i < castle_series.len() && castle_series[i].0 <= next_mark {
            cur = castle_series[i].1;
            i += 1;
        }
        s.castle_at.insert(next_mark / 1000, cur);
        next_mark += 30_000;
    }
    s
}

/// A side-by-side text report of two traces.
pub fn compare(game: &[Line], port: &[Line]) -> String {
    let (g, p) = (summary(game), summary(port));
    let mut o = String::new();
    let f = |v: Option<i64>| v.map_or("-".to_string(), |t| format!("{:.2} s", t as f64 / 1000.0));
    o += &format!("castle falls: game {}, port {}\n", f(g.castle_fall), f(p.castle_fall));
    o += "castle health (s: game / port)\n";
    for (t, gh) in &g.castle_at {
        o += &format!("  {t:4}: {gh:7.1} / {}\n", p.castle_at.get(t).map_or("-".into(), |v| format!("{v:.1}")));
    }
    o += "spawn groups (game | port)\n";
    let n = g.groups.len().max(p.groups.len());
    for i in 0..n {
        let s = |gr: Option<&(i64, Vec<String>)>| gr.map_or("-".to_string(), |(t, v)| format!("{:8.2} {}", *t as f64 / 1000.0, v.join(" ")));
        o += &format!("  {:60} | {}\n", s(g.groups.get(i)), s(p.groups.get(i)));
    }
    o += "spawned units (name: count, max health, level | port)\n";
    let names: std::collections::BTreeSet<&String> = g.spawns.keys().chain(p.spawns.keys()).collect();
    for n in names {
        let d = |m: &BTreeMap<String, Vec<(i64, f32, i64)>>| {
            m.get(n).map_or("-".to_string(), |v| {
                let hp: Vec<String> = v.iter().map(|x| format!("{:.0}", x.1)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                let l: Vec<String> = v.iter().map(|x| x.2.to_string()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                format!("{} hp {} L{}", v.len(), hp.join("/"), l.join("/"))
            })
        };
        o += &format!("  {n:28} {:28} | {}\n", d(&g.spawns), d(&p.spawns));
    }
    o += "deaths (name: count, first..last s | port)\n";
    let names: std::collections::BTreeSet<&String> = g.deaths.keys().chain(p.deaths.keys()).collect();
    for n in names {
        let d = |m: &BTreeMap<String, Vec<i64>>| m.get(n).map_or("-".to_string(), |v| format!("{} {:.0}..{:.0}", v.len(), v[0] as f64 / 1000.0, *v.last().unwrap() as f64 / 1000.0));
        o += &format!("  {n:28} {:20} | {}\n", d(&g.deaths), d(&p.deaths));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The port against real-game siege recordings (`record_siege.js`,
    /// docs/missions.md §8). Set `M2_SIEGE_RECORDINGS` to the folder with
    /// `siege-single_03-45140-siege.jsonl` / `siege-single_02-32960-siege.jsonl`
    /// (target/oracle-recordings); each takes a few seconds of 15 game minutes.
    #[test]
    fn siege_replay() {
        let Some(dir) = std::env::var_os("M2_SIEGE_RECORDINGS") else {
            eprintln!("M2_SIEGE_RECORDINGS not set: skipping");
            return;
        };
        let Some(game) = m2_launch::default_install() else { return };
        let vfs = Arc::new(Vfs::mount_install(&game, m2_vfs::Edition::Base).expect("mount"));
        for (mission, file) in [("single_missions/single_03", "siege-single_03-45140-siege.jsonl"), ("single_missions/single_02", "siege-single_02-32960-siege.jsonl")] {
            let path = std::path::Path::new(&dir).join(file);
            let Ok(g) = read(&path.to_string_lossy()) else {
                eprintln!("{} missing: skipping", path.display());
                continue;
            };
            let map = crate::game::map_dir(&vfs, mission).expect("map");
            let p = play(vfs.clone(), &map, 1, 15 * 60_000).expect("play");
            let (gs, ps) = (summary(&g), summary(&p));
            // Every monster kind both sides spawned has the game's max health
            // and level (spawn programs keep the def's level, 0x56a820).
            let mut kinds = 0;
            for (n, gv) in &gs.spawns {
                let Some(pv) = ps.spawns.get(n) else { continue };
                if n.starts_with("peasant") || n == "taxer" || n == "guard_veteran" {
                    continue;
                }
                assert_eq!((gv[0].1, gv[0].2), (pv[0].1, pv[0].2), "{mission}: {n} max health and level");
                // The first wave comes within a second of the game's.
                assert!((gv[0].0 - pv[0].0).abs() <= 1000, "{mission}: first {n} at {} vs {}", gv[0].0, pv[0].0);
                kinds += 1;
            }
            assert!(kinds >= 3, "{mission}: {kinds} monster kinds compared");
            // Lair units appear where the game's do (no door bone: the
            // model's side axis, 4.5 m out).
            let first = |l: &[Line]| -> Vec<(f32, f32)> {
                let t0 = l.iter().find_map(|x| match x {
                    Line::New { t, n, .. } if *t > 1000 && (n.starts_with("beast_") || n.starts_with("fantasy_") || n.starts_with("undead_")) => Some(*t),
                    _ => None,
                });
                l.iter()
                    .filter_map(|x| match x {
                        Line::New { t, n, x, y, .. } if t0.is_some_and(|t0| *t >= t0 && *t - t0 <= 1000) && !n.starts_with("peasant") => Some((*x, *y)),
                        _ => None,
                    })
                    .collect()
            };
            let (gp, pp) = (first(&g), first(&p));
            for (x, y) in &gp {
                assert!(pp.iter().any(|q| (q.0 - x).hypot(q.1 - y) < 2.0), "{mission}: no port spawn near the game's ({x}, {y}) in {pp:?}");
            }
            // The castle holds at least as long as 60 % of the game's run.
            if let (Some(gf), Some(pf)) = (gs.castle_fall, ps.castle_fall) {
                assert!(pf as f64 >= gf as f64 * 0.6, "{mission}: castle fell at {pf} (game {gf})");
            }
        }
    }

    /// The castle's fall time against every real-game recording of the
    /// mission in `M2_SIEGE_RECORDINGS` (`*-single_0N-<pid>-siege.jsonl`).
    /// A siege is chaotic (the game's own single_02 castle fell at 523, 833,
    /// 1071 and 1179 s: house sites, decoys and repairs differ run to run), so the
    /// port's mean over twelve seeds is held to the game's mean, within 10 %
    /// or two standard errors of the game's mean, whichever is wider.
    #[test]
    fn siege_castle_fall() {
        let Some(dir) = std::env::var_os("M2_SIEGE_RECORDINGS") else {
            eprintln!("M2_SIEGE_RECORDINGS not set: skipping");
            return;
        };
        let Some(game) = m2_launch::default_install() else { return };
        let vfs = Arc::new(Vfs::mount_install(&game, m2_vfs::Edition::Base).expect("mount"));
        const CAP: i64 = 25 * 60_000;
        let mut bad = Vec::new();
        for (mission, tag, tol) in [("single_missions/single_02", "-single_02-", 0.10), ("single_missions/single_03", "-single_03-", 0.10)] {
            let mut g = Vec::new();
            for f in std::fs::read_dir(&dir).expect("recordings").flatten() {
                let n = f.file_name().to_string_lossy().into_owned();
                if n.contains(tag) && n.ends_with("-siege.jsonl") {
                    if let Some(t) = read(&f.path().to_string_lossy()).ok().and_then(|l| summary(&l).castle_fall) {
                        g.push(t);
                    }
                }
            }
            if g.len() < 2 {
                eprintln!("{mission}: {} game castle falls recorded: skipping", g.len());
                continue;
            }
            let map = crate::game::map_dir(&vfs, mission).expect("map");
            let p: Vec<i64> = std::thread::scope(|s| {
                let hs: Vec<_> = (1..=12u32)
                    .map(|seed| {
                        let (vfs, map) = (vfs.clone(), map.clone());
                        s.spawn(move || summary(&play(vfs, &map, seed, CAP).expect("play")).castle_fall.unwrap_or(CAP))
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let mean = |v: &[i64]| v.iter().sum::<i64>() as f64 / v.len() as f64;
            let (gm, pm) = (mean(&g), mean(&p));
            // The game's own runs spread widely, so a mean of a few
            // recordings is only known to about its standard error: the port
            // must be within the tolerance or two standard errors of it.
            let sd = (g.iter().map(|&x| (x as f64 - gm).powi(2)).sum::<f64>() / (g.len() - 1) as f64).sqrt();
            let allow = (gm * tol).max(2.0 * sd / (g.len() as f64).sqrt());
            eprintln!("{mission}: castle falls game {g:?} mean {gm:.0} (allowed ±{allow:.0}), port {p:?} mean {pm:.0}");
            if (pm - gm).abs() > allow {
                bad.push(format!("{mission}: port mean castle fall {pm:.0} ms vs the game's {gm:.0} ms"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("; "));
    }
}
