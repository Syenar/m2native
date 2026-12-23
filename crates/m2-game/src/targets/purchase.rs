//! What a hero wants to buy: `Game::AI::Purchaser` (vt 0x892350, ctor
//! 0x4fae70, loader 0x4fa780 block `TypeNecessity`), held by HeroBehaviour
//! at +0x90 (vt14 GetPurchaser).
//!
//! The hero keeps a *desired* share of wealth per purchase type (from its
//! `TypeNecessity` levels) and computes its *actual* share (gold, bottles,
//! armour, weapon, actions). The needs list is the types sorted by level,
//! then by how far the actual share lags the desired one. The shop choice
//! (0x4fbf00) walks the needs in that order and buys the first thing it
//! can. No RNG anywhere.

use m2_sim::num::st;

use super::sort::insertion_sort;

/// Number of purchase types (`money` .. `elixir_regeneration`), table of
/// names at 0x9b0d40. Arrays hold one more slot (index 20 = "none").
pub const TYPES: usize = 20;

/// Type names in index order (0x9b0d40).
pub const TYPE_NAMES: [&str; TYPES] = [
    "money",
    "armour",
    "weapon",
    "action",
    "artefact",
    "enchant_help",
    "enchant_buff",
    "enchant_attack",
    "enchant_static",
    "potion_mana",
    "potion_health",
    "elixir_wisdom",
    "elixir_strength",
    "elixir_accuracy",
    "elixir_melee_prot",
    "elixir_range_prot",
    "elixir_magic_prot",
    "elixir_speed",
    "elixir_antipoison",
    "elixir_regeneration",
];

/// Necessity level names (0x9b0d94), index = level code.
pub const LEVEL_NAMES: [&str; 5] = ["max", "high", "medium", "lower", "min"];

/// Weight per level (f32 table 0x9b6930).
pub const LEVEL_WEIGHTS: [f32; 5] = [1.0, 0.75, 0.5, 0.25, 0.0];

/// The "none" type used for excluded needs.
pub const NONE: usize = 20;

pub fn type_index(name: &str) -> Option<usize> {
    TYPE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name))
}

pub fn level_index(name: &str) -> Option<usize> {
    LEVEL_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name))
}

/// Normalise a 21-slot share vector the engine's way (0x4fb8d0 tail): sum
/// slots 0..20 in index order in the register; when the sum is > 0,
/// `inv = 1 / sum` (unrounded) and every one of the 21 slots becomes
/// `st(inv * v)`.
pub fn normalise(v: &mut [f32; TYPES + 1]) {
    let mut sum = 0.0f64;
    for x in v.iter().take(TYPES) {
        sum += *x as f64;
    }
    if sum > 0.0 {
        let inv = 1.0 / sum;
        for x in v.iter_mut() {
            *x = st(inv * *x as f64);
        }
    }
}

/// `Game::AI::Purchaser`: +4+4t level, +0x58+4t limit, +0xac+4t desired
/// share (normalised), +0x100+4t owned count (refreshed by 0x4fb020).
#[derive(Debug, Clone, PartialEq)]
pub struct Purchaser {
    /// Level code per type (ctor: 4 = `min` for every slot).
    pub level: [u8; TYPES + 1],
    /// Count limit per type: -1 unlimited (row without a number), else the
    /// number given; ctor 0, which excludes every type the def leaves out.
    pub limit: [i32; TYPES + 1],
    /// Desired share per type.
    pub desired: [f32; TYPES + 1],
}

impl Default for Purchaser {
    fn default() -> Self {
        let mut p = Purchaser { level: [4; TYPES + 1], limit: [0; TYPES + 1], desired: [0.0; TYPES + 1] };
        p.update_desired();
        p
    }
}

impl Purchaser {
    /// Apply `TypeNecessity` rows `type level [count]` (0x4fa780) and
    /// recompute the desired shares. Unknown names are skipped.
    pub fn set_rows(&mut self, rows: &[(String, String, Option<i64>)]) {
        for (t, l, n) in rows {
            let (Some(t), Some(l)) = (type_index(t), level_index(l)) else { continue };
            self.level[t] = l as u8;
            self.limit[t] = n.map(|v| v as i32).unwrap_or(-1);
        }
        self.update_desired();
    }

    /// `desired[t] = W[level[t]]` for t < 20, then [`normalise`].
    pub fn update_desired(&mut self) {
        for t in 0..TYPES {
            self.desired[t] = LEVEL_WEIGHTS[self.level[t] as usize];
        }
        normalise(&mut self.desired);
    }

    /// 0x4fbce0: the needs, sorted. Each entry is `(st(desired - actual),
    /// type)` for t < 20; a type whose limit is reached (limit != -1 and
    /// (limit == 0 or limit <= count)) becomes `(0, NONE)`. Sorted with the
    /// stable insertion sort (0x4ffb70 -> 0x4fe3e0): same level -> larger
    /// deficit first, else the larger desired share first.
    pub fn needs(&self, actual: &[f32; TYPES + 1], counts: &[i32; TYPES + 1]) -> Vec<(f32, usize)> {
        let v: Vec<(f32, usize)> = (0..TYPES)
            .map(|t| {
                let lim = self.limit[t];
                if lim != -1 && (lim == 0 || lim <= counts[t]) {
                    (0.0, NONE)
                } else {
                    (st(self.desired[t] as f64 - actual[t] as f64), t)
                }
            })
            .collect();
        self.sort_needs(v)
    }

