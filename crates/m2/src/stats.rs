//! The game's statistics, shown on the end screen (AFTERMATH).
//!
//! GameStatistic (ctor 0x676340, list of 0x38-byte KingdomStatistic
//! records, ctor 0x6759f0, dump 0x675e00, handler 0x676090) [O]:
//! * +0x18 days, from 1, one more on each new day (0x6ad085) while the
//!   kingdom lives;
//! * +0x1c money: a gold change (0x6ad07f, raised by the entity gold
//!   setters 0x656320 / 0x6563a0) of an entity of the kingdom adds a
//!   positive amount [I: the port adds each entity's gold gained per quant];
//! * +0x20 own heroes killed (victim a hero of the kingdom), +0x24 enemy
//!   heroes killed (a hero killed by the kingdom), +0x28 monsters killed by
//!   the kingdom (0x6ad00b);
//! * +0x2c own buildings destroyed, +0x30 buildings it destroyed (0x6ad00c).
//!
//! AftermathWindow (0x62e980) names the `param_LIST` rows `#ui_After_time`,
//! `_gold`, `_killed_own_heroes`, `_killed_enemy_heroes`,
//! `_killed_monsters`, `_killed_own_buildings`, `_killed_enemy_buildings`,
//! and fills `TMP_LIST_STATISTIC1..4` (0x62d910) for the kingdoms that
//! are players (0x62d540: the player's alone in a single game), hiding the
//! rest: `statistic_text` the player's name (0x62d380), `player_color` the
//! kingdom's colour (+0xf4), `statistic_caption_pos1..7` the seven numbers.
//! The original saves them with a game: the `game_statistic` save section
//! (registered 0x86e340 with the store/load pair 0x676eb0 / 0x5cf8a0) [O].
//! The port keeps them in the world, so its saves carry them too.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::{Event, Id, World};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KingdomStats {
    pub days: i32,
    pub money: f32,
    pub own_heroes: u32,
    pub enemy_heroes: u32,
    pub monsters: u32,
    pub own_buildings: u32,
    pub enemy_buildings: u32,
}

impl KingdomStats {
    /// The seven numbers in `statistic_caption_pos1..7` order.
    pub fn row(&self) -> [String; 7] {
        [
            self.days.to_string(),
            (self.money as i64).to_string(),
            self.own_heroes.to_string(),
            self.enemy_heroes.to_string(),
            self.monsters.to_string(),
            self.own_buildings.to_string(),
            self.enemy_buildings.to_string(),
        ]
    }
}

/// The `param_LIST` row captions.
pub const ROWS: [&str; 7] = [
    "#ui_After_time",
    "#ui_After_gold",
    "#ui_After_killed_own_heroes",
    "#ui_After_killed_enemy_heroes",
    "#ui_After_killed_monsters",
    "#ui_After_killed_own_buildings",
    "#ui_After_killed_enemy_buildings",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub kingdoms: Vec<KingdomStats>,
    gold: BTreeMap<Id, f32>,
}

impl Stats {
    /// After a quant: its events and the gold gained.
    pub fn observe(&mut self, w: &World, events: &[Event]) {
        let n = w.kingdoms.list.len();
        if self.kingdoms.len() < n {
            self.kingdoms.resize(n, KingdomStats { days: 1, ..Default::default() });
        }
        let kingdom = |id: &Id| w.ents.get(id).and_then(|e| e.kingdom);
        for e in events {
            match e {
                Event::NewDay(_) => {
                    for k in &mut self.kingdoms {
                        k.days += 1;
                    }
                }
                Event::Killed { victim, killer } => {
                    let Some(v) = w.ents.get(victim) else { continue };
                    let by = killer.as_ref().and_then(kingdom);
                    if v.is_unit() {
                        if v.has_class("hero") {
                            if let Some(k) = v.kingdom.and_then(|k| self.kingdoms.get_mut(k)) {
                                k.own_heroes += 1;
                            }
                            if let Some(k) = by.and_then(|k| self.kingdoms.get_mut(k)) {
                                k.enemy_heroes += 1;
                            }
                        } else if v.has_class("monster") {
                            if let Some(k) = by.and_then(|k| self.kingdoms.get_mut(k)) {
                                k.monsters += 1;
                            }
                        }
                    } else {
                        if let Some(k) = v.kingdom.and_then(|k| self.kingdoms.get_mut(k)) {
                            k.own_buildings += 1;
                        }
                        if let Some(k) = by.and_then(|k| self.kingdoms.get_mut(k)) {
                            k.enemy_buildings += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        let mut seen = BTreeMap::new();
        for e in w.ents.values() {
            let Some(k) = e.kingdom else { continue };
            // Both cards of a unit.
            let held = e.gold + e.tax_gold;
            let before = self.gold.get(&e.id).copied().unwrap_or(held);
            if held > before {
                if let Some(s) = self.kingdoms.get_mut(k) {
                    s.money += held - before;
                }
            }
            seen.insert(e.id, held);
        }
        self.gold = seen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statistics_row_order() {
        let s = KingdomStats { days: 3, money: 1234.7, own_heroes: 1, enemy_heroes: 2, monsters: 5, own_buildings: 0, enemy_buildings: 4 };
        assert_eq!(s.row(), ["3", "1234", "1", "2", "5", "0", "4"].map(String::from));
    }

    #[test]
    fn install_statistics_count_kills_days_and_gold() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs, "map/single_missions/single_01", 0.0, 1).unwrap();
        let mut st = Stats::default();
        w.quant(crate::world::TICK_MS);
        let ev = std::mem::take(&mut w.events);
        st.observe(&w, &ev);
        let p = w.player.unwrap();
        assert_eq!(st.kingdoms[p].days, 1);
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(p)).unwrap().id;
        let monster = w.ents.values().find(|e| e.is_unit() && e.alive && e.has_class("monster")).map(|e| e.id);
        w.ents.get_mut(&castle).unwrap().gold += 250.0;
        if let Some(m) = monster {
            w.kill(m, Some(castle));
        }
        w.events.push(Event::NewDay(2));
        let ev = std::mem::take(&mut w.events);
        st.observe(&w, &ev);
        let k = &st.kingdoms[p];
        assert_eq!(k.days, 2);
        assert!(k.money >= 250.0, "{}", k.money);
        assert_eq!(k.monsters, monster.is_some() as u32);
    }
}
