//! Personal names of heroes and taverns (NameExtender, `"Name"` in a def).
//!
//! On notify 7 the extender's handler 0x568af0 runs the generator 0x568240
//! when the owner is of class `hero` (0x572060) or its raw id is `tavern` /
//! `mks_tavern` [O REA procedure_assembly 0x568240, 0x568af0]. A name is
//! three localization keys, prefix P, name N and suffix S, `#<BASE>P<i>`
//! and so on, where `<BASE>` is the raw id without `hero_` / `mks_hero_`
//! (a tavern keeps its raw id). The number of keys of each kind is counted
//! once at start (0x745fc0 → 0x745d10: consecutive keys from 1, for every
//! folder of `/entity/units/heroes/` without its `hero_` / `mks_hero_`
//! prefix, then `tavern` and `mks_tavern`) [O REA procedure_assembly
//! 0x745fc0 ev_e19e7f2bd918a84793419459e7ff032da33da57910c3bced00363494a6f32061].
//!
//! The generator, for a base A with counts (p, n, s):
//! 1. draws, from the synced generator, an index for P, then N, then S,
//!    each only when its count is above zero: `(state >> 8) % count + 1`;
//! 2. fills S, then P, then N: `#<A><kind><index>` when the index is set;
//!    else, when the hero is the target of a unit upgrade (0x567ba0, the map
//!    0x567d20 builds from CommodityUnitUpgrade, target → base), one more
//!    draw from the base's count of that kind (`#<B><kind><r>`);
//! 3. composes 0x567a00: `"%s %s %s"` of P, N, S, localized (0x63cc40),
//!    trimmed (0x751fd0), `" ,"` replaced with `","`.
//!
//! A hero_warrior makes three draws (P1, N88, S28), a hero_paladin three
//! (P and S of its own, N from hero_warrior's 88), a cleric two. [R] the
//! gaps between the spawn stat rolls of heroes hired in one quant
//! (`combat4a/4b-55792.jsonl`): five draws after a warrior or paladin, four
//! after the two-draw classes (two draws of the hire's own between them).

use std::collections::HashMap;

use m2_game::economy::trading::{CommodityKind, CommodityType, Shops};
use m2_sim::num::Lcg;
use m2_ui::loc::Localization;
use m2_vfs::Vfs;

/// The name key counts and texts, and the unit upgrade bases.
#[derive(Debug, Clone, Default)]
pub struct NameTable {
    /// Base (lower case) → counts of P, N and S keys.
    counts: HashMap<String, [u32; 3]>,
    /// Upper-case key (`#WARRIORN1`) → localized text.
    texts: HashMap<String, String>,
    /// Upgrade target raw id (lower case) → base raw id (0x567d20).
    upgrade_base: HashMap<String, String>,
}

const KINDS: [char; 3] = ['P', 'N', 'S'];

impl NameTable {
    pub fn load(vfs: &Vfs, shops: &Shops) -> NameTable {
        let loc = Localization::load(vfs).unwrap_or_default();
        let mut t = NameTable::default();
        let mut bases: Vec<String> = Vec::new();
        for n in vfs.names() {
            let Some(rest) = n.strip_prefix("entity/units/heroes/") else { continue };
            let Some((dir, _)) = rest.split_once('/') else { continue };
            let base = dir.strip_prefix("hero_").or_else(|| dir.strip_prefix("mks_hero_")).unwrap_or(dir).to_ascii_lowercase();
            if !bases.contains(&base) {
                bases.push(base);
            }
        }
        bases.push("tavern".into());
        bases.push("mks_tavern".into());
        for b in bases {
            let mut c = [0u32; 3];
            for (k, kind) in KINDS.iter().enumerate() {
                loop {
                    let key = format!("#{}{}{}", b.to_ascii_uppercase(), kind, c[k] + 1);
                    let Some(v) = loc.get(&key) else { break };
                    t.texts.insert(key, v.to_owned());
                    c[k] += 1;
                }
            }
            t.counts.entry(b).or_insert(c);
        }
        for (_, c) in shops.all(CommodityType::UnitUpgrade) {
            if let CommodityKind::UnitUpgrade { base_entity, target_entity } = &c.kind {
                t.upgrade_base.entry(target_entity.to_ascii_lowercase()).or_insert_with(|| base_entity.to_ascii_lowercase());
            }
        }
        t
    }

    fn counts(&self, base: &str) -> Option<[u32; 3]> {
        self.counts.get(&base.to_ascii_lowercase()).copied()
    }

