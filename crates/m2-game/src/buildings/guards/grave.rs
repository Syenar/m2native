//! Graves: `Game::GraveManager` (scene extender vt 0x89f57c) keeps, per
//! kingdom, the heroes that died for good and wait for resurrection
//! (`KingdomDeadUnits`, vt 0x89f504); `Game::GraveExtender` (vt 0x89f674,
//! node `{"grave_extender"}` on graveyards, no fields) is the graveyard
//! side: the place where a resurrected hero reappears.
//!
//! This is where the dead-hero count of a kingdom comes from (spawn
//! prerequisite `DeadHeroesPrerequsity`, 0x686d40). Resurrection prices and
//! payment are economy's (price 0x5a5380, coefficients
//! m2ResurrectCostCoefficient_*); the death phases are units' (UnitDeath
//! 0x553090). No timer and no RNG here.

use super::EntityId;

/// Kingdoms the manager can hold (StackArray<8>, 0x5a5950; a 9th is a
/// fatal "StackArray<8>: overflow" in the game).
pub const MAX_KINGDOMS: usize = 8;
/// Dead heroes kept per kingdom (0x5a5d51 compares with 0x20); a hero
/// dying while the list is full is deleted at once.
pub const MAX_DEAD_PER_KINGDOM: usize = 32;
/// UnitDeath phase that resurrects (0x553090 case 3: "ressurect" effect at
/// "head_fx_point"); a hero entering it leaves the dead list (0x5a4fd0).
pub const PHASE_RESURRECT: u32 = 3;
/// UnitDeath final phase (0x553090 case 7: unit moved to (1000, 0, 0),
/// owner-building link dropped, event 0x6ad12d).
pub const PHASE_GONE: u32 = 7;
/// Health given back on resurrection: max * 0.8 (0x5a5e40, compiled literal).
pub const RESURRECT_HEALTH_OF_MAX: f32 = 0.8;

/// What the manager did with one UnitDeath phase event (0x5a61e0 on event
/// 0x6ad130, data = unit and new phase).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraveEvent {
    /// Phase not handled, or a non-hero entering phase 3.
    Nothing,
    /// The caller must delete the unit (`xEntity::Delete(unit, 0)`): a
    /// non-hero reached phase 7, or the kingdom already keeps 32 heroes.
    DeleteUnit,
    /// The hero was added to its kingdom's dead list.
    Added,
    /// The hero was taken off its kingdom's dead list.
    Removed,
}

/// The scene's dead-unit lists, keyed by whatever identifies a kingdom
/// (the game compares the kingdom pointer of KingdomDescriptor, 0x5a47d0).
#[derive(Debug, Clone, PartialEq)]
pub struct GraveManager<K> {
    /// Per kingdom, in creation order: (kingdom, dead heroes in death order).
    pub kingdoms: Vec<(K, Vec<EntityId>)>,
}

impl<K> Default for GraveManager<K> {
    fn default() -> Self {
        GraveManager { kingdoms: Vec::new() }
    }
}

/// A 9th kingdom was needed (fatal in the game, 0x74c480).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("grave manager holds at most 8 kingdoms")]
pub struct KingdomOverflow;

impl<K: Copy + PartialEq> GraveManager<K> {
    /// Empty manager.
    pub fn new() -> Self {
        GraveManager { kingdoms: Vec::new() }
    }

