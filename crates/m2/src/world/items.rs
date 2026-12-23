//! Items in the world: what heroes buy in shops, potions they drink,
//! research gates, and what a finished building upgrade gives. Rules in
//! `m2_game::items` and `m2_game::targets::purchase`; see docs/gameplay.md
//! §7.5.

use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::items::{armour_value, cache_of, equip, potion_health, weapon_value, BottleKind, Item};
use m2_game::targets::purchase::{actual_shares, pick_upgrade, Wealth, NONE};
use m2_sim::combat::Health;

use super::{Id, World};

/// Purchase type indices (`TYPE_NAMES`, 0x9b0d40).
const T_ARMOUR: usize = 1;
const T_WEAPON: usize = 2;
pub(super) const T_POTION_MANA: usize = 9;
pub(super) const T_POTION_HEALTH: usize = 10;

impl World {
    /// Has kingdom `k` researched `name`?
    pub fn invented(&self, k: usize, name: &str) -> bool {
        self.inventions.get(&k).is_some_and(|s| s.iter().any(|i| i.eq_ignore_ascii_case(name)))
    }

    /// Mark `name` researched for kingdom `k` (finished research,
    /// `world::magic`, calls it).
    pub fn invent(&mut self, k: usize, name: &str) {
        self.inventions.entry(k).or_default().insert(name.to_ascii_lowercase());
    }

    /// Recompute an entity's item cache block after its items changed and
    /// fold the perks back on top.
    fn items_changed(&mut self, id: Id) {
        let decour = self.defs.decour.clone();
        let perks = self.defs.perks.clone();
        if let Some(e) = self.ents.get_mut(&id) {
            e.fighter.item_cache = cache_of(&e.fighter.items, &decour);
            e.fighter.refresh_cache(&perks);
        }
    }

