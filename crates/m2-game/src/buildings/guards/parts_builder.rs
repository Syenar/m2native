//! `Game::AI::PartsBuilder` (vt 0x891de0, index getter 0x4f3ea0): the
//! tavern's party-forming session ("parts" = parties). The node is empty in
//! every shipped def (tavern, mks_tavern, unique_portal_tavern); saved maps
//! store `has_casting`, `heroes` and `party_data`.
//!
//! Editor/UI commands (DDA 0x4f7580): "add member" (actor id, rank >= 0,
//! 0x4f69e0), "remove member" (0x4f6bf0), "activate casting" (0x4f6880 ->
//! 0x4f62c0 registers the tavern with the scene PartsObserver 0xac5098 for
//! its kingdom), "deactivate casting" with `success` (0x4f70a0: unregister;
//! on success a party is created from `party_data` with a new id, members
//! are notified and the hero list is cleared). Party behaviour, the
//! observer and the gather price (m2PartyGatherCost) are other areas'. No
//! timer and no RNG here.

use m2_sdl::Node;

use super::super::sdl;
use super::EntityId;

/// Rank slots of the party being formed (party_data +4.., 4 x 0x20 bytes
/// at extender +0x30..+0xb0, scanned by 0x423a50).
pub const RANK_SLOTS: usize = 4;

/// Fields of a `parts_builder` node (loader 0x4f6e80).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartsBuilderDef {
    /// +0x18 `has_casting`: a party is being gathered.
    pub has_casting: bool,
    /// +0x20..+0x28 `heroes`: member entity ids (missing ones are logged
    /// "PartsBuilder::Load() <hero not found, id N>." and skipped).
    pub heroes: Vec<EntityId>,
    /// +0x2c `party_data`: the party description, loaded by its own
    /// reader (vt+4); kept as the raw node.
    pub party_data: Option<Node>,
}

impl PartsBuilderDef {
    /// Read one node (0x4f6e80).
    pub fn from_node(node: &Node) -> Self {
        let mut d = PartsBuilderDef::default();
        for c in node.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "has_casting" => d.has_casting = sdl::i64_at(c, 0).map(|v| v != 0).unwrap_or(false),
                "heroes" => d.heroes = (0..c.values().count()).filter_map(|i| sdl::i64_at(c, i)).map(|v| v as u16).collect(),
                "party_data" => d.party_data = Some(c.clone()),
                _ => {}
            }
        }
        d
    }
}

/// NC_Spawn (0x4f6080): when gathering was on and the tavern belongs to
/// the local player's kingdom (0x6549f0), the "start gathering" user
/// action (0x5b5d30, tavern id) is applied again.
pub fn restart_on_spawn(has_casting: bool, owner_is_local_player_kingdom: bool) -> bool {
    has_casting && owner_is_local_player_kingdom
}

/// Still gathering (0x4f5e10): casting on and at least one rank slot empty
/// (slot entity null or slot id -1, 0x423a50). The debug bot uses it.
pub fn still_gathering(has_casting: bool, slot_filled: [bool; RANK_SLOTS]) -> bool {
    has_casting && slot_filled.iter().any(|f| !f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_state_node() {
        let n = sdl::parse(b"{\"parts_builder\" {has_casting 1} {heroes 5 6} {party_data {members}}}").unwrap().remove(0);
        let d = PartsBuilderDef::from_node(&n);
        assert!(d.has_casting);
        assert_eq!(d.heroes, vec![5, 6]);
        assert!(d.party_data.is_some());
        let e = PartsBuilderDef::from_node(&sdl::parse(b"{\"parts_builder\"}").unwrap().remove(0));
        assert_eq!(e, PartsBuilderDef::default());
    }

    #[test]
    fn gathering_rules() {
        assert!(restart_on_spawn(true, true));
        assert!(!restart_on_spawn(true, false));
        assert!(still_gathering(true, [true, false, true, true]));
        assert!(!still_gathering(true, [true; 4]));
        assert!(!still_gathering(false, [false; 4]));
    }
}
