//! Game::Upgrades (vtable 0x896d90, DDA 0x53c040, OnNotify 0x53b6d0): building levels.
//!
//! Def node: `{"Upgrades" {available {slot} {slot} ...} {currentupgrade n} {max_upgrade n}}`
//! where each head-less slot holds `{money m}{health h}{building_value v}{cost "res" n ...}`
//! and any number of `{add_action "a"}` / `{remove_action "a"}` (loader 0x53b800, slot reader 0x53afc0).
//! Slots are 0x60 bytes at +0x24 (count +0x20, at most 5); current level +0x208,
//! "announced" flag +0x204, pay flag +0x20c, max_upgrade +0x210 (-1 = none).
//!
//! Flow: [`Upgrades::start_next`] (GotoNextUpgrade 0x53bcf0) raises max health by the slot's
//! health, pays the cost, increments the level and puts the building back in construction;
//! peasants build it up to the new max; completion (0x544420) calls [`Upgrades::on_built`]
//! (0x53b720), which applies the slot's money and actions; the 0.5 s infrequent check
//! (0x53af10) announces the level (event 0x6ad114) once the building is ready.

use super::building::ValueBounds;
use super::sdl;
use m2_sdl::Node;
use m2_sim::num::st;

/// Most slots the StackArray<5> at +0x24 holds.
pub const MAX_SLOTS: usize = 5;

/// One upgrade level (0x60-byte slot).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpgradeSlot {
    /// `cost`: price list of (resource, amount) pairs (virtual price list in the slot); economy prices it.
    pub cost: Vec<(String, f32)>,
    /// `money` (+0x20): handed to the TreasuresGenerator when the level is built (0x724880).
    pub money: f32,
    /// `health` (+0x24): added to max health when the upgrade starts; values <= 1e-6 load as 0.
    pub health: f32,
    /// `building_value` (+0x1c).
    pub building_value: f32,
    /// `add_action` names (+0x28), added to the ActionManager when built (0x70d110).
    pub add_action: Vec<String>,
    /// `remove_action` names (+0x44), removed from the ActionManager when built (0x70c900).
    pub remove_action: Vec<String>,
}

impl UpgradeSlot {
    /// Reads one slot node (0x53afc0); keys compare without case, later keys overwrite.
    pub fn from_node(n: &Node) -> Self {
        let mut s = UpgradeSlot::default();
        for c in n.children() {
            let k = c.name.to_ascii_lowercase();
            match k.as_str() {
                "cost" => s.cost = sdl::pairs(c),
                "money" => s.money = sdl::f32_at(c, 0).unwrap_or(0.0),
                "health" => {
                    let h = sdl::f32_at(c, 0).unwrap_or(0.0);
                    s.health = if h as f64 <= 1e-6f32 as f64 { 0.0 } else { h };
                }
                "building_value" => s.building_value = sdl::f32_at(c, 0).unwrap_or(0.0),
                "add_action" => s.add_action.extend(sdl::strings(c)),
                "remove_action" => s.remove_action.extend(sdl::strings(c)),
                _ => {}
            }
        }
        s
    }
}

/// Upgrades data as loaded from a def.
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradesDef {
    /// `available` slots, at most [`MAX_SLOTS`].
    pub slots: Vec<UpgradeSlot>,
    /// `currentupgrade` (+0x208), 0 when absent.
    pub current: i32,
    /// `max_upgrade` (+0x210), -1 when absent.
    pub max_upgrade: i32,
    /// Slots beyond [`MAX_SLOTS`] that were dropped.
    pub dropped_slots: usize,
}

impl Default for UpgradesDef {
    fn default() -> Self {
        UpgradesDef { slots: Vec::new(), current: 0, max_upgrade: -1, dropped_slots: 0 }
    }
}

impl UpgradesDef {
    /// Reads an `Upgrades` node (0x53b800).
    pub fn from_node(n: &Node) -> Self {
        let mut d = UpgradesDef::default();
        for c in n.children() {
            let k = c.name.to_ascii_lowercase();
            match k.as_str() {
                "available" => {
                    d.slots.clear();
                    d.dropped_slots = 0;
                    for s in c.children() {
                        if d.slots.len() < MAX_SLOTS {
                            d.slots.push(UpgradeSlot::from_node(s));
                        } else {
                            d.dropped_slots += 1;
                        }
                    }
                }
                "currentupgrade" => d.current = sdl::i64_at(c, 0).unwrap_or(0) as i32,
                "max_upgrade" => d.max_upgrade = sdl::i64_at(c, 0).unwrap_or(-1) as i32,
                _ => {}
            }
        }
        d
    }
}

