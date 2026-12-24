//! Hero class upgrades (warrior → paladin / blademaster, ...): the
//! `unit_upgrade` price lists of shops.set (`{"Base entity" hero_warrior}
//! {"Target entity" hero_blademaster}`), the hero menu's
//! CheckUpgradeUnitAction / UpgradeUnitAction and the DelayedUnitUpgrade
//! swap.
//!
//! * CheckUpgradeUnitAction (vt 0x8a990c, ctor 0x629a50, execute 0x621810)
//!   [O]: visible when any shop's unit-upgrade commodity has the hero's
//!   def as its base (0x4494b0); active when a ready building of the
//!   hero's kingdom sells the button's commodity for that base (0x449990:
//!   the hero not knocked back, not dead, not inside), the kingdom can buy
//!   it (0x58a9f0, type 2) and the hero is not casting.
//! * UpgradeUnitActionUserAction execute 0x636c40 [O]: the same search,
//!   then a buy of type 2 (0x574290) with BuyUnitUpgradeOrderCallback
//!   (0x581450); the commodities have no production time, so the order
//!   completes at once [I] and OnComplete (0x5817c0) puts a
//!   DelayedUnitUpgrade of `m2UnitUpgradeDelay` (0.5 s) on the hero.
//! * The price (CommodityUnitUpgrade::GetCost 0x4cd430): the target's
//!   recruit cost scaled by the hero's level ([`unit_upgrade_cost`]).
//! * The swap (0x564720): a unit of the target def at the hero's place,
//!   owned by the selling guild, with its name, level (unless locked or
//!   out of range), tags and lord id; `m2DefaultUpgradedUnitTreasures`
//!   gold on its card; the old unit is deleted.

use m2_game::buildings::hire::upgrade::{carried_level, UpgradeSettings};
use m2_game::economy::prices::unit_upgrade_cost;
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::economy::treasure::{Keeper, Kind as Treasure};
use m2_sim::num::st;
use serde::{Deserialize, Serialize};

use super::build::{Offer, OfferState};
use super::{Event, Id, Kind, World};

/// A DelayedUnitUpgrade on a hero (+0x18 delay, +0x1c elapsed, +0x20
/// target, +0x3c guild).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingUpgrade {
    pub target: String,
    pub guild: Id,
    pub elapsed: f32,
}