    /// Put an item in an entity's inventory: a weapon or armour replaces the
    /// worn one (BuyWeaponOrderCallback 0x580e30 / BuyArmourOrderCallback
    /// 0x585290), a bottle is added. A new weapon also drops every
    /// non-static enchant; the world carries no enchants yet.
    pub fn give_item(&mut self, id: Id, item: Item) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        equip(&mut e.fighter.items, item);
        self.items_changed(id);
    }

    /// The purse's purchase wish list (0x4fb8d0 actual shares, then the
    /// Purchaser's needs order).
    fn needs(&self, id: Id) -> Vec<usize> {
        let Some(e) = self.ents.get(&id) else { return Vec::new() };
        let Some(p) = e.def.purchaser.as_ref() else { return Vec::new() };
        let d = &self.defs.decour;
        let bottles = e
            .fighter
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Bottle { kind, cost, .. } => Some((if *kind == BottleKind::HealthPotion { T_POTION_HEALTH } else { T_POTION_MANA }, *cost)),
                _ => None,
            })
            .collect();
        let wealth = Wealth {
            gold: e.gold,
            bottles,
            armour: armour_value(&e.fighter.items, d),
            weapon: weapon_value(&e.fighter.items, d),
            action_cost: m2_game::economy::consts::Settings::shipped().purchase_action_cost,
        };
        let (actual, counts) = actual_shares(&wealth);
        p.needs(&actual, &counts).into_iter().map(|n| n.1).filter(|&t| t != 0 && t != NONE).collect()
    }

    /// What hero `id` would buy at `shop` and its price (0x4fbf00): the
    /// needs in order, the first one the shop can serve. Armour of the
    /// hero's own class and weapons of its usable groups (0x7129d0) count
    /// only when dearer than the worn one and within the purse, the dearest
    /// winning (0x4fad90); a potion is the first affordable bottle of that
    /// kind. Shop offers need their prerequisites (0x58a000). Other needs
    /// (actions, artefacts, enchants, elixirs) are not modelled.
    pub fn purchase_offer(&self, id: Id, shop: Id) -> Option<(Item, f32)> {
        let e = self.ents.get(&id)?;
        let s = self.ents.get(&shop).filter(|s| s.alive && !s.in_build)?;
        let k = s.kingdom?;
        let gold = e.gold;
        if gold <= 0.0 {
            return None;
        }
        let list = self.shops.by_entity(&s.def.name)?;
        let d = &self.defs.decour;
        for t in self.needs(id) {
            match t {
                T_ARMOUR => {
                    let offers: Vec<(Item, f32)> = list
                        .list(CommodityType::Armour)
                        .iter()
                        .filter_map(|c| match &c.kind {
                            CommodityKind::Armour { armour, prerequisites } if self.prerequisites_met(k, prerequisites) => {
                                let (class, grade) = armour.rsplit_once('/')?;
                                let grade: i32 = grade.trim().parse().ok()?;
                                if !class.eq_ignore_ascii_case(&e.def.name) {
                                    return None;
                                }
                                let a = d.armour(class, grade)?;
                                Some((Item::Armour { class: class.to_owned(), grade }, a.cost))
                            }
                            _ => None,
                        })
                        .collect();
                    let prices: Vec<f32> = offers.iter().map(|o| o.1).collect();
                    if let Some(i) = pick_upgrade(&prices, armour_value(&e.fighter.items, d), gold) {
                        return Some(offers[i].clone());
                    }
                }
                T_WEAPON => {
                    let offers: Vec<(Item, f32)> = list
                        .list(CommodityType::Weapon)
                        .iter()
                        .filter_map(|c| match &c.kind {
                            CommodityKind::Weapon { weapon, prerequisites } if self.prerequisites_met(k, prerequisites) => {
                                let name = weapon.rsplit('/').next()?;
                                if !d.can_use(&e.def.name, name) {
                                    return None;
                                }
                                let w = d.weapon(name)?;
                                Some((Item::Weapon(w.name.clone()), w.cost))
                            }
                            _ => None,
                        })
                        .collect();
                    let prices: Vec<f32> = offers.iter().map(|o| o.1).collect();
                    if let Some(i) = pick_upgrade(&prices, weapon_value(&e.fighter.items, d), gold) {
                        return Some(offers[i].clone());
                    }
                }
                T_POTION_MANA | T_POTION_HEALTH => {
                    let want = if t == T_POTION_HEALTH { BottleKind::HealthPotion } else { BottleKind::ManaPotion };
                    let hit = list.list(CommodityType::Potions).iter().find_map(|c| match &c.kind {
                        CommodityKind::Potion { bottle, prerequisites } if self.prerequisites_met(k, prerequisites) && c.money() <= gold => {
                            let b = self.defs.bottles.get(bottle).filter(|b| b.kind == want)?;
                            Some((Item::Bottle { kind: b.kind, name: b.name.clone(), effect: b.effect, cost: b.cost }, c.money()))
                        }
                        _ => None,
                    });
                    if hit.is_some() {
                        return hit;
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Hero `id` buys at `shop`: pays from its purse, the shop building's
    /// cash machine (account 0) takes the price (7.2.3), the item goes into
    /// the inventory. Returns what was bought.
    pub fn buy(&mut self, id: Id, shop: Id) -> Option<Item> {
        let (item, price) = self.purchase_offer(id, shop)?;
        let e = self.ents.get_mut(&id)?;
        if e.gold < price {
            return None;
        }
        e.gold -= price;
        if let Some(s) = self.ents.get_mut(&shop) {
            s.gold += price;
        }
        self.give_item(id, item.clone());
        Some(item)
    }

    /// Does the entity carry a HealthPotion?
    pub fn has_health_potion(&self, id: Id) -> bool {
        self.ents.get(&id).is_some_and(|e| e.fighter.items.iter().any(|i| matches!(i, Item::Bottle { kind: BottleKind::HealthPotion, .. })))
    }

    /// Drink the first HealthPotion (0x6506e0): it leaves the inventory and
    /// health becomes `((cur / max) * 100 + effect) * max * 0.01` (clamped
    /// by Health::SetValue).
    pub fn drink_health_potion(&mut self, id: Id) -> bool {
        let Some(e) = self.ents.get_mut(&id) else { return false };
        let Some(i) = e.fighter.items.iter().position(|i| matches!(i, Item::Bottle { kind: BottleKind::HealthPotion, .. })) else { return false };
        let Item::Bottle { effect, .. } = e.fighter.items.remove(i) else { return false };
        let v = potion_health(e.hp, e.max_hp, effect);
        let mut h = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
        h.set_value(v, false);
        e.hp = h.value;
        self.items_changed(id);
        true
    }

    /// Drink the first ManaPotion: it leaves the inventory and mana becomes
    /// `((cur / max) * 100 + effect) * max * 0.01`, clamped to the bounds
    /// ([I] the HealthPotion rule 0x6506e0 applied to the Mana extender;
    /// the ManaPotion use was not traced).
    pub fn drink_mana_potion(&mut self, id: Id) -> bool {
        let Some(e) = self.ents.get_mut(&id) else { return false };
        if !e.fighter.has_mana || e.fighter.max_mana <= 0.0 {
            return false;
        }
        let Some(i) = e.fighter.items.iter().position(|i| matches!(i, Item::Bottle { kind: BottleKind::ManaPotion, .. })) else { return false };
        let Item::Bottle { effect, .. } = e.fighter.items.remove(i) else { return false };
        e.fighter.mana = potion_health(e.fighter.mana, e.fighter.max_mana, effect).clamp(0.0, e.fighter.max_mana);
        self.items_changed(id);
        true
    }

    /// A building's upgrade level is built (0x53b720 -> 0x53b2e0 with the
    /// slot of level `current - 1`): its `money` goes to the
    /// TreasuresGenerator's daily money (0x724880), its `add_action` names
    /// join the ActionManager (0x70d110) and its `remove_action` names
    /// leave it (0x70c900).
    pub(super) fn upgrade_built(&mut self, id: Id) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        let Some(cur) = e.upgrade.filter(|&c| c >= 1) else { return };
        let Some(slot) = e.def.upgrades.as_ref().and_then(|u| u.slots.get(cur as usize - 1)).cloned() else { return };
        if let Some(g) = e.generator.as_mut() {
            g.per_day[0] = m2_sim::num::st(g.per_day[0] as f64 + slot.money as f64);
        }
        let def = e.def.clone();
        for (i, a) in def.actions.iter().enumerate() {
            if let Some(on) = e.fighter.active.get_mut(i) {
                if slot.add_action.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) {
                    *on = true;
                }
                if slot.remove_action.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) {
                    *on = false;
                }
            }
        }
    }
}
