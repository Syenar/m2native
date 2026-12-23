//! Lords (the Hall of Lords): heroes carried from one campaign level to
//! the next, kept in the player's profile per campaign.
//!
//! Majesty2.exe, traced with REA (docs/gameplay.md §6.20):
//!
//! * A campaign record of the profile holds a `Lords` block (record
//!   +0x424, printed by 0x4ad180): a count and a StackArray<28> of entries
//!   of 0x12d4 bytes [O]. Each entry is keyed by the **mission name** of the
//!   level where the hero was made a lord: the hero's `lord_id` (Unit +0x28)
//!   is that name, so a mission adds at most one lord [O].
//! * Entry fields (reader 0x71e630, capture 0x71f6e0, apply 0x71fe80) [O]:
//!   `version`, `mission`, `unit_type` (raw def), the three name parts,
//!   `unit_level`, `exp`, `max_health`, `max_mana`, `gold` (capture always
//!   writes 0), up to 40 `action` tags, up to 80 `inventory_item`s and the
//!   `rpgmodule` blob (random stats and perks).
//! * Find-or-add 0x565270: by mission tag; a new entry is appended while
//!   there are fewer than 28, else the last entry is returned and
//!   overwritten [O].
//! * Summon price 0x4d9940: `f32(((level - 1) * k2 + 1) * k1 * base)`,
//!   base = the gold of the hero's CommodityUnit hire price (0x449670),
//!   k1/k2 = `m2LordCostCoefficient_1/_2` (shipped 1 and 0.5) [O].
//! * At most 3 lords present in a level, living or in the graveyard
//!   (0x4d9b20) [O].
//!
//! The port keeps the per-unit state the game's entry captures in
//! `rpg`: an opaque blob the world writes and reads back (its own fighter
//! state), standing for the game's `rpgmodule` block.

use serde::{Deserialize, Serialize};

/// Lords a campaign record holds (StackArray<28>).
pub const MAX_LORDS: usize = 28;
/// Lords present in one level, alive or dead (0x4d9b20 `< 3`).
pub const MAX_PRESENT: usize = 3;

/// One lord of the profile (LordEntry).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LordRecord {
    /// The mission the hero was made a lord in: its lord id.
    pub mission: String,
    /// The hero's raw def name (`unit_type`).
    pub unit_type: String,
    /// The hero's display name (the game's prefix, name and surname).
    pub name: String,
    pub level: u32,
    pub exp: f32,
    pub max_health: f32,
    pub max_mana: f32,
    /// Always 0 when captured (0x71f6e0 writes 0) [O].
    pub gold: f32,
    /// Action tags in the unit's ActionManager (at most 40).
    pub actions: Vec<String>,
    /// Inventory items, by the port's item name (at most 80).
    pub items: Vec<String>,
    /// The rest of the unit's RPG state, as the world stores it.
    pub rpg: Vec<u8>,
}

/// The lords of one campaign (or every campaign, outside a campaign).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LordRoster {
    pub lords: Vec<LordRecord>,
}

impl LordRoster {
    /// 0x565270: the entry of `mission`, appended if new while fewer than
    /// 28, else the last entry (which the caller overwrites).
    pub fn find_or_add(&mut self, mission: &str) -> &mut LordRecord {
        if let Some(i) = self.lords.iter().position(|l| l.mission.eq_ignore_ascii_case(mission)) {
            return &mut self.lords[i];
        }
        if self.lords.len() < MAX_LORDS {
            self.lords.push(LordRecord { mission: mission.to_owned(), ..Default::default() });
        }
        let last = self.lords.last_mut().expect("a roster of 28");
        last
    }

    /// Store a captured lord under its mission (the commit 0x62e1c0).
    pub fn commit(&mut self, rec: LordRecord) {
        let mission = rec.mission.clone();
        *self.find_or_add(&mission) = rec;
    }

    pub fn get(&self, mission: &str) -> Option<&LordRecord> {
        self.lords.iter().find(|l| l.mission.eq_ignore_ascii_case(mission))
    }

    /// Rename a lord (LordsTransferWindowRename on an existing lord, 0x71e080).
    pub fn rename(&mut self, mission: &str, name: &str) -> bool {
        match self.lords.iter_mut().find(|l| l.mission.eq_ignore_ascii_case(mission)) {
            Some(l) => {
                l.name = name.to_owned();
                true
            }
            None => false,
        }
    }
}

/// 0x4d9940 / 0x5a5380: `f32(((level - 1) * k2 + 1) * k1 * base)`. The
/// resurrection price has the same form with `m2ResurrectCostCoefficient_1/_2`.
pub fn level_price(base: f32, level: u32, k1: f32, k2: f32) -> f32 {
    let lv = (level.max(1) - 1) as f32;
    let scaled = m2_sim::num::st(base as f64 * k1 as f64);
    let factor = m2_sim::num::st(lv as f64 * k2 as f64 + 1.0);
    m2_sim::num::st(scaled as f64 * factor as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_keeps_one_lord_per_mission_and_28_at_most() {
        let mut r = LordRoster::default();
        for i in 0..30 {
            r.commit(LordRecord { mission: format!("m{i}"), unit_type: "hero_warrior".into(), level: i, ..Default::default() });
        }
        assert_eq!(r.lords.len(), MAX_LORDS);
        // The 29th and 30th overwrote the last entry.
        assert_eq!(r.lords[27].mission, "m29");
        r.commit(LordRecord { mission: "m3".into(), level: 9, ..Default::default() });
        assert_eq!(r.get("M3").unwrap().level, 9);
        assert!(r.rename("m3", "Sir Test"));
        assert_eq!(r.get("m3").unwrap().name, "Sir Test");
    }

    #[test]
    fn prices() {
        // Shipped k1 1, k2 0.5: a level-5 lord costs three hire prices.
        assert_eq!(level_price(400.0, 5, 1.0, 0.5), 1200.0);
        assert_eq!(level_price(400.0, 1, 1.0, 0.5), 400.0);
        assert_eq!(level_price(400.0, 0, 1.0, 0.5), 400.0);
    }
}
