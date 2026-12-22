//! DelayedUnitUpgrade (guild unit upgrades: swap a unit for its upgraded type after a delay) and
//! TemporaryActionHolder (timed shop actions such as magic_call_to_arms).

use m2_sim::num::st;

use super::{EntityId, Event};

/// `m2UnitUpgradeDelay` (object 0xacba30, value 0xacba5c): compiled default, seconds.
pub const UNIT_UPGRADE_DELAY_DEFAULT: f32 = 1.0;
/// `m2UnitUpgradeDelay` shipped .con value.
pub const UNIT_UPGRADE_DELAY_SHIPPED: f32 = 0.5;
/// `m2DefaultUpgradedUnitTreasures` (object 0xacb598, value 0xacb5c4): compiled default.
pub const UPGRADED_UNIT_TREASURES_DEFAULT: f32 = 100.0;
/// `m2DefaultUpgradedUnitTreasures` shipped .con value.
pub const UPGRADED_UNIT_TREASURES_SHIPPED: f32 = 600.0;
/// `m2UnitUpgradeFx` (object 0xacb9e8, std::string 0xacba14): compiled default.
pub const UNIT_UPGRADE_FX_DEFAULT: &str = "";
/// `m2UnitUpgradeFx` shipped .con value.
pub const UNIT_UPGRADE_FX_SHIPPED: &str = "unit_upgrade_fx";

/// Effective unit-upgrade console settings; Default = shipped values.
#[derive(Clone, Debug, PartialEq)]
pub struct UpgradeSettings {
    /// m2UnitUpgradeDelay.
    pub delay: f32,
    /// m2DefaultUpgradedUnitTreasures (gold put on the new unit's cash card).
    pub treasures: f32,
    /// m2UnitUpgradeFx (entity spawned when the upgrade starts).
    pub fx: String,
}

impl Default for UpgradeSettings {
    fn default() -> Self {
        UpgradeSettings {
            delay: UNIT_UPGRADE_DELAY_SHIPPED,
            treasures: UPGRADED_UNIT_TREASURES_SHIPPED,
            fx: UNIT_UPGRADE_FX_SHIPPED.into(),
        }
    }
}

/// Engine services the swap needs, called in the exe's order (0x564720).
pub trait UpgradeEngine {
    /// Entity still exists.
    fn exists(&self, e: EntityId) -> bool;
    /// Knockback ext (index 0x44a0c0) +0x18 is set.
    fn knocked_back(&self, unit: EntityId) -> bool;
    /// Dead (0x44a1c0).
    fn dead(&self, unit: EntityId) -> bool;
    /// Spawn `target` at the old unit's position (Manager 0), add nationality and copy the kingdom.
    fn spawn_replacement(&mut self, target: &str, old: EntityId) -> Option<EntityId>;
    /// SetOwnerBuilding 0x716fc0.
    fn set_owner_building(&mut self, unit: EntityId, guild: EntityId);
    /// Copy the NameExtender (index 0x46ea80) string (0x567b80).
    fn copy_name(&mut self, from: EntityId, to: EntityId);
    /// Delete the old unit.
    fn delete(&mut self, unit: EntityId);
    /// (level, locked +0x1c4, max level Level+0x18) of a unit.
    fn level(&self, unit: EntityId) -> (i64, bool, i64);
    /// Set the level and send notify 0x35 (0x56a820).
    fn set_level(&mut self, unit: EntityId, level: i64);
    /// Copy tags.
    fn copy_tags(&mut self, from: EntityId, to: EntityId);
    /// UI call 0x63e340 when the kingdom is the local player's.
    fn notify_local(&mut self, new: EntityId);
    /// Cash card +0x48: reset 0x4b0fe0(0,1), then vt[3](0, treasures) (economy).
    fn reset_cash_card(&mut self, unit: EntityId, treasures: f32);
    /// Copy lord_id (+0x28).
    fn copy_lord_id(&mut self, from: EntityId, to: EntityId);
    /// Population add when a shop CommodityUnit for the new type has +0x13c set.
    fn population_add(&mut self, unit: EntityId);
}

