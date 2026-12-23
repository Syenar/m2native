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
use m2_sim::combat::{compute_hit, Channel, Rpg};
use serde_json::Value;

const LEVEL_UP_SPEED: f32 = 6.0;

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
    for file in var.split(';') {
        for v in common::read(file).iter() {
            if ev(v) != "hit" || v["exp"].is_null() || v["al"].is_null() || v["tl"].is_null() {
                continue;
            }
            let a = arr(&v["args"]);
            let (div, skill, smod) = (f(&a[2]), u(&a[3]), f(&a[4]));
            let ch = match skill {
                1 => Channel::Missile,
                2 => Channel::Magic,
                _ => Channel::Melee,
            };
            let (Some((att, td, ah)), Some((tgt, _, th))) = (defs.rpg(s(&v["an"]), i(&v["al"]), &v["ar"]), defs.rpg(s(&v["tn"]), i(&v["tl"]), &v["tr"])) else {
                t.add("hit: def without rpg row");
                continue;
            };
            // The recorded divisor is ff * timeDiff (ComputeHit's argument).
            if div.to_bits() != (att.frequency_factor() * td).to_bits() {
                t.add("hit: divisor differs from ff * timeDiff");
            }
            let h = compute_hit(&att, &tgt, ch, smod, div, 0.0, LEVEL_UP_SPEED);
            let raw = m2_sim::num::st(att.frequency_factor() as f64 * att.dps(ch) as f64 * smod as f64 / div as f64);
            if raw.to_bits() != u(&v["raw"]) {
                if v["ar"].is_null() {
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
