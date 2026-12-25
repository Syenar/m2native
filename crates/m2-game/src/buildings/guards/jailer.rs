//! `Game::Jailer` (eEventable at +0, eExtender at +8, vt 0x89b1dc, size
//! 0x20; ctor 0x56b240): the castle extender that sends heroes waiting
//! inside the castle back out when a guild can take them. It has no fields,
//! no tick, no timer and no RNG; its node `{"jailer"}` is empty (DDA
//! 0x56b1f0 and OnNotify 0x56b200 do nothing). All work is in the event
//! handler 0x56b3c0, which every castle receives (events are global).
//!
//! "Waiting inside the castle" means: listed in the castle's `Home`
//! extender (units inside a building, vt 0x89b264, occupant vector
//! +0x24..+0x28, getter-with-error 0x4e50f0).

/// Engine services the jailer needs (implemented by units/buildings).
pub trait JailerWorld {
    /// A unit entity.
    type Unit: Copy;
    /// A building entity.
    type Building: Copy;
    /// The castle's Home occupants in vector order (+0x24..+0x28); `None`
    /// for a dead soft link.
    fn castle_occupants(&self) -> Vec<Option<Self::Unit>>;
    /// Class tag "hero" (0x572060, tag 0xacb734).
    fn is_hero(&self, u: Self::Unit) -> bool;
    /// `Unit::FindHome` (0x7172c0, units area): look for a guild of the
    /// unit's kingdom with a free slot that hires its type, binding it.
    fn find_home(&mut self, u: Self::Unit) -> bool;
    /// Can this building take this hero (0x449ef0): it is a Building with a
    /// hire list (ext 0x44a060, list 0x58bfe0) containing the unit's type
    /// and, when the Building's part set +0xa8 (size +0xb0) is non-empty,
    /// an upgrade index (0x543a40) above 0 (the set: 0x546400's current-level
    /// `BuildingPiece`s whose `built` flag +0x3b is clear).
    /// No kingdom check is made here.
    fn can_join(&self, b: Self::Building, u: Self::Unit) -> bool;
    /// Entity notify 0x56 to the unit: "leave the safe building"
    /// (handled e.g. by GoSafetyBuildingTask 0x511d00, which sets +0x115).
    fn notify_leave(&mut self, u: Self::Unit);
    /// Make the building the unit's owner (0x716fc0; adds it to the guild).
    fn set_owner_building(&mut self, u: Self::Unit, b: Self::Building);
}

/// Event 0x6ad110 "building construction finished" (sent by 0x544420 when
/// Building +0x74 in_build clears; data = the Building extender). When the
/// data is present, walk the occupants from LAST to FIRST; every hero
/// whose `find_home` succeeds gets notify 0x56. Returns how many were sent.
pub fn on_building_finished<W: JailerWorld>(w: &mut W, data_present: bool) -> usize {
    if !data_present {
        return 0;
    }
    let mut sent = 0;
    for u in w.castle_occupants().into_iter().rev().flatten() {
        if w.is_hero(u) && w.find_home(u) {
            w.notify_leave(u);
            sent += 1;
        }
    }
    sent
}

/// Event 0x6ad11c "guild member deleted" (Guild::UnitsList 0x4135c0 on
/// entity-deleted event 0x32e7; data = the dead unit's owner building).
/// Walk the occupants FIRST to LAST without stopping; every hero the
/// building can take gets notify 0x56 and then that building as owner.
/// Returns how many were re-homed.
pub fn on_guild_member_deleted<W: JailerWorld>(w: &mut W, building: W::Building) -> usize {
    let mut moved = 0;
    for u in w.castle_occupants().into_iter().flatten() {
        if w.is_hero(u) && w.can_join(building, u) {
            w.notify_leave(u);
            w.set_owner_building(u, building);
            moved += 1;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        occ: Vec<Option<u16>>,
        heroes: Vec<u16>,
        homes: Vec<u16>,
        slots: usize,
        log: Vec<String>,
    }

    impl JailerWorld for World {
        type Unit = u16;
        type Building = u16;
        fn castle_occupants(&self) -> Vec<Option<u16>> {
            self.occ.clone()
        }
        fn is_hero(&self, u: u16) -> bool {
            self.heroes.contains(&u)
        }
        fn find_home(&mut self, u: u16) -> bool {
            self.log.push(format!("find {u}"));
            self.homes.contains(&u)
        }
        fn can_join(&self, _b: u16, _u: u16) -> bool {
            self.slots > 0
        }
        fn notify_leave(&mut self, u: u16) {
            self.log.push(format!("leave {u}"));
        }
        fn set_owner_building(&mut self, u: u16, b: u16) {
            self.slots -= 1;
            self.log.push(format!("own {u} {b}"));
        }
    }

    #[test]
    fn finished_walks_backwards_and_skips_non_heroes() {
        let mut w = World { occ: vec![Some(1), None, Some(2), Some(3)], heroes: vec![1, 3], homes: vec![1, 3], slots: 0, log: vec![] };
        assert_eq!(on_building_finished(&mut w, true), 2);
        assert_eq!(w.log, vec!["find 3", "leave 3", "find 1", "leave 1"]);
        assert_eq!(on_building_finished(&mut w, false), 0);
    }

    #[test]
    fn member_deleted_walks_forwards_until_slots_run_out() {
        let mut w = World { occ: vec![Some(1), Some(2), Some(3)], heroes: vec![1, 2, 3], homes: vec![], slots: 2, log: vec![] };
        assert_eq!(on_guild_member_deleted(&mut w, 50), 2);
        assert_eq!(w.log, vec!["leave 1", "own 1 50", "leave 2", "own 2 50"]);
    }
}
