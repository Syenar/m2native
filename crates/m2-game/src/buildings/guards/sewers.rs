//! `Game::Sewers` (vt 0x896f50, size 0x4c, ctor 0x53d340): a building that
//! is also a `Game::Guild` (interface vt 0x896f04 at +0x18) whose members
//! are the units it spawns, with a list of levels it can be rebuilt into,
//! plus the scene-wide list of every entity carrying this extender
//! (0xacae30, used by the place finder and the debug bot).
//!
//! Graveyards also carry `{"Sewers"}` (no levels), so they are in the
//! scene list too. The rats themselves come from the def's
//! `entityspawner` / `spawner_extender` (spawning area); the castle's
//! `sewers_spawner1..6` global spawn programs are what place sewers on the
//! map (spawning area). No timer and no RNG in this extender.

use m2_sdl::Node;

use super::super::sdl;
use super::EntityId;

/// Bit of entity +0xb4 that keeps an entity out of the scene list
/// (0x53d810 on notify 0x7ffffff1) [I: preview/ghost entities].
pub const UNLISTED_ENTITY_FLAG: u32 = 0x100;

/// Fields of a `sewers` node (loader 0x53d960).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SewersDef {
    /// +0x1c..+0x28 `level` raw entity types in order (Sewers::Level
    /// vt 0x896ed4, Load 0x53cb70); level 0 is the entity itself.
    pub levels: Vec<String>,
    /// +0x2c `currentlevel` (default 0).
    pub current_level: i64,
    /// +0x31 `terrainplaned`: set by the token's presence; no value read.
    pub terrain_planed: bool,
    /// `guildentity` ids of a saved game (pushed into the units list).
    pub guild_entities: Vec<EntityId>,
}

impl SewersDef {
    /// Ctor defaults (0x53d340) with one node applied.
    pub fn from_node(node: &Node) -> Self {
        let mut d = SewersDef::default();
        d.apply_node(node);
        d
    }

    /// Apply one node (0x53d960): the node start arms a reset, so the first
    /// `level` of this node replaces the list instead of appending.
    pub fn apply_node(&mut self, node: &Node) {
        let mut reset = true;
        for c in node.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "level" => {
                    if reset {
                        self.levels.clear();
                        reset = false;
                    }
                    self.levels.push(sdl::str_at(c, 0).unwrap_or_default());
                }
                "terrainplaned" => self.terrain_planed = true,
                "currentlevel" => {
                    if let Some(v) = sdl::i64_at(c, 0) {
                        self.current_level = v;
                    }
                }
                "guildentity" => self.guild_entities.extend((0..c.values().count()).filter_map(|i| sdl::i64_at(c, i)).map(|v| v as u16)),
                _ => {} // "dummytoselect" is skipped as a block
            }
        }
    }
}

/// What "GotoNextUpgrade" decides (DDA 0x53d8c0 -> 0x53d420).
#[derive(Debug, Clone, PartialEq)]
pub enum UpgradeDecision {
    /// `levels.len() <= current + 1` (unsigned): console warning "Can't
    /// upgrade sewers: current level is maximum" (line 0x95); nothing changes.
    AtMaximum,
    /// Delete the owner entity, spawn `raw_type` at the same position,
    /// direction and manager byte, give it the owner's kingdom (creating
    /// "entitynationality" when missing, 0x65c980) and this extender state.
    /// If the spawn fails: warning "model not found" (line 0x90).
    Replace {
        /// `levels[current + 1]`.
        raw_type: String,
        /// Sewers state of the new entity: levels copied (0x53e230), level
        /// + 1, terrain flag copied.
        new_state: Sewers,
    },
}

/// Live state of one Sewers extender.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sewers {
    /// +0x1c level raw types.
    pub levels: Vec<String>,
    /// +0x2c.
    pub current_level: i64,
    /// +0x31: the ground under the building has been planed once.
    pub terrain_planed: bool,
    /// +0x34 Guild::UnitsList (+0x40..+0x48): spawned members in order.
    pub units: Vec<EntityId>,
}

impl Sewers {
    /// Extender state from its def.
    pub fn new(def: &SewersDef) -> Self {
        Sewers { levels: def.levels.clone(), current_level: def.current_level, terrain_planed: def.terrain_planed, units: def.guild_entities.clone() }
    }

    /// GotoNextUpgrade (0x53d420), only when the DDA context check 0x4b8ad0
    /// passes (who sends it for sewers is not known).
    pub fn goto_next_upgrade(&self) -> UpgradeDecision {
        let next = (self.current_level as u32).wrapping_add(1);
        if (self.levels.len() as u64) <= next as u64 {
            return UpgradeDecision::AtMaximum;
        }
        UpgradeDecision::Replace {
            raw_type: self.levels[next as usize].clone(),
            new_state: Sewers { levels: self.levels.clone(), current_level: self.current_level + 1, terrain_planed: self.terrain_planed, units: Vec::new() },
        }
    }

    /// NC_Spawn (0x53d190): true exactly once (flag +0x31): the caller then
    /// spawns "m2dummy" at the owner's position, direction, manager and
    /// scale (+0x60), copies the owner's zone areas to it, turns its
    /// obstacles off, adds a "buildground" extender and planes (0x54e8b0).
    pub fn on_spawn(&mut self) -> bool {
        if self.terrain_planed {
            return false;
        }
        self.terrain_planed = true;
        true
    }

    /// Guild slot 0 (0x53d760): append a member.
    pub fn add_unit(&mut self, id: EntityId) {
        self.units.push(id);
    }