impl World {
    /// Unit-upgrade commodities of any shop whose base is `base` (0x4494b0).
    fn upgrades_for<'a>(&'a self, base: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        self.shops.shops.iter().filter(|s| self.version_ok(s.version)).flat_map(|s| s.list(CommodityType::UnitUpgrade)).filter_map(move |c| match &c.kind {
            CommodityKind::UnitUpgrade { base_entity, target_entity } if self.version_ok(c.version) && base_entity.eq_ignore_ascii_case(base) => Some((c.name.as_str(), target_entity.as_str())),
            _ => None,
        })
    }

    /// The ready building of `k` that sells upgrade `name` for `base`, and
    /// the upgrade's target (0x449990).
    fn upgrade_seller(&self, k: usize, base: &str, name: &str) -> Option<(Id, String)> {
        self.ents.values().filter(|b| b.kind == Kind::Building && b.alive && !b.in_build && b.kingdom == Some(k)).find_map(|b| {
            let shop = self.shops.by_entity(&b.def.name).filter(|s| self.version_ok(s.version))?;
            shop.list(CommodityType::UnitUpgrade).iter().find_map(|c| match &c.kind {
                CommodityKind::UnitUpgrade { base_entity, target_entity } if self.version_ok(c.version) && c.name.eq_ignore_ascii_case(name) && base_entity.eq_ignore_ascii_case(base) => Some((b.id, target_entity.clone())),
                _ => None,
            })
        })
    }

    /// CommodityUnitUpgrade::GetCost (0x4cd430): the first `units`
    /// commodity for the target in the shops, scaled by the hero's level.
    pub fn unit_upgrade_price(&self, hero: Id, target: &str) -> f32 {
        let recruit = self
            .shops
            .shops
            .iter()
            .flat_map(|s| s.list(CommodityType::Units))
            .find(|c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(target)))
            .map(|c| c.base_cost())
            .unwrap_or_default();
        let level = self.ents.get(&hero).map(|e| e.level as i32);
        let s = m2_game::economy::consts::Settings::shipped();
        unit_upgrade_cost(&recruit, level, &s).map_or(0.0, |t| t.get(Treasure::Money))
    }

    /// CheckUpgradeUnitAction for `hero` and upgrade commodity `name`.
    pub fn unit_upgrade_offer(&self, hero: Id, name: &str) -> OfferState {
        let Some(e) = self.ents.get(&hero).filter(|e| e.is_unit() && e.kingdom.is_some()) else { return OfferState::HIDDEN };
        if self.upgrades_for(&e.def.name).next().is_none() {
            return OfferState::HIDDEN;
        }
        let k = e.kingdom.unwrap();
        let usable = e.alive && e.hp > 0.0 && e.inside.is_none() && !self.heroes.upgrades.contains_key(&hero);
        let Some((_, target)) = self.upgrade_seller(k, &e.def.name, name).filter(|_| usable) else {
            return OfferState { offer: Offer::Inactive, cost: None };
        };
        let cost = self.unit_upgrade_price(hero, &target);
        OfferState::of(self.treasury(Some(k)) >= cost, cost)
    }

    /// UpgradeUnitActionUserAction (0x636c40): pay and start the delayed
    /// swap.
    pub fn upgrade_unit(&mut self, hero: Id, name: &str) -> bool {
        if self.unit_upgrade_offer(hero, name).offer != Offer::Active {
            return false;
        }
        let e = &self.ents[&hero];
        let k = e.kingdom.unwrap();
        let Some((guild, target)) = self.upgrade_seller(k, &e.def.name.clone(), name) else { return false };
        let cost = self.unit_upgrade_price(hero, &target);
        if self.kingdoms.list[k].add(Treasure::Money, -cost).is_err() {
            return false;
        }
        self.heroes.upgrades.insert(hero, PendingUpgrade { target, guild, elapsed: 0.0 });
        true
    }

    /// DelayedUnitUpgrade quants (0x564720): due after the delay; blocked
    /// (retried) while the guild is gone or the hero is dead.
    pub(super) fn unit_upgrade_quant(&mut self) {
        if self.heroes.upgrades.is_empty() {
            return;
        }
        let set = UpgradeSettings::default();
        let dt = self.clock.delta;
        let ids: Vec<Id> = self.heroes.upgrades.keys().copied().collect();
        for id in ids {
            if !self.ents.contains_key(&id) {
                self.heroes.upgrades.remove(&id);
                continue;
            }
            let p = self.heroes.upgrades.get_mut(&id).unwrap();
            let sum = dt as f64 + p.elapsed as f64;
            p.elapsed = st(sum);
            if sum < set.delay as f64 {
                continue;
            }
            let p = p.clone();
            let old = &self.ents[&id];
            if !old.alive || old.hp <= 0.0 || !self.ents.get(&p.guild).is_some_and(|g| g.alive) {
                continue;
            }
            let (pos, kingdom, level, tags) = (old.pos, old.kingdom, old.level, old.tags.clone());
            let Some(new) = self.spawn_unit_at(&p.target, pos, kingdom, Some(p.guild)) else { continue };
            self.heroes.upgrades.remove(&id);
            if let Some(n) = self.heroes.names.remove(&id) {
                self.heroes.names.insert(new, n);
            }
            if let Some(l) = self.heroes.lord_ids.remove(&id) {
                self.heroes.lord_ids.insert(new, l);
            }
            self.party_member_gone(id);
            self.ents.remove(&id);
            let ne = &self.ents[&new];
            let lv = &ne.fighter.level;
            if carried_level(level, lv.locked, lv.max as i64).is_some() {
                self.set_level(new, level);
            }
            let ne = self.ents.get_mut(&new).unwrap();
            ne.tags = tags;
            ne.gold = set.treasures;
            self.events.push(Event::Died(id));
        }
    }
}

// ------------------------------------------------- temporary actions

/// A running shop temporary action on a building (TemporaryActionHolder
/// "temporary_action_holder", vt 0x89abc8: one ActionRecord with the
/// action tag, life = the commodity's `Work time`, elapsed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempAction {
    pub action: String,
    pub life: f32,
    pub elapsed: f32,
}

