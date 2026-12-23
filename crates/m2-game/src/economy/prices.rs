//! Price formulas of the commodities (the GetCost virtual, slot 6 of the
//! `Game::Trading::Commodity` vtables) and the money side of a purchase
//! (`EntitySeller` order making, 0x582b90 and its template copies).
//!
//! All amounts are `Game::TreasureKeeper` f32 values; every Scale/Add/Set
//! stores to f32, intermediates of one expression stay in x87 registers.

use super::consts::Settings;
use super::treasure::{self, Keeper, Kind, NegativeValue, PayError, Treasure};

/// `CommodityBuilding::GetCost` (0x4ce130): the shops.set Cost, raised once per
/// building of the same entity the buying kingdom already has (count from the
/// kingdom's building registry, 0x538110), then rounded to a multiple of 10.
/// Each raise is `cost += cost * f32(1 / m2BuildingCostChangeCoefficient)`
/// (Scale then AddAll, each step stored to f32); the rounding is
/// [`Treasure::rounded_to`] with step 10 (0x87ff78).
pub fn building_cost(base: &Treasure, existing: u32, coefficient: f32) -> Result<Treasure, NegativeValue> {
    let mut cost = *base;
    let inv = (1.0f64 / coefficient as f64) as f32;
    for _ in 0..existing {
        let part = cost.scaled(inv)?;
        treasure::add_all(&mut cost, &part)?;
    }
    cost.rounded_to(10.0)
}

/// Two-step level scaling used by the unit upgrade cost (0x4cd430, with
/// m2UpgradeCostCoefficient_1/_2) and the resurrection cost (0x5a5380, with
/// m2ResurrectCostCoefficient_1/_2): `t = f32(base * k1)` per kind, then
/// `f32(t * f32((level - 1) * k2 + 1))`. The level is the unit's Level
/// extender value (+0x1c).
pub fn level_scaled(base: &Treasure, k1: f32, k2: f32, level: i32) -> Result<Treasure, NegativeValue> {
    let t = base.scaled(k1)?;
    let f = (((level - 1) as f64) * k2 as f64 + 1.0) as f32;
    t.scaled(f)
}

/// `CommodityUnitUpgrade::GetCost` (0x4cd430): the recruit cost of the target
/// entity (first `units` commodity for it in the mission's shops, 0x449670;
/// zero keeper when none) scaled by [`level_scaled`] with the upgraded unit's
/// level; without a unit (or without a Level extender) the plain recruit cost.
pub fn unit_upgrade_cost(recruit: &Treasure, unit_level: Option<i32>, s: &Settings) -> Result<Treasure, NegativeValue> {
    match unit_level {
        Some(l) => level_scaled(recruit, s.upgrade_cost_k1, s.upgrade_cost_k2, l),
        None => Ok(*recruit),
    }
}

/// `CommodityLord::GetCost` (0x444000; the same expression with the console
/// globals at 0x4d9940): money only, `f32(((level - 1) * k2 + 1) * k1 * m)`
/// with `m` the f32 recruit money of the unit; one rounding at the end. The
/// result is a money-only keeper (0x4b1db0).
pub fn lord_cost(recruit_money: f32, level: i32, k1: f32, k2: f32) -> Treasure {
    let v = (((level - 1) as f64) * k2 as f64 + 1.0) * k1 as f64 * recruit_money as f64;
    Treasure::money(v as f32)
}

/// Tavern party gathering (0x5b4300; UI check 0x5b5180): allowed when
/// `money >= m2PartyGatherCost` (NaN passes the test), then `Add(money, -cost)`
/// on the payer keeper (not a Pay: no receiver).
pub fn gather_party(payer: &mut dyn Keeper, cost: f32) -> Result<bool, NegativeValue> {
    let m = payer.treasure().get(Kind::Money);
    if m < cost {
        return Ok(false);
    }
    payer.add(Kind::Money, -cost)?;
    Ok(true)
}