    /// Run the generator 0x568240 for raw id `raw` (`hero`: the owner passed
    /// the class test; else a tavern). Returns the composed, localized name,
    /// or None when the entity gets no name. Draws from `rng`.
    pub fn generate(&self, raw: &str, hero: bool, rng: &mut Lcg) -> Option<String> {
        let raw_l = raw.to_ascii_lowercase();
        let (a, table_b) = if hero {
            let b = self.upgrade_base.get(&raw_l).cloned().unwrap_or_else(|| raw_l.clone());
            let cut = if raw_l.starts_with("mks_hero_") { 9 } else { 5 };
            let a = raw_l.get(cut..).unwrap_or("").to_owned();
            let tb = if b.len() > cut { b.get(cut..).and_then(|bb| self.counts(bb).map(|c| (bb.to_owned(), c))) } else { None };
            (a, tb)
        } else if raw_l == "tavern" || raw_l == "mks_tavern" {
            (raw_l.clone(), None)
        } else {
            return None;
        };
        let mut parts = [String::new(), String::new(), String::new()];
        if let Some(ca) = self.counts(&a) {
            let mut idx = [0u32; 3];
            for k in 0..3 {
                if ca[k] > 0 {
                    idx[k] = (rng.next_raw() >> 8) % ca[k] + 1;
                }
            }
            let au = a.to_ascii_uppercase();
            for k in [2usize, 0, 1] {
                if idx[k] > 0 {
                    parts[k] = format!("#{au}{}{}", KINDS[k], idx[k]);
                } else if let Some((bb, cb)) = &table_b {
                    if cb[k] > 0 {
                        let r = (rng.next_raw() >> 8) % cb[k] + 1;
                        parts[k] = format!("#{}{}{}", bb.to_ascii_uppercase(), KINDS[k], r);
                    }
                }
            }
        }
        Some(self.compose(&parts)).filter(|n| !n.is_empty())
    }

    /// 0x567a00: `"%s %s %s"`, localized, trimmed, `" ,"` → `","`.
    fn compose(&self, parts: &[String; 3]) -> String {
        let text = |p: &String| if p.is_empty() { String::new() } else { self.texts.get(&p.to_ascii_uppercase()).cloned().unwrap_or_else(|| p.clone()) };
        let s = format!("{} {} {}", text(&parts[0]), text(&parts[1]), text(&parts[2]));
        s.trim().replace(" ,", ",")
    }
}

impl super::World {
    /// Notify 7 of a new entity's NameExtender (0x568af0): heroes and
    /// taverns with a `"Name"` extender get a personal name, kept like a
    /// lords-window name in `heroes.names`. [I] Runs before the hero's
    /// spawn stat roll: the `Name` extender comes before `RPGModule` in the
    /// hero defs; that notify 7 reaches extenders in def order is not read.
    pub(super) fn name_spawned(&mut self, e: &super::Ent) {
        if !e.def.name_ext {
            return;
        }
        let table = self.name_table.clone();
        if let Some(n) = table.generate(&e.def.name, e.def.hero, &mut self.rng) {
            self.heroes.names.insert(e.id, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts and draws of the shipped tables (Expansion 3 install).
    #[test]
    fn install_name_draws() {
        let Some(base) = m2_game::install::vfs() else { return };
        let Ok(vfs) = Vfs::mount_install(base.install(), m2_vfs::Edition::Expansion(3)) else { return };
        let shops = Shops::load(&vfs).unwrap_or_default();
        let t = NameTable::load(&vfs, &shops);
        assert_eq!(t.counts("warrior"), Some([1, 88, 28]));
        assert_eq!(t.counts("tavern"), Some([0, 23, 0]));
        let draws = |raw: &str, hero: bool| {
            let mut r = Lcg::new(12345);
            let n = t.generate(raw, hero, &mut r);
            (r.counter, n)
        };
        // [R] combat4a/4b-55792: stat rolls of heroes hired in one quant are
        // 5 draws apart after a warrior or paladin, 4 after the others (two
        // draws of the hire's own between them).
        for (raw, n) in [("hero_warrior", 3), ("hero_paladin", 3), ("hero_marksman", 2), ("hero_mage", 2), ("hero_cleric", 2), ("hero_rogue", 2), ("hero_dwarf", 2), ("hero_elf", 2), ("hero_hunter", 2)] {
            assert_eq!(draws(raw, true).0, n, "{raw}");
        }
        let (c, name) = draws("tavern", false);
        assert_eq!(c, 1);
        assert!(name.is_some_and(|n| n.contains("hname")));
        let (_, name) = draws("hero_warrior", true);
        let name = name.unwrap();
        assert!(name.contains("Sir") && !name.starts_with(' ') && !name.ends_with(' '), "{name}");
        assert_eq!(draws("peasant", false), (0, None));
    }
}