impl World {
    /// The building's first `temporary_action` commodity (warrior guild:
    /// magic_call_to_arms; magic tower: magic_tower_guard_attack) and its
    /// price (0x621160 reads price list 4, entry 0).
    fn temp_commodity(&self, building: Id) -> Option<(String, f32, f32)> {
        let b = self.ents.get(&building)?;
        let c = self.shops.by_entity(&b.def.name).filter(|s| self.version_ok(s.version))?.list(CommodityType::TemporaryAction).first().filter(|c| self.version_ok(c.version))?;
        let CommodityKind::TemporaryAction { action, work_time, .. } = &c.kind else { return None };
        Some((action.clone(), work_time.unwrap_or(0.0), c.money()))
    }

    /// CheckActivateBuildSpellAction (vt 0x8a9824, execute 0x621160; the
    /// magic tower's CheckActivateMTowerAction 0x626040 runs the same):
    /// visible for a ready building of the player's with a temporary
    /// action; active while none runs (0x565610) and the treasury holds
    /// the price.
    pub fn temp_action_offer(&self, building: Id) -> OfferState {
        let Some(b) = self.ents.get(&building).filter(|b| b.alive && b.kingdom.is_some()) else { return OfferState::HIDDEN };
        let Some((_, _, cost)) = self.temp_commodity(building) else { return OfferState::HIDDEN };
        let free = !b.in_build && !self.heroes.temp_actions.contains_key(&building);
        OfferState::of(free && self.treasury(b.kingdom) >= cost, cost)
    }

    /// ActivateBuildSpellAction: buy the temporary action
    /// (BuyTemporaryActionOrderCallback 0x581f60 → holder add 0x565e30 →
    /// 0x5657f0) [O]: with no casts (`Pets cast count` 0) the `FXName` fx is
    /// spawned at the building (0x5654b0; not shown by the port); with an
    /// ActionManager the action is added (0x70d110) and started on the
    /// building itself `Pets cast count` times (0x70d6f0 → 0x70d1f0). The
    /// warrior guild's `magic_call_to_arms` (4 casts, unit_actions.xml:
    /// self, `Summon {warrior_student; cap 3; removePets}`) thus calls
    /// three students: the fourth cast fails the pet cap (CanUse 0x4a1cc0,
    /// "AM: Cannot start action"). [I] the casts run at once (the game's
    /// start runs the action's animation first); the pets stand on the
    /// building's spot like other self-target summons (default vector
    /// (0, 0, 1), run 4112 [R]). The action itself is switched on in the
    /// ActionManager for the commodity's `Work time` (the magic tower's
    /// `magic_tower_guard_attack`, 0 casts, for 225 s) [O].
    pub fn buy_temp_action(&mut self, building: Id) -> bool {
        if self.temp_action_offer(building).offer != Offer::Active {
            return false;
        }
        let Some((action, life, cost)) = self.temp_commodity(building) else { return false };
        let k = self.ents[&building].kingdom.unwrap();
        if self.kingdoms.list[k].add(Treasure::Money, -cost).is_err() {
            return false;
        }
        let casts = self.temp_casts(building);
        self.heroes.temp_actions.insert(building, TempAction { action: action.clone(), life, elapsed: 0.0 });
        if self.ents[&building].def.action_manager {
            self.set_action_on(building, &action, true);
            if let Some(a) = self.defs.actions.actions.get(&action.to_ascii_lowercase()).cloned() {
                for _ in 0..casts {
                    self.cast_on_self(building, &a);
                }
            }
        }
        true
    }