/// Outcome of one DelayedUnitUpgrade quant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeOutcome {
    /// Delay not over.
    Waiting,
    /// Due but blocked (no owner/guild, knockback, dead, spawn failure); retried every quant [O].
    Blocked,
    /// Swapped; the new unit.
    Swapped(EntityId),
}

/// Level the new unit takes (0x56a820) [O]: the old level only if not locked and 1 < L < max.
/// [U] whether a max-level unit therefore restarts at its def level.
pub fn carried_level(old_level: i64, locked: bool, max_level: i64) -> Option<i64> {
    (!locked && 1 < old_level && old_level < max_level).then_some(old_level)
}

/// "delayed_unit_upgrade" extender (vt 0x89aaa0, loader 0x564620) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct DelayedUnitUpgrade {
    /// +0x18 delay seconds.
    pub delay: f32,
    /// +0x1c elapsed seconds.
    pub elapsed: f32,
    /// +0x20 target unit type (CommodityUnitUpgrade+0x188).
    pub target: String,
    /// +0x3c owner guild building.
    pub owner_guild: Option<EntityId>,
}

impl DelayedUnitUpgrade {
    /// BuyUnitUpgradeOrderCallback::OnComplete 0x5817c0 [O]: the caller also logs, spawns
    /// `settings.fx` at the unit and stops its mover (vt[25]).
    pub fn start(settings: &UpgradeSettings, target: &str, guild: Option<EntityId>) -> Self {
        DelayedUnitUpgrade { delay: settings.delay, elapsed: 0.0, target: target.into(), owner_guild: guild }
    }

    /// Timer part of 0x564720 [O]: elapsed = f32(dt + elapsed); due when the unrounded sum >= delay.
    pub fn advance(&mut self, dt: f32) -> bool {
        let sum = dt as f64 + self.elapsed as f64;
        self.elapsed = st(sum);
        !(sum < self.delay as f64)
    }

    /// One quant (NC 9 → 0x564720, not gated) [O]; on Swapped the caller drops this extender with the
    /// old unit. Old level and lord are read before the delete (the exe reads them after).
    pub fn quant(&mut self, dt: f32, unit: EntityId, settings: &UpgradeSettings, e: &mut impl UpgradeEngine, events: &mut Vec<Event>) -> UpgradeOutcome {
        if !self.advance(dt) {
            return UpgradeOutcome::Waiting;
        }
        let Some(guild) = self.owner_guild.filter(|g| e.exists(*g)) else { return UpgradeOutcome::Blocked };
        if !e.exists(unit) || e.knocked_back(unit) || e.dead(unit) {
            return UpgradeOutcome::Blocked;
        }
        let Some(new) = e.spawn_replacement(&self.target, unit) else { return UpgradeOutcome::Blocked };
        e.set_owner_building(new, guild);
        e.copy_name(unit, new);
        let (old_level, _, _) = e.level(unit);
        e.delete(unit);
        let (_, locked, max) = e.level(new);
        if let Some(l) = carried_level(old_level, locked, max) {
            e.set_level(new, l);
        }
        e.copy_tags(unit, new);
        e.notify_local(new);
        e.reset_cash_card(new, settings.treasures);
        e.copy_lord_id(unit, new);
        events.push(Event::UnitUpgraded { old: unit, new });
        e.population_add(new);
        UpgradeOutcome::Swapped(new)
    }
}

/// One ActionRecord (0x3c bytes, vt 0x89ab88; loader 0x565920 keys action, life_t, elapsed_t,
/// action_owner, fx) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct ActionRecord {
    /// +4 action tag.
    pub action: String,
    /// +8 life seconds (shop "Work time").
    pub life: f32,
    /// +0xc elapsed seconds.
    pub elapsed: f32,
    /// +0x10 fx id (shop FXName).
    pub fx: String,
    /// +0x34 fx entity once spawned.
    pub fx_entity: Option<EntityId>,
}

