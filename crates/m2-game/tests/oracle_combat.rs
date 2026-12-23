//! Replays a tools/oracle/record_combat.js recording against m2_sim::combat
//! and m2_game::combat: ComputeHit 0x4d2730 (raw damage, damage after
//! defence, experience), AddExperience 0x56a460 / CheckLevelUp 0x56a160,
//! Health::SetMax 0x56d5b0 on level up (and the hero health formula
//! 0x66ca40 at the new level) and Health::SetValue 0x56d260. Set
//! M2_COMBAT_RECORDING to the jsonl file (several joined by `;`); without
//! it, or without the install, the test does nothing.

mod common;

use std::collections::HashMap;

use common::{arr, ev, f, i, s, u, Tally};
use m2_def::{EntityDef, RpgTable};
use m2_game::combat::{rpg_of, AttackAnims};
use m2_sim::combat::{compute_hit, roll_random_stats, Channel, Health, Level, Rpg, Stats};
use m2_sim::num::st;
use serde_json::Value;

/// `m2LevelUpSpeed` as the shipped interface/cs/m2gameconst.con sets it.
const LEVEL_UP_SPEED: f32 = 6.0;

struct Defs {
    vfs: m2_vfs::Vfs,
    table: RpgTable,
    paths: HashMap<String, String>,
    cache: HashMap<String, Option<(EntityDef, AttackAnims)>>,
}

impl Defs {
    fn get(&mut self, name: &str) -> Option<&(EntityDef, AttackAnims)> {
        if !self.cache.contains_key(name) {
            let d = self.paths.get(name).and_then(|p| EntityDef::load(&self.vfs, p, Some(&self.table)).ok()).map(|d| {
                let a = AttackAnims::load(&self.vfs, &d);
                (d, a)
            });
            self.cache.insert(name.to_owned(), d);
        }
        self.cache[name].as_ref()
    }
    fn rpg(&mut self, name: &str, level: i64, rnd: &Value) -> Option<Rpg> {
        let (d, _) = self.get(name)?;
        let mut r = rpg_of(d.rpg.as_ref()?, d.has_class("hero"), level as u32);
        if let Some(a) = rnd.as_array() {
            for k in 0..4 {
                r.rnd.stat[k] = f(&a[k]);
            }
        }
        Some(r)
    }
    /// As [`Defs::rpg`], with the recorded cache block when the record has one.
    fn rpg_cached(&mut self, name: &str, level: i64, rnd: &Value, cache: &Value) -> Option<Rpg> {
        let mut r = self.rpg(name, level, rnd)?;
        if let Some(c) = stats_of(cache) {
            r.cache = c;
        }
        Some(r)
    }
}

/// A recorded 14-float RPG block (str agi int sta maxHealth maxMana movement
/// dps[3] defence[3] frequencyFactor), raw bits.
pub fn stats_of(v: &Value) -> Option<Stats> {
    let a = v.as_array()?;
    let g = |k: usize| f(&a[k]);
    Some(Stats {
        stat: [g(0), g(1), g(2), g(3)],
        max_health: g(4),
        max_mana: g(5),
        movement: g(6),
        dps: [g(7), g(8), g(9)],
        defence: [g(10), g(11), g(12)],
        frequency_factor: g(13),
    })
}