/// The money part of `EntitySeller` order making (0x582b90, and its copies
/// 0x57d390 / 0x57d620 / 0x57d8b0 for queued orders and 0x4fe980..0x4ff8e0
/// for hero purchases): the payer pays the commodity price with the
/// throwing Pay (0x4b13d0, `ENotEnoughTreasures` when short); then, when the
/// order has a buying entity (the fifth argument: a hero), the seller
/// building's cash-machine account 0 (Building +0x7c, vtable +0x18)
/// receives the same price through AddAll (0x4b1380). The kingdom's own
/// orders (hero hires, research) pass no buyer and credit nothing
/// (`cmp [esp+0x68], 0` at 0x582c65, asm
/// ev_83ddaa40ab4cc014e51e8ad8df9a0eac4ceed489baa931fab74a51ad6b0447db; the
/// decompiler shows it as a test of the type). The order itself
/// (production queue, callback) is in `crate::buildings::hire`.
pub fn pay_order(
    payer: &mut dyn Keeper,
    price: &Treasure,
    buyer: bool,
    seller_account: Option<&mut dyn Keeper>,
) -> Result<(), PayError> {
    treasure::pay(payer, price, None, true)?;
    if buyer {
        if let Some(acc) = seller_account {
            treasure::add_all(acc, price)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(v: f32) -> Treasure {
        Treasure::money(v)
    }

    #[test]
    fn building_cost_scaling() {
        // Shipped coefficient 2.0: x1.5 per owned building, then round to 10.
        let b = money(150.0);
        assert_eq!(building_cost(&b, 0, 2.0).unwrap().get(Kind::Money), 150.0);
        // 225 -> 22.5000003 -> 23 -> 230.
        assert_eq!(building_cost(&b, 1, 2.0).unwrap().get(Kind::Money), 230.0);
        // 337.5 -> 33.75 -> 34 -> 340.
        assert_eq!(building_cost(&b, 2, 2.0).unwrap().get(Kind::Money), 340.0);
        // Default coefficient 1.0: doubling.
        assert_eq!(building_cost(&money(550.0), 2, 1.0).unwrap().get(Kind::Money), 2200.0);
        // The rounding sees the unrounded chain, not the rounded previous price.
        assert_eq!(building_cost(&money(250.0), 3, 2.0).unwrap().get(Kind::Money), 840.0);
    }

    #[test]
    fn level_scaling() {
        // Shipped upgrade coefficients 1 and 0.2: level 6 -> x2.
        let c = level_scaled(&money(1000.0), 1.0, 0.2, 6).unwrap();
        assert_eq!(c.get(Kind::Money), 2000.0);
        // Defaults 0.5 / 0.5, level 3: 500 * 2.
        assert_eq!(level_scaled(&money(1000.0), 0.5, 0.5, 3).unwrap().get(Kind::Money), 1000.0);
        // f32(0.2) rounding: level 2 factor f32(1.2) = 1.20000005.
        let c = level_scaled(&money(1250.0), 1.0, 0.2, 2).unwrap();
        assert_eq!(c.get(Kind::Money), (1250.0f64 * (1.2f64 as f32) as f64) as f32);
        let s = Settings::shipped();
        assert_eq!(unit_upgrade_cost(&money(700.0), None, &s).unwrap().get(Kind::Money), 700.0);
    }

    #[test]
    fn lord_and_party() {
        // Shipped lord coefficients 1 / 0.5: level 5 -> x3.
        assert_eq!(lord_cost(800.0, 5, 1.0, 0.5).get(Kind::Money), 2400.0);
        let mut k = money(600.0);
        assert_eq!(gather_party(&mut k, 500.0), Ok(true));
        assert_eq!(k.get(Kind::Money), 100.0);
        assert_eq!(gather_party(&mut k, 500.0), Ok(false));
    }

    #[test]
    fn order_payment() {
        let mut kingdom = money(1000.0);
        let mut guild = Treasure::zero();
        // A hero buying a potion: the shop is credited.
        pay_order(&mut kingdom, &money(300.0), true, Some(&mut guild)).unwrap();
        assert_eq!((kingdom.get(Kind::Money), guild.get(Kind::Money)), (700.0, 300.0));
        // The kingdom hiring a hero (no buyer): nothing is credited.
        pay_order(&mut kingdom, &money(300.0), false, Some(&mut guild)).unwrap();
        assert_eq!((kingdom.get(Kind::Money), guild.get(Kind::Money)), (400.0, 300.0));
        assert!(pay_order(&mut kingdom, &money(5000.0), false, None).is_err());
        assert_eq!(kingdom.get(Kind::Money), 400.0);
    }
}