/// What the caller does after [`TemporaryActionHolder::add`] (0x5657f0) [O].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionStart {
    /// Spawn the fx at the owner (0x5654b0): only when start_count == 0.
    pub spawn_fx: bool,
    /// With the owner's actions ext (index 0x4f8ba0): add the action (0x70d110) then call 0x70d6f0 this many times.
    pub casts: u32,
}

/// What the caller does after an update (0x5658b0 / 0x5663d0) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct HolderUpdate {
    /// Remove the action from the owner (0x70c900) and delete the fx: unrounded sum >= life.
    pub expired: Option<ActionRecord>,
    /// The record was removed (life <= f32 elapsed; NaN kept). [I] a rounding-only removal skips `expired`.
    pub removed: bool,
}

/// "temporary_action_holder" extender (vt 0x89abc8, ctor 0x565640): count +0x18, one record +0x1c [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemporaryActionHolder {
    /// The record, if running (0x565610 tests this).
    pub record: Option<ActionRecord>,
}

impl TemporaryActionHolder {
    /// Add 0x565e30(tag, life, start_count, fx) from BuyTemporaryActionOrderCallback 0x581f60 (Work time
    /// +0x170, Pets cast count +0x1a0, FXName) [O]: fails without owner or with a running record.
    pub fn add(&mut self, has_owner: bool, action: &str, life: f32, start_count: u32, fx: &str) -> Option<ActionStart> {
        if !has_owner || self.record.is_some() {
            return None;
        }
        self.record = Some(ActionRecord { action: action.into(), life, elapsed: 0.0, fx: fx.into(), fx_entity: None });
        Some(ActionStart { spawn_fx: start_count == 0, casts: start_count })
    }

    /// NC 9 → 0x565f70: update 0x5658b0 then cleanup 0x5663d0 [O].
    pub fn update(&mut self, dt: f32) -> HolderUpdate {
        let mut out = HolderUpdate { expired: None, removed: false };
        let Some(r) = self.record.as_mut() else { return out };
        let sum = dt as f64 + r.elapsed as f64;
        r.elapsed = st(sum);
        if sum >= r.life as f64 {
            out.expired = Some(r.clone());
        }
        if r.life <= r.elapsed {
            self.record = None;
            out.removed = true;
        }
        out
    }

    /// (elapsed, life) for the PM progress display (0x57bdf0).
    pub fn progress(&self) -> Option<(f32, f32)> {
        self.record.as_ref().map(|r| (r.elapsed, r.life))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_timer_fires_on_second_quant() {
        let s = UpgradeSettings::default();
        let mut d = DelayedUnitUpgrade::start(&s, "hero_x2", Some(EntityId(1)));
        assert!(!d.advance(0.25));
        assert!(d.advance(0.25));
        assert_eq!(d.elapsed, 0.5);
        assert_eq!(carried_level(3, false, 10), Some(3));
        assert_eq!(carried_level(1, false, 10), None);
        assert_eq!(carried_level(10, false, 10), None);
        assert_eq!(carried_level(3, true, 10), None);
    }

    #[test]
    fn holder_runs_for_work_time() {
        let mut h = TemporaryActionHolder::default();
        assert_eq!(h.add(true, "magic_call_to_arms", 1.0, 4, ""), Some(ActionStart { spawn_fx: false, casts: 4 }));
        assert!(h.add(true, "x", 1.0, 0, "").is_none());
        let u = h.update(0.5);
        assert!(u.expired.is_none() && !u.removed);
        assert_eq!(h.progress(), Some((0.5, 1.0)));
        let u = h.update(0.5);
        assert!(u.expired.is_some() && u.removed && h.record.is_none());
        assert_eq!(h.add(true, "t", 225.0, 0, "fx").unwrap().spawn_fx, true);
    }
}