    /// Guild slot 1 (0x53ce40): remove a member; false when absent.
    pub fn remove_unit(&mut self, id: EntityId) -> bool {
        match self.units.iter().position(|&u| u == id) {
            Some(i) => {
                self.units.remove(i);
                true
            }
            None => false,
        }
    }

    /// Notify 9 (0x53d810): drop members whose soft link died.
    pub fn compact_units(&mut self, alive: impl Fn(EntityId) -> bool) {
        self.units.retain(|&u| alive(u));
    }
}

/// The scene list of entities with a Sewers extender (vector at
/// 0xacae34..0xacae38, add-if-absent 0x4199d0, removal in dtor 0x783aa0).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SewersRegistry {
    /// Entries in insertion order.
    pub entries: Vec<EntityId>,
}

impl SewersRegistry {
    /// Notify 0x7ffffff1 (0x53d810): list the owner unless its +0xb4 has
    /// bit 0x100; already listed entities are not added twice.
    pub fn on_activate(&mut self, id: EntityId, entity_flags: u32) -> bool {
        if entity_flags & UNLISTED_ENTITY_FLAG != 0 || self.entries.contains(&id) {
            return false;
        }
        self.entries.push(id);
        true
    }

    /// Extender destroyed (dtor 0x53d0f0 -> 0x783aa0).
    pub fn remove(&mut self, id: EntityId) {
        self.entries.retain(|&e| e != id);
    }

    /// Notify 9 (0x4304b0): drop dead soft links.
    pub fn compact(&mut self, alive: impl Fn(EntityId) -> bool) {
        self.entries.retain(|&e| alive(e));
    }

    /// Entries within `r` of a ground point (0x53cdd0, used by the spawn
    /// place finder 0x684ca0, which wants 0): distance
    /// `sqrt((x-px)^2 + (y-py)^2 + z^2)` with the entry's own height z not
    /// differenced, strictly `< r`; dead links and NaN are not counted.
    pub fn count_within(&self, p: [f32; 2], r: f32, pos: impl Fn(EntityId) -> Option<[f32; 3]>) -> usize {
        self.entries
            .iter()
            .filter_map(|&e| pos(e))
            .filter(|q| {
                let dx = q[0] as f64 - p[0] as f64;
                let dy = q[1] as f64 - p[1] as f64;
                let z = q[2] as f64;
                (dx * dx + dy * dy + z * z).sqrt() < r as f64
            })
            .count()
    }

    /// Entries of one raw type (0x53cd10, no callers in the exe).
    pub fn count_of_type(&self, raw: &str, type_of: impl Fn(EntityId) -> Option<String>) -> usize {
        self.entries.iter().filter(|&&e| type_of(e).map(|t| t.eq_ignore_ascii_case(raw)).unwrap_or(false)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(text: &str) -> Node {
        sdl::parse(text.as_bytes()).unwrap().remove(0)
    }

    #[test]
    fn loader_and_upgrade_chain() {
        let d = SewersDef::from_node(&node("{\"sewers\" {level \"\"} {level \"sewers_l1\"}}"));
        assert_eq!(d.levels, vec!["".to_string(), "sewers_l1".to_string()]);
        let s = Sewers::new(&d);
        let UpgradeDecision::Replace { raw_type, new_state } = s.goto_next_upgrade() else { panic!() };
        assert_eq!(raw_type, "sewers_l1");
        assert_eq!(new_state.current_level, 1);
        assert_eq!(new_state.goto_next_upgrade(), UpgradeDecision::AtMaximum);
        // empty node (e.g. graveyard's {"Sewers"}): nothing to upgrade to
        assert_eq!(Sewers::new(&SewersDef::from_node(&node("{\"Sewers\"}"))).goto_next_upgrade(), UpgradeDecision::AtMaximum);
    }

    #[test]
    fn second_node_replaces_levels() {
        let mut d = SewersDef::from_node(&node("{\"sewers\" {level \"a\"} {level \"b\"}}"));
        d.apply_node(&node("{\"sewers\" {level \"c\"} {terrainplaned 0} {currentlevel 2}}"));
        assert_eq!(d.levels, vec!["c".to_string()]);
        assert!(d.terrain_planed); // presence counts, the 0 is not read
        assert_eq!(d.current_level, 2);
    }

    #[test]
    fn plane_once_and_members() {
        let mut s = Sewers::default();
        assert!(s.on_spawn());
        assert!(!s.on_spawn());
        s.add_unit(4);
        s.add_unit(5);
        assert!(s.remove_unit(4));
        assert!(!s.remove_unit(4));
        s.compact_units(|u| u != 5);
        assert!(s.units.is_empty());
    }

    #[test]
    fn registry_distance_is_strict_and_uses_own_height() {
        let mut reg = SewersRegistry::default();
        assert!(reg.on_activate(1, 0));
        assert!(!reg.on_activate(1, 0));
        assert!(!reg.on_activate(2, 0x100));
        assert!(reg.on_activate(3, 0x8));
        let pos = |e: EntityId| match e {
            1 => Some([3.0, 4.0, 0.0]),
            3 => Some([0.0, 0.0, 5.0]),
            _ => None,
        };
        assert_eq!(reg.count_within([0.0, 0.0], 5.0, pos), 0); // both exactly 5: strict
        assert_eq!(reg.count_within([0.0, 0.0], 5.0001, pos), 2);
        // the height of entry 3 counts even though the query is 2-D
        assert_eq!(reg.count_within([0.0, 0.0], 4.0, pos), 0);
        reg.compact(|e| e != 1);
        assert_eq!(reg.entries, vec![3]);
        assert_eq!(reg.count_of_type("sewers", |_| Some("Sewers".into())), 1);
        reg.remove(3);
        assert!(reg.entries.is_empty());
    }
}