    /// The sort of [`Purchaser::needs`] alone, over pairs already built.
    pub fn sort_needs(&self, mut v: Vec<(f32, usize)>) -> Vec<(f32, usize)> {
        let lv = |t: usize| self.level[t];
        let w = |t: usize| self.desired[t];
        insertion_sort(&mut v, |a, b| if lv(a.1) == lv(b.1) { a.0 > b.0 } else { w(a.1) > w(b.1) });
        v
    }
}

/// Inputs of the actual-share vector (0x4fb8d0).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wealth {
    /// Hero purse (0x718260), slot 0 = `st(gold)`.
    pub gold: f32,
    /// Owned bottles (`Game::Bottle` in the inventory, 0x4fb020): (type
    /// from item vt+0x70, value from the item's price via 0x4b1120).
    pub bottles: Vec<(usize, f32)>,
    /// Slot 1, when > 0: armour value (0x4fb2b0).
    pub armour: f32,
    /// Slot 2, when > 0: weapon price (0x4fa9c0).
    pub weapon: f32,
    /// Slot 3: `m2PurchaseManager_ActionCost`.
    pub action_cost: f32,
}

/// 0x4fb8d0: the actual shares and the per-type bottle counts.
pub fn actual_shares(w: &Wealth) -> ([f32; TYPES + 1], [i32; TYPES + 1]) {
    let mut v = [0.0f32; TYPES + 1];
    let mut counts = [0i32; TYPES + 1];
    v[0] = w.gold;
    for &(t, val) in &w.bottles {
        if t <= TYPES {
            v[t] = st(val as f64 + v[t] as f64);
            counts[t] += 1;
        }
    }
    if w.armour > 0.0 {
        v[1] = w.armour;
    }
    if w.weapon > 0.0 {
        v[2] = w.weapon;
    }
    v[3] = w.action_cost;
    normalise(&mut v);
    (v, counts)
}

/// Shop item category per purchase type, as 0x4fbf00 asks the shops
/// (0x58bfe0(category)): armour 10, weapon 7, action 0xb, artefact 0xd,
/// enchants 0xe, potions 6, elixirs 0xc; money and "none" buy nothing.
pub fn shop_category(t: usize) -> Option<u32> {
    match t {
        1 => Some(10),
        2 => Some(7),
        3 => Some(0xb),
        4 => Some(0xd),
        5..=8 => Some(0xe),
        9 | 10 => Some(6),
        11..=19 => Some(0xc),
        _ => None,
    }
}

/// Armour/weapon upgrade pick (0x4fbf00 cases 1/2 + 0x4fad90): among the
/// shop offers, by price, those dearer than what the hero wears now
/// (armour value 0x4fb2b0 / weapon price 0x4fa9c0) and within the purse;
/// the most expensive wins, ties go to the later offer.
pub fn pick_upgrade(prices: &[f32], current: f32, gold: f32) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &price) in prices.iter().enumerate() {
        if !(price > current) || price > gold {
            continue;
        }
        match best {
            Some(b) if prices[b] > price => {}
            _ => best = Some(i),
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[(&str, &str, Option<i64>)]) -> Vec<(String, String, Option<i64>)> {
        r.iter().map(|(a, b, c)| (a.to_string(), b.to_string(), *c)).collect()
    }

    #[test]
    fn desired_shares_normalise() {
        let mut p = Purchaser::default();
        // all min: sum 0, nothing normalised
        assert!(p.desired.iter().all(|&d| d == 0.0));
        p.set_rows(&rows(&[("armour", "high", None), ("weapon", "max", None), ("potion_health", "max", Some(5))]));
        // sum = 0.75 + 1 + 1 = 2.75
        let inv = 1.0 / 2.75f64;
        assert_eq!(p.desired[1], st(inv * 0.75));
        assert_eq!(p.desired[2], st(inv));
        assert_eq!(p.limit[1], -1);
        assert_eq!(p.limit[10], 5);
        assert_eq!(p.limit[9], 0);
    }

    #[test]
    fn needs_order_level_then_deficit() {
        let mut p = Purchaser::default();
        p.set_rows(&rows(&[("armour", "high", None), ("weapon", "high", None), ("potion_health", "max", Some(2))]));
        let w = Wealth { gold: 100.0, bottles: vec![(10, 20.0)], armour: 50.0, weapon: 10.0, action_cost: 2.0 };
        let (a, c) = actual_shares(&w);
        assert_eq!(c[10], 1);
        let n = p.needs(&a, &c);
        // potion_health (max) first, then weapon (bigger deficit than armour).
        assert_eq!(n[0].1, 10);
        assert_eq!(n[1].1, 2);
        assert_eq!(n[2].1, 1);
        // Limit reached: excluded.
        let w2 = Wealth { bottles: vec![(10, 20.0), (10, 20.0)], ..w };
        let (a2, c2) = actual_shares(&w2);
        let n2 = p.needs(&a2, &c2);
        assert!(n2.iter().all(|x| x.1 != 10));
    }

    #[test]
    fn upgrade_pick() {
        let prices = [100.0, 150.0, 150.0, 400.0, 50.0];
        assert_eq!(pick_upgrade(&prices, 60.0, 200.0), Some(2));
        assert_eq!(pick_upgrade(&prices, 150.0, 200.0), None);
    }
}
