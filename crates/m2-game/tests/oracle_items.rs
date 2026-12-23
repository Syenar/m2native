//! Replays tools/oracle/record_combat.js recordings with the item cache
//! block (m2_game::items): every unit wears the items its def's
//! `m2inventory` lists, their EffectorParams added to the RPG cache
//! (M2Inventory 0x6489d0 / AddItem 0x6483c0 / 0x646710 / 0x647e60), and
//! the weapon's timeDiff in ComputeHit 0x4d2730. Set M2_COMBAT_RECORDING
//! (files joined by `;`); without it, or without the install, the test
//! does nothing. Heroes may have bought or levelled items in the recorded
//! game and spells change the cache too, so only units that never shop
//! (guards, towers, monsters) must match; the rest is counted.

mod common;

use std::collections::{BTreeMap, HashMap};

use common::{arr, ev, f, i, s, u, Tally};
use m2_def::{EntityDef, RpgTable};
use m2_game::combat::rpg_of;
use m2_game::items::{cache_of, initial_items, time_diff, Decour};
use m2_sim::combat::{compute_hit, Channel, Rpg, Stats};
use serde_json::Value;

const LEVEL_UP_SPEED: f32 = 6.0;

/// A recorded 14-float RPG block (str agi int sta maxHealth maxMana movement
/// dps[3] defence[3] frequencyFactor), raw bits.
fn stats_of(v: &Value) -> Option<Stats> {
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

fn bits(s: &Stats) -> Vec<u32> {
    let mut v: Vec<u32> = s.stat.iter().map(|x| x.to_bits()).collect();
    v.extend([s.max_health, s.max_mana, s.movement].iter().map(|x| x.to_bits()));
    v.extend(s.dps.iter().chain(&s.defence).map(|x| x.to_bits()));
    v.push(s.frequency_factor.to_bits());
    v
}

struct Defs {
    vfs: m2_vfs::Vfs,
    table: RpgTable,
    decour: Decour,
    paths: HashMap<String, String>,
    cache: HashMap<String, Option<EntityDef>>,
}

impl Defs {
    fn get(&mut self, name: &str) -> Option<&EntityDef> {
        if !self.cache.contains_key(name) {
            let d = self.paths.get(name).and_then(|p| EntityDef::load(&self.vfs, p, Some(&self.table)).ok());
            self.cache.insert(name.to_owned(), d);
        }
        self.cache[name].as_ref()
    }
    /// The RPG block with the def's items in the cache, and the weapon timeDiff.
    fn rpg(&mut self, name: &str, level: i64, rnd: &Value) -> Option<(Rpg, f32, bool)> {
        let d = self.get(name)?.clone();
        let mut r = rpg_of(d.rpg.as_ref()?, d.has_class("hero"), level as u32);
        if let Some(a) = rnd.as_array() {
            for k in 0..4 {
                r.rnd.stat[k] = f(&a[k]);
            }
        }
        let items = initial_items(&d);
        r.cache = cache_of(&items, &self.decour);
        Some((r, time_diff(&items, &self.decour), d.has_class("hero")))
    }
}

#[test]
fn item_cache_matches_recording() {
    let Ok(var) = std::env::var("M2_COMBAT_RECORDING") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let table = RpgTable::load(&vfs).unwrap();
    let decour = Decour::load(&vfs).unwrap();
    let paths = vfs
        .names()
        .into_iter()
        .filter(|n| (n.starts_with("entity/units/") || n.starts_with("entity/buildings/")) && n.ends_with(".def"))
        .map(|n| (n.rsplit('/').next().unwrap().trim_end_matches(".def").to_owned(), n.to_owned()))
        .collect();
    let mut defs = Defs { vfs, table, decour, paths, cache: HashMap::new() };
    let mut t = Tally::default();
    let mut odd: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad_nonhero = 0usize;
    let files: Vec<&str> = var.split(';').collect();
    let known = common::random_blocks(&files);
    for file in var.split(';') {
        let game = common::game_of(file);
        for v in common::read(file).iter() {
            if ev(v) != "hit" || v["exp"].is_null() || v["al"].is_null() || v["tl"].is_null() {
                continue;
            }
            // The random blocks: the record's, else the same entity's from another
            // record of the game (spawn roll or a later hit).
            let block = |r: &Value, e: &Value, n: &Value| if r.is_null() { known.get(&(game.clone(), s(e).to_owned(), s(n).to_owned())).cloned().unwrap_or(Value::Null) } else { r.clone() };
            let (ar, tr) = (block(&v["ar"], &v["att"], &v["an"]), block(&v["tr"], &v["tgt"], &v["tn"]));
            let a = arr(&v["args"]);
            let (div, skill, smod) = (f(&a[2]), u(&a[3]), f(&a[4]));
            let ch = match skill {
                1 => Channel::Missile,
                2 => Channel::Magic,
                _ => Channel::Melee,
            };
            let (Some((att, td, ah)), Some((tgt, _, th))) = (defs.rpg(s(&v["an"]), i(&v["al"]), &ar), defs.rpg(s(&v["tn"]), i(&v["tl"]), &tr)) else {
                t.add("hit: def without rpg row");
                continue;
            };
            // The recorded divisor is ff * timeDiff (ComputeHit's argument).
            if div.to_bits() != (att.frequency_factor() * td).to_bits() {
                t.add("hit: divisor differs from ff * timeDiff");
            }
            // Newer records carry both cache blocks (`as` marks them): count where
            // the def items alone give the recorded cache.
            if !v["as"].is_null() {
                for (c, rec, hero, who) in [(&att.cache, &v["ac"], ah, s(&v["an"])), (&tgt.cache, &v["tc"], th, s(&v["tn"]))] {
                    let Some(rec) = stats_of(rec) else { continue };
                    if bits(c) == bits(&rec) {
                        t.add("cache: def items give the recorded cache");
                    } else if hero {
                        t.add("cache: hero cache differs from def items (bought items, spells, perks)");
                    } else {
                        // Spells and perks on monsters and guards (slows, curses
                        // lowering a defence) also write the cache; not modelled here.
                        t.add("cache: non-hero cache differs from def items (spells, perks)");
                        *odd.entry(format!("cache {who}: {:?}", bits(c).iter().zip(bits(&rec)).enumerate().filter(|(_, (a, b))| *a != b).map(|(k, (_, b))| (k, f32::from_bits(b))).collect::<Vec<_>>())).or_insert(0) += 1;
                    }
                }
            }
            let h = compute_hit(&att, &tgt, ch, smod, div, 0.0, LEVEL_UP_SPEED);
            let raw = m2_sim::num::st(att.frequency_factor() as f64 * att.dps(ch) as f64 * smod as f64 / div as f64);
            if raw.to_bits() != u(&v["raw"]) {
                if ar.is_null() {
                    // The record lacks the attacker's random stat block.
                    t.add("hit: raw differs, random stats not recorded");
                    continue;
                }
                t.add(if ah { "hit: hero raw differs (bought items/spells)" } else { "hit: non-hero raw differs" });
                *odd.entry(format!("raw {} L{} skill {skill}", s(&v["an"]), i(&v["al"]))).or_insert(0) += 1;
                bad_nonhero += !ah as usize;
                continue;
            }
            if h.dmg.to_bits() != u(&v["dmg"]) {
                t.add(if th { "hit: damage on hero differs (bought armour/spells)" } else { "hit: damage on non-hero differs" });
                *odd.entry(format!("dmg {} -> {}", s(&v["an"]), s(&v["tn"]))).or_insert(0) += 1;
                bad_nonhero += !th as usize;
                continue;
            }
            t.add("hit: raw and damage match with def items");
        }
    }
    t.print("items");
    for (k, n) in &odd {
        eprintln!("  {n:5} {k}");
    }
    assert_eq!(bad_nonhero, 0, "units that never shop must match with their def items");
}
