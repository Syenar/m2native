//! The castle's Jailer (`Game::Jailer`, vt 0x89b1dc, ctor 0x56b240; see
//! m2_game::buildings::guards::jailer and docs/gameplay.md 6.16): heroes
//! waiting inside a castle are sent back out when a guild can take them.
//!
//! * Event 0x6ad110 (construction finished, 0x544420): the castle's
//!   occupants from last to first; each hero for which FindHome (0x7172c0)
//!   finds a guild gets notify 0x56 (leave the safe building).
//! * Event 0x6ad11c (a guild member was deleted, 0x4135c0 with the dead
//!   unit's owner building): occupants first to last; each hero that
//!   building can take (0x449ef0: its hire list sells the hero's type)
//!   gets notify 0x56 and that building as its home (0x716fc0).
//!
//! Every castle gets both events (events are global). [I]: the occupants
//! are the units inside the castle in entity id order; FindHome takes the
//! first own living guild (id order) whose hire list sells the type;
//! notify 0x56 ends the unit's stay inside.

use m2_game::buildings::guards::jailer::{self, JailerWorld};
use m2_game::economy::trading::{CommodityKind, CommodityType};

use super::ai::Body;
use super::{Id, World};

struct Castle<'a> {
    w: &'a mut World,
    castle: Id,
    sent: Vec<Id>,
}

impl World {
    pub(crate) fn sells_unit(&self, b: Id, raw: &str) -> bool {
        self.ents.get(&b).is_some_and(|e| e.alive && !e.in_build)
            && self.seller_commodity(b, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(raw))).is_some()
    }

    fn castles(&self) -> Vec<Id> {
        self.ents.values().filter(|e| e.alive && e.has_class("castle")).map(|e| e.id).collect()
    }

    /// Event 0x6ad110 for every castle.
    pub(crate) fn jailer_built(&mut self) -> usize {
        let mut n = 0;
        for c in self.castles() {
            let mut j = Castle { w: self, castle: c, sent: Vec::new() };
            n += jailer::on_building_finished(&mut j, true);
        }
        n
    }

    /// Event 0x6ad11c for every castle, with the dead unit's home.
    pub(super) fn jailer_member_deleted(&mut self, building: Id) -> usize {
        let mut n = 0;
        for c in self.castles() {
            let mut j = Castle { w: self, castle: c, sent: Vec::new() };
            n += jailer::on_guild_member_deleted(&mut j, building);
        }
        n
    }

    /// Notify 0x56: a unit staying inside a building leaves at its next
    /// step (GoSafetyBuildingTask 0x511d00 sets its exit flag).
    pub(super) fn notify_leave_building(&mut self, id: Id) {
        if let Some(t) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.task.as_mut()) {
            if let Body::Visit { walk: None, until, .. } = &mut t.body {
                *until = 0;
            }
        }
    }
}

impl JailerWorld for Castle<'_> {
    type Unit = Id;
    type Building = Id;
    fn castle_occupants(&self) -> Vec<Option<Id>> {
        self.w.ents.values().filter(|e| e.alive && e.inside == Some(self.castle)).map(|e| Some(e.id)).collect()
    }
    fn is_hero(&self, u: Id) -> bool {
        self.w.ents.get(&u).is_some_and(|e| e.has_class("hero"))
    }
    fn find_home(&mut self, u: Id) -> bool {
        let Some(e) = self.w.ents.get(&u) else { return false };
        let (k, raw) = (e.kingdom, e.def.name.clone());
        let guild = self.w.ents.values().find(|b| b.kingdom.is_some() && b.kingdom == k && b.id != self.castle && self.w.sells_unit(b.id, &raw)).map(|b| b.id);
        match guild {
            Some(g) => {
                self.w.ents.get_mut(&u).unwrap().home = Some(g);
                true
            }
            None => false,
        }
    }
    /// 0x449ef0 [O]: refused while the Building's piece set +0xa8 (size
    /// +0xb0) is non-empty at upgrade index (0x543a40) <= 0; else its hire
    /// list must sell the hero's type. The part refresh 0x546400 fills
    /// +0xa8 with the building's linked `Game::BuildingPiece` entities of
    /// its current level whose `built` flag (+0x3b) is clear [O] (the
    /// piece's def reader 0x540880 names +0x39 `breakable`, +0x3a `broken`,
    /// +0x3b `built`). [R] run 31792: 71 `objectNNN_l1_dust_` / `l1_base_`
    /// pieces on a warrior guild just upgraded to index 1; run 27872: an
    /// empty set on a finished guild at index 0. The world does not track
    /// the pieces: unbuilt pieces at index 0 are taken to mean the first
    /// construction is unfinished (`in_build`) [I].
    fn can_join(&self, b: Id, u: Id) -> bool {
        let Some(bd) = self.w.ents.get(&b) else { return false };
        if bd.in_build && bd.upgrade.unwrap_or(0) <= 0 {
            return false;
        }
        self.w.ents.get(&u).is_some_and(|e| self.w.sells_unit(b, &e.def.name))
    }
    fn notify_leave(&mut self, u: Id) {
        self.sent.push(u);
        self.w.notify_leave_building(u);
    }
    fn set_owner_building(&mut self, u: Id, b: Id) {
        if let Some(e) = self.w.ents.get_mut(&u) {
            e.home = Some(b);
        }
    }
}