    fn list(&self, k: K) -> Option<&Vec<EntityId>> {
        self.kingdoms.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v)
    }

    /// Event 0x6ad130 handler (0x5a61e0). `kingdom` is the unit's own
    /// (EntityNationality +0x20 at the time of the event).
    pub fn on_death_phase(&mut self, unit: EntityId, phase: u32, is_hero: bool, kingdom: K) -> Result<GraveEvent, KingdomOverflow> {
        match phase {
            PHASE_GONE if !is_hero => Ok(GraveEvent::DeleteUnit),
            PHASE_GONE => self.add(kingdom, unit),
            PHASE_RESURRECT if is_hero => Ok(if self.remove(kingdom, unit) { GraveEvent::Removed } else { GraveEvent::Nothing }),
            _ => Ok(GraveEvent::Nothing),
        }
    }

    /// Add a dead hero (0x5a5950): creates the kingdom's entry when needed;
    /// a full list (32) means the hero is deleted instead.
    pub fn add(&mut self, kingdom: K, unit: EntityId) -> Result<GraveEvent, KingdomOverflow> {
        let idx = match self.kingdoms.iter().position(|(k, _)| *k == kingdom) {
            Some(i) => i,
            None => {
                if self.kingdoms.len() >= MAX_KINGDOMS {
                    return Err(KingdomOverflow);
                }
                self.kingdoms.push((kingdom, Vec::new()));
                self.kingdoms.len() - 1
            }
        };
        let list = &mut self.kingdoms[idx].1;
        if list.len() >= MAX_DEAD_PER_KINGDOM {
            return Ok(GraveEvent::DeleteUnit);
        }
        list.push(unit);
        Ok(GraveEvent::Added)
    }

    /// Take a hero off its kingdom's list (0x5a4fd0 -> 0x5a6b20); false when
    /// it was not there.
    pub fn remove(&mut self, kingdom: K, unit: EntityId) -> bool {
        if let Some((_, list)) = self.kingdoms.iter_mut().find(|(k, _)| *k == kingdom) {
            if let Some(i) = list.iter().position(|&u| u == unit) {
                list.remove(i);
                return true;
            }
        }
        false
    }

    /// Dead heroes of a kingdom (0x5a48b0); 0 when it has no entry yet.
    pub fn dead_count(&self, kingdom: K) -> usize {
        self.list(kingdom).map(Vec::len).unwrap_or(0)
    }

    /// The kingdom's dead heroes in death order (0x5a4870; empty static
    /// list 0xacc5d0 when none).
    pub fn dead_units(&self, kingdom: K) -> &[EntityId] {
        self.list(kingdom).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// `DeadHeroesPrerequsity` test (0x686d40, fields `min`/`max` loaded by
/// 0x686c70 into +8/+0xc): true when `min <= count < max`, compared as
/// floats (count converted unsigned); spawning area owns the prerequisite.
pub fn dead_heroes_in_range(count: usize, min: i64, max: i64) -> bool {
    let c = count as u32 as f64;
    (min as i32 as f64) <= c && c < (max as i32 as f64)
}

/// A graveyard's "Ressurect" DDA request (0x5a7bb0 args "Kingdom", "Unit";
/// record built by 0x5a7720): the first dead hero of that kingdom whose
/// entity name matches is resurrected here (0x5a77d0), then the request
/// is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResurrectRequest {
    /// Entity name to match (record +0x1c).
    pub unit_name: String,
    /// Kingdom name (record +0x0; empty = the tag cache's default).
    pub kingdom_name: String,
    /// Record +0x3c: set after the first match.
    pub done: bool,
}

impl ResurrectRequest {
    /// Request for one hero name in one kingdom.
    pub fn new(unit_name: &str, kingdom_name: &str) -> Self {
        ResurrectRequest { unit_name: unit_name.to_string(), kingdom_name: kingdom_name.to_string(), done: false }
    }

    /// Called for each dead hero of the kingdom in list order (0x5a8010 ->
    /// 0x5a77d0); true = resurrect this one (GraveManager 0x5a5e40, then
    /// move it to the graveyard's bone position via 0x5441b0).
    pub fn matches(&mut self, same_kingdom: bool, name: &str) -> bool {
        if self.done || !same_kingdom || name != self.unit_name {
            return false;
        }
        self.done = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_drive_the_lists() {
        let mut g: GraveManager<u32> = GraveManager::new();
        assert_eq!(g.on_death_phase(10, PHASE_GONE, false, 1), Ok(GraveEvent::DeleteUnit));
        assert_eq!(g.on_death_phase(11, PHASE_GONE, true, 1), Ok(GraveEvent::Added));
        assert_eq!(g.on_death_phase(12, PHASE_GONE, true, 1), Ok(GraveEvent::Added));
        assert_eq!(g.on_death_phase(13, PHASE_GONE, true, 2), Ok(GraveEvent::Added));
        assert_eq!(g.dead_count(1), 2);
        assert_eq!(g.dead_count(3), 0);
        assert_eq!(g.on_death_phase(11, PHASE_RESURRECT, true, 1), Ok(GraveEvent::Removed));
        assert_eq!(g.on_death_phase(11, PHASE_RESURRECT, true, 1), Ok(GraveEvent::Nothing));
        assert_eq!(g.on_death_phase(12, 2, true, 1), Ok(GraveEvent::Nothing));
        assert_eq!(g.dead_units(1), &[12]);
    }

    #[test]
    fn limits() {
        let mut g: GraveManager<u32> = GraveManager::new();
        for u in 0..32 {
            assert_eq!(g.add(0, u), Ok(GraveEvent::Added));
        }
        assert_eq!(g.add(0, 99), Ok(GraveEvent::DeleteUnit));
        assert_eq!(g.dead_count(0), 32);
        for k in 1..8 {
            g.add(k, 1).unwrap();
        }
        assert_eq!(g.add(8, 1), Err(KingdomOverflow));
    }

    #[test]
    fn prerequisite_range_is_half_open() {
        assert!(!dead_heroes_in_range(0, 1, 3));
        assert!(dead_heroes_in_range(1, 1, 3));
        assert!(dead_heroes_in_range(2, 1, 3));
        assert!(!dead_heroes_in_range(3, 1, 3));
        assert!(!dead_heroes_in_range(1, 1, 1));
    }

    #[test]
    fn resurrect_request_takes_first_match_only() {
        let mut r = ResurrectRequest::new("hero_warrior", "player");
        assert!(!r.matches(false, "hero_warrior"));
        assert!(!r.matches(true, "hero_rogue"));
        assert!(r.matches(true, "hero_warrior"));
        assert!(!r.matches(true, "hero_warrior"));
    }
}