    /// ActionManager Add 0x70d110 / Remove 0x70c900 of a def action (the
    /// def lists every temporary action switched off).
    fn set_action_on(&mut self, id: Id, action: &str, on: bool) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        if let Some(i) = e.def.actions.iter().position(|a| a.name.eq_ignore_ascii_case(action)) {
            if let Some(f) = e.fighter.active.get_mut(i) {
                *f = on;
            }
        }
    }

    /// The temporary action's fx running at `building` (0x5657f0 spawns
    /// the commodity's `FXName` at the building's position when it has no
    /// casts; 0x5658b0 deletes it at the end) [O].
    pub fn temp_action_fx(&self, building: Id) -> Option<String> {
        self.heroes.temp_actions.get(&building)?;
        if self.temp_casts(building) > 0 {
            return None;
        }
        let b = self.ents.get(&building)?;
        let c = self.shops.by_entity(&b.def.name)?.list(CommodityType::TemporaryAction).first()?;
        match &c.kind {
            CommodityKind::TemporaryAction { fx_name, .. } => fx_name.clone().filter(|n| !n.is_empty()),
            _ => None,
        }
    }

    /// The commodity's `Pets cast count`.
    fn temp_casts(&self, building: Id) -> u32 {
        let Some(b) = self.ents.get(&building) else { return 0 };
        let Some(c) = self.shops.by_entity(&b.def.name).and_then(|s| s.list(CommodityType::TemporaryAction).first().cloned()) else { return 0 };
        match &c.kind {
            CommodityKind::TemporaryAction { pets_cast_count, .. } => pets_cast_count.unwrap_or(0).max(0) as u32,
            _ => 0,
        }
    }

    /// One start of a self-target action on its owner: its summons, under
    /// the pet cap (living pets only, 0x4a1cc0).
    fn cast_on_self(&mut self, id: Id, a: &m2_game::combat::ActionDef) {
        let alive: Vec<Id> = self.ents.get(&id).map(|e| e.fighter.pets.clone()).unwrap_or_default().into_iter().filter(|p| self.ents.get(p).is_some_and(|e| e.alive)).collect();
        if let Some(e) = self.ents.get_mut(&id) {
            e.fighter.pets = alive;
        }
        let pets = self.ents.get(&id).map_or(0, |e| e.fighter.pets.len() as u32);
        if a.effects.iter().any(|e| matches!(e, m2_game::combat::Effect::Summon { cap, .. } if *cap > 0 && *cap <= pets)) {
            return;
        }
        for e in &a.effects {
            if let m2_game::combat::Effect::Summon { name, .. } = e {
                self.summon(id, id, name);
            }
        }
    }

    /// Holder update (0x5658b0 / 0x5663d0): the record goes when its
    /// elapsed time reaches its life, or with its building.
    /// At the end the action leaves the ActionManager (0x70c900), and a
    /// `removePets` summon sends notify 0 to each pet (0x4a1d30) [O]; [I]
    /// the port kills them.
    pub(super) fn temp_action_quant(&mut self) {
        let dt = self.clock.delta;
        let ents = &self.ents;
        let mut ended = Vec::new();
        self.heroes.temp_actions.retain(|id, a| {
            let sum = dt as f64 + a.elapsed as f64;
            a.elapsed = st(sum);
            let keep = ents.get(id).is_some_and(|b| b.alive) && sum < a.life as f64;
            if !keep {
                ended.push((*id, a.action.clone()));
            }
            keep
        });
        for (id, action) in ended {
            // 0x5658b0: at the end of its life the holder takes the action
            // out of the ActionManager (0x70c900) and deletes the fx [O].
            if self.ents.get(&id).is_some_and(|e| e.def.action_manager) {
                self.set_action_on(id, &action, false);
            }
            let remove = self.defs.actions.actions.get(&action.to_ascii_lowercase()).is_some_and(|a| a.effects.iter().any(|e| matches!(e, m2_game::combat::Effect::Summon { remove_pets: true, .. })));
            if !remove || !self.ents.get(&id).is_some_and(|e| e.def.action_manager) {
                continue;
            }
            let pets = self.ents.get_mut(&id).map(|e| std::mem::take(&mut e.fighter.pets)).unwrap_or_default();
            for p in pets {
                if self.ents.get(&p).is_some_and(|e| e.alive) {
                    self.kill(p, None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use m2_game::economy::trading::Version;

    /// 0x40afa0: expansion versions above the mounted edition are hidden.
    #[test]
    fn install_version_filter() {
        let Some(full) = m2_game::install::vfs() else { return };
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".into());
        let base = m2_vfs::Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Base).unwrap();
        let w = super::World::load(std::sync::Arc::new(base), "map/single_missions/single_01", 0.0, 1).unwrap();
        assert!(w.version_ok(Version::Original) && w.version_ok(Version::Paypack1));
        assert!(!w.version_ok(Version::Expansion1) && !w.version_ok(Version::Expansion3));
        let w = super::World::load(std::sync::Arc::new(full), "map/single_missions/single_01", 0.0, 1).unwrap();
        assert!(w.version_ok(Version::Expansion3));
    }
}