/// Answer of the can-upgrade test 0x53bc70 (0 = allowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UpgradeCheck {
    /// The next level may start.
    Ok = 0,
    /// Already at the highest allowed level.
    AtMaximum = 1,
    /// The owner has no kingdom (nationality +0x2c is 0) (0x53b180).
    NoKingdom = 2,
    /// The kingdom cannot pay the cost (0x4b1220).
    CannotAfford = 3,
    /// A listener of event 0x6ad115 refused.
    Vetoed = 4,
    /// Building not ready while the pay flag (+0x20c) is set.
    NotReady = 5,
}

/// What the world answers for the can-upgrade test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpgradeContext {
    /// Building state is Ready (0x542f10).
    pub building_ready: bool,
    /// The owner has a kingdom.
    pub has_kingdom: bool,
    /// The kingdom can pay the cost of the next slot (economy, 0x4b1220).
    pub can_afford: bool,
    /// No listener of event 0x6ad115 refused.
    pub allowed_by_listeners: bool,
    /// Level limit of the scene's UpgradesLimitations extender (0xacadcc, 0x53ca40/0x53cad0), if any.
    pub scene_limit: Option<i32>,
}

/// Runtime Upgrades state.
#[derive(Debug, Clone, PartialEq)]
pub struct Upgrades {
    /// Loaded data.
    pub def: UpgradesDef,
    /// Current level (+0x208).
    pub current: i32,
    /// Level announced (+0x204); cleared when an upgrade starts.
    pub announced: bool,
    /// Pay flag (+0x20c): the readiness test applies.
    pub pay: bool,
    /// Subscribed to the 0.5 s infrequent quant (0x48f450 / 0x48f100).
    pub subscribed: bool,
}

/// What starting an upgrade changed.
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeStart {
    /// New level.
    pub level: i32,
    /// Index of the slot used.
    pub slot: usize,
    /// Max health after the raise.
    pub new_max_health: f32,
    /// Cost to pay (economy, 0x53b270 -> 0x4b1280); empty for the free path 0x53be00.
    pub cost: Vec<(String, f32)>,
    /// Health percent stored in Building +0xc0 by 0x5467f0 so the drop is not seen as damage.
    pub last_percent: f32,
}

impl Upgrades {
    /// Runtime state from a def.
    pub fn new(def: UpgradesDef) -> Self {
        let current = def.current;
        Upgrades { def, current, announced: true, pay: true, subscribed: false }
    }

    /// Highest level allowed (0x53bb40): `max_upgrade` when set, else the scene limit minus one,
    /// else the slot count; never above the slot count.
    pub fn max_level(&self, scene_limit: Option<i32>) -> i32 {
        let n = self.def.slots.len() as i32;
        if self.def.max_upgrade != -1 {
            return n.min(self.def.max_upgrade);
        }
        if let Some(l) = scene_limit {
            return n.min(l - 1);
        }
        n
    }

    /// Can-upgrade test (0x53bc70).
    pub fn check(&self, ctx: &UpgradeContext) -> UpgradeCheck {
        if self.max_level(ctx.scene_limit) <= self.current {
            return UpgradeCheck::AtMaximum;
        }
        if !ctx.building_ready && self.pay {
            return UpgradeCheck::NotReady;
        }
        // 0x53b180 gets the pay flag as its second argument: the kingdom and cost tests, and
        // the veto of event 0x6ad115 (which is still raised), only count when it is set.
        if self.pay {
            if !ctx.has_kingdom {
                return UpgradeCheck::NoKingdom;
            }
            if !ctx.can_afford {
                return UpgradeCheck::CannotAfford;
            }
            if !ctx.allowed_by_listeners {
                return UpgradeCheck::Vetoed;
            }
        }
        UpgradeCheck::Ok
    }

    /// GotoNextUpgrade (0x53bcf0, after a successful check; `paid = false` is the free path 0x53be00):
    /// raises max health by the slot's health (value kept, so the percent drops), clears
    /// `announced`, subscribes to the infrequent quant, increments the level. The caller then
    /// sets in_build, the pieces of the new level and the zones named `_l<level>` (0x5467f0, 0x53ade0).
    /// Returns `None` when the current level has no slot.
    pub fn start_next(&mut self, health: &mut ValueBounds, paid: bool) -> Option<UpgradeStart> {
        if self.current < 0 {
            return None;
        }
        let slot_index = self.current as usize;
        let slot = self.def.slots.get(slot_index)?.clone();
        health.max = st(health.max as f64 + slot.health as f64);
        self.announced = false;
        self.subscribed = true;
        self.current += 1;
        Some(UpgradeStart {
            level: self.current,
            slot: slot_index,
            new_max_health: health.max,
            cost: if paid { slot.cost.clone() } else { Vec::new() },
            last_percent: st(health.percent()),
        })
    }

