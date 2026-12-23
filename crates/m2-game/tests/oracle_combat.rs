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
use m2_sim::combat::{compute_hit, Channel, Health, Level, Rpg};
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
    // Unmatched hits by attacker (items, perks and spells change the cache block).
    let mut odd: std::collections::BTreeMap<String, usize> = Default::default();
    for file in var.split(';') {
        let lines = common::read(file);
        for (ln, v) in lines.iter().enumerate() {
            let line = ln + 1;
            match ev(v) {
                "hit" => {
                    if v["exp"].is_null() || v["al"].is_null() || v["tl"].is_null() {
                        t.add("hit: incomplete record");
                        continue;
                    }
                    rnd.insert(s(&v["att"]).to_owned(), v["ar"].clone());
                    rnd.insert(s(&v["tgt"]).to_owned(), v["tr"].clone());
                    let a = arr(&v["args"]);
                    let (div, skill, smod) = (f(&a[2]), u(&a[3]), f(&a[4]));
                    let ch = match skill {
                        1 => Channel::Missile,
                        2 => Channel::Magic,
                        _ => Channel::Melee,
                    };
                    let (Some(att), Some(tgt)) = (defs.rpg(s(&v["an"]), i(&v["al"]), &v["ar"]), defs.rpg(s(&v["tn"]), i(&v["tl"]), &v["tr"])) else {
                        t.add("hit: def without rpg row");
                        continue;
                    };
                    let h = compute_hit(&att, &tgt, ch, smod, div, 0.0, LEVEL_UP_SPEED);
                    let raw = st(att.frequency_factor() as f64 * att.dps(ch) as f64 * smod as f64 / div as f64);
                    if raw.to_bits() != u(&v["raw"]) {
                        // Items or perks change the cache block, which is not recorded.
                        t.add("hit: raw differs from base + random (cache)");
                        *odd.entry(format!("raw {} L{} skill {skill}", s(&v["an"]), i(&v["al"]))).or_insert(0usize) += 1;
                        continue;
                    }
                    // Damage from the recorded raw value and the target's base defence.
                    if h.dmg.to_bits() != u(&v["dmg"]) {
                        t.add("hit: damage differs (target cache)");
                        *odd.entry(format!("dmg {} -> {}", s(&v["an"]), s(&v["tn"]))).or_insert(0usize) += 1;
                        continue;
                    }
                    t.add("hit: raw and damage match");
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
                    h.set_max(f(&v["arg"]));
                    assert_eq!((h.value.to_bits(), h.max.to_bits()), (u(&v["cur1"]), u(&v["max1"])), "line {line}: set max ({v})");
                    t.add("setmax: ratio kept");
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
}