#[test]
fn combat_matches_recording() {
    let Ok(var) = std::env::var("M2_COMBAT_RECORDING") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let table = RpgTable::load(&vfs).unwrap();
    let paths = vfs
        .names()
        .into_iter()
        .filter(|n| (n.starts_with("entity/units/") || n.starts_with("entity/buildings/")) && n.ends_with(".def"))
        .map(|n| (n.rsplit('/').next().unwrap().trim_end_matches(".def").to_owned(), n.to_owned()))
        .collect();
    let mut defs = Defs { vfs, table, paths, cache: HashMap::new() };
    let mut t = Tally::default();
    // Random stat blocks by entity, from the hit records.
    let mut rnd: HashMap<String, Value> = HashMap::new();
    // Random blocks rolled at spawn (0x66c840), by entity.
    let mut rolled: HashMap<String, Value> = HashMap::new();
    // Hits that differ although both cache blocks were recorded.
    let mut bad_cached = 0usize;
    // Unmatched hits by attacker (items, perks and spells change the cache block).
    let mut odd: std::collections::BTreeMap<String, usize> = Default::default();
    let files: Vec<&str> = var.split(';').collect();
    let known = common::random_blocks(&files);
    for file in var.split(';') {
        let game = common::game_of(file);
        let lines = common::read(file);
        for (ln, v) in lines.iter().enumerate() {
            let line = ln + 1;
            match ev(v) {
                "hit" => {
                    if v["exp"].is_null() || v["al"].is_null() || v["tl"].is_null() {
                        t.add("hit: incomplete record");
                        continue;
                    }
                    // The random block: the record's, else the entity's spawn roll.
                    let known = |e: &Value, n: &Value| known.get(&(game.clone(), s(e).to_owned(), s(n).to_owned())).cloned().unwrap_or(Value::Null);
                    let ar = if v["ar"].is_null() { rolled.get(s(&v["att"])).cloned().unwrap_or_else(|| known(&v["att"], &v["an"])) } else { v["ar"].clone() };
                    let tr = if v["tr"].is_null() { rolled.get(s(&v["tgt"])).cloned().unwrap_or_else(|| known(&v["tgt"], &v["tn"])) } else { v["tr"].clone() };
                    if v["ar"].is_null() && !ar.is_null() {
                        t.add("hit: random block from the same entity elsewhere in the game");
                    }
                    for (e, r) in [(&v["att"], &ar), (&v["tgt"], &tr)] {
                        if let (Some(r0), false) = (rolled.get(s(e)), r.is_null()) {
                            assert_eq!(r0, r, "line {line}: random block differs from the spawn roll ({v})");
                            t.add("hit: random block is the spawn roll");
                        }
                    }
                    rnd.insert(s(&v["att"]).to_owned(), ar.clone());
                    rnd.insert(s(&v["tgt"]).to_owned(), tr.clone());
                    let a = arr(&v["args"]);
                    let (div, skill, smod) = (f(&a[2]), u(&a[3]), f(&a[4]));
                    let ch = match skill {
                        1 => Channel::Missile,
                        2 => Channel::Magic,
                        _ => Channel::Melee,
                    };
                    // The cache blocks (records with `as`; the first version of the
                    // recorder read ac/tc at a wrong offset).
                    let (ac, tc) = if v["as"].is_null() { (Value::Null, Value::Null) } else { (v["ac"].clone(), v["tc"].clone()) };
                    let cached = !ac.is_null() && !tc.is_null();
                    let (Some(att), Some(tgt)) = (defs.rpg_cached(s(&v["an"]), i(&v["al"]), &ar, &ac), defs.rpg_cached(s(&v["tn"]), i(&v["tl"]), &tr, &tc)) else {
                        t.add("hit: def without rpg row");
                        continue;
                    };
                    let h = compute_hit(&att, &tgt, ch, smod, div, 0.0, LEVEL_UP_SPEED);
                    let raw = st(att.frequency_factor() as f64 * att.dps(ch) as f64 * smod as f64 / div as f64);
                    if raw.to_bits() != u(&v["raw"]) {
                        // Items or perks change the cache block; old records lack it.
                        if cached && !ar.is_null() {
                            eprintln!("line {line}: raw {} want {} (dps {}) {} L{} skill {skill} smod {smod}", raw, f(&v["raw"]), att.dps(ch), s(&v["an"]), i(&v["al"]));
                            bad_cached += 1;
                        }
                        t.add("hit: raw differs from base + random (cache)");
                        *odd.entry(format!("raw {} L{} skill {skill}", s(&v["an"]), i(&v["al"]))).or_insert(0usize) += 1;
                        continue;
                    }
                    // Damage from the recorded raw value and the target's base defence.
                    if h.dmg.to_bits() != u(&v["dmg"]) {
                        if cached {
                            eprintln!("line {line}: damage {} want {} {} -> {}", h.dmg, f(&v["dmg"]), s(&v["an"]), s(&v["tn"]));
                            bad_cached += 1;
                        }
                        t.add("hit: damage differs (target cache)");
                        *odd.entry(format!("dmg {} -> {}", s(&v["an"]), s(&v["tn"]))).or_insert(0usize) += 1;
                        continue;
                    }
                    t.add("hit: raw and damage match");
                    if cached {
                        t.add("hit: raw and damage match with the recorded cache");
                    }
                    // Experience: one of the attacker's attack clip durations.
                    let clips: Vec<m2_game::combat::AttackClip> = defs.get(s(&v["an"])).map(|(_, an)| an.by_tag.values().flatten().cloned().collect()).unwrap_or_default();
                    let want = u(&v["exp"]);
                    let ex = |d: f64| compute_hit(&att, &tgt, ch, smod, div, d, LEVEL_UP_SPEED).exp.to_bits() == want;
                    let ok = ex(0.0) || clips.iter().any(|c| ex(c.duration));
                    if !ok {
                        let variants: [(&'static str, fn(&m2_game::combat::AttackClip) -> f64); 4] = [
                            ("exp variant: st(frames/(fps*speed))", |c| st(c.frames as f64 / (c.fps as f64 * c.speed as f64)) as f64),
                            ("exp variant: st(st(frames/fps)/speed)", |c| st(st(c.frames as f64 / c.fps as f64) as f64 / c.speed as f64) as f64),
                            ("exp variant: (frames-1)/fps/speed", |c| st((c.frames as f64 - 1.0) / c.fps as f64) as f64 / c.speed as f64),
                            ("exp variant: frames/fps/speed unrounded", |c| c.frames as f64 / c.fps as f64 / c.speed as f64),
                        ];
                        let mut any = false;
                        for (k, fv) in variants {
                            if clips.iter().any(|c| ex(fv(c))) {
                                t.add(k);
                                any = true;
                            }
                        }
                        if !any {
                            eprintln!("line {line}: experience {} from none of {:?} ({v})", f(&v["exp"]), clips.iter().map(|c| (c.clip.as_str(), c.frames, c.fps, c.speed)).collect::<Vec<_>>());
                        }
                    }
                    t.add(if ok { "hit: experience matches a clip duration" } else { "hit: experience differs" });
                }
                "roll" => {
                    if v["rnd"].is_null() {
                        continue;
                    }
                    // 0x66c840: four synced draws from the recorded generator.
                    let base: Vec<f32> = arr(&v["base"]).iter().map(f).collect();
                    let mut g = common::rng(&v["rng0"]);
                    let got = roll_random_stats([base[0], base[1], base[2], base[3]], &mut g);
                    let want: Vec<u32> = arr(&v["rnd"]).iter().map(u).collect();
                    assert_eq!(got.map(f32::to_bits).to_vec(), want, "line {line}: random stat roll ({v})");
                    assert_eq!((g.state, g.counter), (u(&v["rng1"][0]), u(&v["rng1"][1])), "line {line}: generator after the roll ({v})");
                    // The base is the def's rpg_params row.
                    if let Some(r) = defs.rpg(s(&v["n"]), 1, &Value::Null) {
                        assert_eq!(r.base.stat.map(f32::to_bits).to_vec(), base.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "line {line}: base stats ({v})");
                        t.add("roll: base is the def row");
                    }
                    t.add("roll: random stats and generator match");
                    rolled.insert(s(&v["o"]).to_owned(), v["rnd"].clone());
                }
                "exp" => {
                    if v["lvl1"].is_null() {
                        continue;
                    }
                    let mut l = Level::new(i(&v["lvl0"]) as u32, i(&v["max"]) as u32, f(&v["exp0"]));
                    l.locked = u(&v["lock"]) != 0;
                    let up = l.add_experience(f(&v["add"]));
                    assert_eq!((l.level as i64, l.exp.to_bits()), (i(&v["lvl1"]), u(&v["exp1"])), "line {line}: level and experience ({v})");
                    t.add(if up.is_some() { "exp: level up" } else { "exp: added" });
                }
                "setmax" => {
                    if v["cur1"].is_null() {
                        continue;
                    }
                    let mut h = Health::new(f(&v["max0"]));
                    h.value = f(&v["cur0"]);
                    // Buildings (a Building extender) keep the value, the rest the ratio.
                    let building = defs.paths.get(s(&v["n"])).is_some_and(|p| p.starts_with("entity/buildings/"));
                    if building {
                        h.set_max_building(f(&v["arg"]));
                    } else {
                        h.set_max(f(&v["arg"]));
                    }
                    assert_eq!((h.value.to_bits(), h.max.to_bits()), (u(&v["cur1"]), u(&v["max1"])), "line {line}: set max ({v})");
                    t.add(if building { "setmax: building keeps the value" } else { "setmax: ratio kept" });
                    // The new maximum is the hero formula at the new level.
                    let o = s(&v["o"]).to_owned();
                    if let (Some(r), Some(lvl)) = (rnd.get(&o).cloned(), lines[..ln].iter().rev().find(|p| ev(p) == "exp" && p["o"] == v["o"]).and_then(|p| p["lvl1"].as_i64())) {
                        if let Some(rpg) = defs.rpg(s(&v["n"]), lvl, &r) {
                            if rpg.max_health().to_bits() == u(&v["arg"]) {
                                t.add("setmax: max health formula matches");
                            } else {
                                t.add("setmax: max health differs (cache)");
                            }
                        }
                    }
                }
                "hp" => {
                    if v["cur1"].is_null() {
                        continue;
                    }
                    let mut h = Health { value: f(&v["cur0"]), min: f(&v["min"]), max: f(&v["max"]), locked: false };
                    h.set_value(f(&v["arg"]), u(&v["force"]) != 0);
                    if h.value.to_bits() != u(&v["cur1"]) && u(&v["cur1"]) == u(&v["cur0"]) {
                        // Locked health (+0x2d/+0x2e, not recorded): the value does not move.
                        t.add("hp: locked");
                        continue;
                    }
                    assert_eq!(h.value.to_bits(), u(&v["cur1"]), "line {line}: health set ({v})");
                    t.add("hp: set and clamped");
                }
                _ => {}
            }
        }
    }
    t.print("combat");
    eprintln!("unmatched: {odd:?}");
    assert!(t.get("hit: raw and damage match") > 0, "no hit matched");
    assert_eq!(bad_cached, 0, "hits that differ with both cache blocks recorded");
}