    /// Construction of the level finished (0x53b720): the slot of the level just built
    /// (`current - 1`), whose money and actions the caller applies (0x53b2e0).
    pub fn on_built(&self) -> Option<&UpgradeSlot> {
        let i = self.current - 1;
        if i < 0 {
            return None;
        }
        self.def.slots.get(i as usize)
    }

    /// Infrequent callback (0x53af10, every 0.5 s while subscribed): announces the level once the
    /// building is ready. Returns the level for event 0x6ad114 {building, level}, and unsubscribes.
    pub fn infrequent(&mut self, building_ready: bool) -> Option<i32> {
        if !self.subscribed || self.announced || !building_ready {
            return None;
        }
        self.announced = true;
        self.subscribed = false;
        Some(self.current)
    }

    /// Building value of a building with base value `base` (Building+0x24) at the current level
    /// (0x543a90): base plus the `building_value` of every slot below the current level, summed
    /// without rounding. The city value (0x538690, see `spawn::prereq`) adds these into an f32.
    pub fn building_value(&self, base: f32) -> f64 {
        let n = (self.current.max(0) as usize).min(self.def.slots.len());
        self.def.slots[..n].iter().fold(base as f64, |a, s| a + s.building_value as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn castle_like() -> UpgradesDef {
        let src = br#"{"Upgrades"
            {available
                { {money 75} {health 1000} {building_value 1} {cost "money" 2000} }
                { {money 150} {health 1500} {building_value 1} {cost "money" 4000} {add_action "a1"} {add_action "a2"} }
            }
        }"#;
        let nodes = sdl::parse(src).expect("parse");
        UpgradesDef::from_node(&nodes[0])
    }

    #[test]
    fn loads_slots() {
        let d = castle_like();
        assert_eq!(d.slots.len(), 2);
        assert_eq!(d.slots[0].money, 75.0);
        assert_eq!(d.slots[1].health, 1500.0);
        assert_eq!(d.slots[1].cost, vec![("money".to_string(), 4000.0)]);
        assert_eq!(d.slots[1].add_action, vec!["a1".to_string(), "a2".to_string()]);
        assert_eq!(d.max_upgrade, -1);
    }

    #[test]
    fn upgrade_flow() {
        let mut u = Upgrades::new(castle_like());
        let ctx = UpgradeContext { building_ready: true, has_kingdom: true, can_afford: true, allowed_by_listeners: true, scene_limit: None };
        assert_eq!(u.max_level(None), 2);
        assert_eq!(u.max_level(Some(2)), 1);
        assert_eq!(u.check(&ctx), UpgradeCheck::Ok);
        assert_eq!(u.check(&UpgradeContext { building_ready: false, ..ctx }), UpgradeCheck::NotReady);
        assert_eq!(u.check(&UpgradeContext { can_afford: false, ..ctx }), UpgradeCheck::CannotAfford);
        // Without the pay flag 0x53b180 skips the kingdom, cost and veto tests (REA exe-decomp 0x53b180.c).
        let mut free = u.clone();
        free.pay = false;
        let poor = UpgradeContext { building_ready: false, has_kingdom: false, can_afford: false, allowed_by_listeners: false, ..ctx };
        assert_eq!(free.check(&poor), UpgradeCheck::Ok);
        assert_eq!(u.check(&UpgradeContext { allowed_by_listeners: false, ..ctx }), UpgradeCheck::Vetoed);
        let mut h = ValueBounds::bounded(2000.0, 0.0, 2000.0);
        let s = u.start_next(&mut h, true).expect("slot");
        assert_eq!((s.level, s.slot, s.new_max_health), (1, 0, 3000.0));
        assert_eq!(h.value, 2000.0);
        assert_eq!(s.last_percent, st(2000.0 / 3000.0 * 100.0));
        assert_eq!(u.infrequent(false), None);
        assert_eq!(u.on_built().map(|s| s.money), Some(75.0));
        assert_eq!(u.infrequent(true), Some(1));
        assert_eq!(u.infrequent(true), None);
        assert_eq!(u.building_value(0.5), 1.5);
        u.start_next(&mut h, false).expect("slot 2");
        assert_eq!(u.check(&ctx), UpgradeCheck::AtMaximum);
        assert!(u.start_next(&mut h, true).is_none());
    }
}
