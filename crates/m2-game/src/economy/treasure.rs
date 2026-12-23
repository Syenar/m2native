//! `Game::TreasureKeeper` (vtable 0x88ccc8): the purse type behind every
//! amount of gold in the game (kingdom treasury, unit cash cards, building
//! cash machines, prices and costs).
//!
//! A keeper holds one f32 amount per treasure kind and a "present" flag per
//! kind. The kinds are `money` and `wood` (name table 0x88cc48); only money is
//! used by the shipped data. Layout: +4 money f32, +8 kind id 0, +0xc wood f32,
//! +0x10 kind id 1, +0x14/+0x15 present flags, +0x18 save-game id.
//!
//! Virtual slots: [1] Load 0x4b1f60, [2] Save 0x4b1700, [3] Set 0x4b1130,
//! [4] Add 0x4b1150. `Game::Kingdom` (vtable 0x8ae834) overrides Set/Add to
//! keep a running total and send event 0x6ad07f; that is modelled by
//! implementing [`Keeper`] for the kingdom type.

use m2_sdl::{Item, Node, Value};

/// Number of treasure kinds (loops run `i < 2`).
pub const KINDS: usize = 2;

/// A treasure kind (index into the name table at 0x88cc48).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// "money" (0x883558).
    Money = 0,
    /// "wood" (0x88cc38); never used by the shipped data.
    Wood = 1,
}

impl Kind {
    /// Both kinds in index order.
    pub const ALL: [Kind; KINDS] = [Kind::Money, Kind::Wood];

    /// The kind's name as written in data files (table 0x88cc48).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Money => "money",
            Kind::Wood => "wood",
        }
    }

    /// Name to kind (0x4b1e20, a `std::map<string,int>`: exact, case-sensitive).
    pub fn from_name(s: &str) -> Option<Kind> {
        match s {
            "money" => Some(Kind::Money),
            "wood" => Some(Kind::Wood),
            _ => None,
        }
    }

    /// Index 0 or 1.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// `TreasureKeeper::ENegativeValue` ("Negative value of treasures set", 0x4b1070).
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("negative value of treasures set ({0})")]
pub struct NegativeValue(pub f32);

/// `TreasureKeeper::ENotEnoughTreasures` ("TreasureKeeper: Can't pay (not enough treasures)", 0x4b1280).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("TreasureKeeper: can't pay (not enough treasures)")]
pub struct NotEnoughTreasures;

/// Either error a payment can raise.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum PayError {
    #[error(transparent)]
    NotEnough(#[from] NotEnoughTreasures),
    #[error(transparent)]
    Negative(#[from] NegativeValue),
}

/// The value part of a `Game::TreasureKeeper` (no vtable, no save id).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct Treasure {
    /// Amount per kind (+4, +0xc), f32 as the game stores it.
    pub value: [f32; KINDS],
    /// "Present" flag per kind (+0x14, +0x15).
    pub present: [bool; KINDS],
}

impl Treasure {
    /// Default constructor 0x4b1430: amounts 0, no kind present.
    pub const fn empty() -> Self {
        Treasure { value: [0.0; KINDS], present: [false; KINDS] }
    }

    /// The shared "zero" keeper 0x4b1d50: both kinds present, amounts 0.
    pub const fn zero() -> Self {
        Treasure { value: [0.0; KINDS], present: [true; KINDS] }
    }

    /// The shared "max" keeper 0x4b1cf0: both kinds present, amounts `f32::MAX`.
    pub const fn max() -> Self {
        Treasure { value: [f32::MAX; KINDS], present: [true; KINDS] }
    }

    /// `Game::Cost` constructor 0x4b1980: both kinds present, amounts 0.
    pub const fn cost() -> Self {
        Self::zero()
    }

    /// Money-only constructor 0x4b1db0: a copy of [`Treasure::zero`] with money set
    /// (wood stays present with 0). A negative amount is stored as given (the
    /// game would throw `ENegativeValue` after storing).
    pub fn money(v: f32) -> Self {
        let mut t = Self::zero();
        t.value[0] = v;
        t
    }

    /// Amount of a kind (0x4b1120).
    pub fn get(&self, k: Kind) -> f32 {
        self.value[k.index()]
    }

    /// Present flag of a kind (0x4b0ff0).
    pub fn has(&self, k: Kind) -> bool {
        self.present[k.index()]
    }

    /// Set the present flag of a kind (0x4b0fe0).
    pub fn set_present(&mut self, k: Kind, on: bool) {
        self.present[k.index()] = on;
    }

    /// Plain setter 0x4b1070: the value is stored first, then a negative value
    /// raises `ENegativeValue` (NaN passes).
    pub fn set_raw(&mut self, k: Kind, v: f32) -> Result<(), NegativeValue> {
        self.value[k.index()] = v;
        if v < 0.0 {
            return Err(NegativeValue(v));
        }
        Ok(())
    }

    /// Plain add 0x4b1150: `set(f32(value + d))`.
    pub fn add_raw(&mut self, k: Kind, d: f32) -> Result<(), NegativeValue> {
        let v = (self.value[k.index()] as f64 + d as f64) as f32;
        self.set_raw(k, v)
    }

    /// `CanPay(cost)` 0x4b1220: every kind present in `cost` with an amount
    /// above 0 must be present here with at least that amount. NaN amounts pass.
    pub fn can_pay(&self, cost: &Treasure) -> bool {
        for i in 0..KINDS {
            if !cost.present[i] {
                continue;
            }
            let c = cost.value[i];
            // `0 < c` is false for NaN: the kind is skipped.
            if !(0.0 < c) {
                continue;
            }
            if !self.present[i] {
                return false;
            }
            // Fails only on `c > value` (an unordered compare passes).
            if c > self.value[i] {
                return false;
            }
        }
        true
    }

    /// `operator+` 0x4b1860: a copy of `self` with [`add_all`] of `other`.
    pub fn plus(&self, other: &Treasure) -> Result<Treasure, NegativeValue> {
        let mut t = *self;
        add_all(&mut t, other)?;
        Ok(t)
    }

    /// `operator-` 0x4b18c0: a copy of `self` that pays `other` (throwing variant).
    pub fn minus(&self, other: &Treasure) -> Result<Treasure, PayError> {
        let mut t = *self;
        pay(&mut t, other, None, true)?;
        Ok(t)
    }

    /// `operator*` 0x4b1920 (Scale 0x4b13f0): every kind, present or not, is set
    /// to `f32(value * k)` through the Set slot.
    pub fn scaled(&self, k: f32) -> Result<Treasure, NegativeValue> {
        let mut t = *self;
        for kind in Kind::ALL {
            let v = (t.get(kind) as f64 * k as f64) as f32;
            Keeper::set(&mut t, kind, v)?;
        }
        Ok(t)
    }

    /// Round every amount to a multiple of `step` (0x4b1c20):
    /// `inv = f32(1/step)`, `x = value*inv` (unrounded), `n = trunc(x + 0.5)`
    /// for `x > 0` else `trunc(x - 0.5)`, result `f32(n * step)`.
    pub fn rounded_to(&self, step: f32) -> Result<Treasure, NegativeValue> {
        let mut t = *self;
        let inv = (1.0f64 / step as f64) as f32;
        for kind in Kind::ALL {
            let x = t.get(kind) as f64 * inv as f64;
            let n = if 0.0 < x { m2_sim::num::trunc0(x + 0.5) } else { m2_sim::num::trunc0(x - 0.5) };
            // fild of the 32-bit result.
            let n = n as i32;
            t.set_raw(kind, (n as f64 * step as f64) as f32)?;
        }
        Ok(t)
    }
}

/// The virtual Set/Add pair of a TreasureKeeper (slots 3 and 4). The base
/// implementation is the plain store; `Game::Kingdom` overrides both.
pub trait Keeper {
    /// The keeper's amounts and flags.
    fn treasure(&self) -> &Treasure;
    /// Mutable access for the base implementations.
    fn treasure_mut(&mut self) -> &mut Treasure;
    /// Slot 3 (base 0x4b1130).
    fn set(&mut self, k: Kind, v: f32) -> Result<(), NegativeValue> {
        self.treasure_mut().set_raw(k, v)
    }
    /// Slot 4 (base 0x4b1150).
    fn add(&mut self, k: Kind, d: f32) -> Result<(), NegativeValue> {
        self.treasure_mut().add_raw(k, d)
    }
}

impl Keeper for Treasure {
    fn treasure(&self) -> &Treasure {
        self
    }
    fn treasure_mut(&mut self) -> &mut Treasure {
        self
    }
}

/// `Pay(cost, receiver, throw)` 0x4b1280. If [`Treasure::can_pay`] passes, then
/// for every kind present in `cost` (whatever its amount, even 0 or negative):
/// `payer.Add(k, -cost)` and, with a receiver, `receiver.Add(k, +cost)`;
/// returns true. Otherwise returns false, or `ENotEnoughTreasures` when `throw`.
pub fn pay(
    payer: &mut dyn Keeper,
    cost: &Treasure,
    mut receiver: Option<&mut dyn Keeper>,
    throw: bool,
) -> Result<bool, PayError> {
    if !payer.treasure().can_pay(cost) {
        if throw {
            return Err(NotEnoughTreasures.into());
        }
        return Ok(false);
    }
    for k in Kind::ALL {
        if !cost.present[k.index()] {
            continue;
        }
        let c = cost.value[k.index()];
        payer.add(k, -c)?;
        if let Some(r) = receiver.as_deref_mut() {
            r.add(k, c)?;
        }
    }
    Ok(true)
}

/// `AddAll(other)` 0x4b1380: for every kind present in both, `dst.Add(k, other)`.
pub fn add_all(dst: &mut dyn Keeper, other: &Treasure) -> Result<(), NegativeValue> {
    for k in Kind::ALL {
        if dst.treasure().has(k) && other.has(k) {
            dst.add(k, other.get(k))?;
        }
    }
    Ok(())
}

/// Which kinds [`take`] moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeKind {
    /// One kind (the receiver's present flag is not checked).
    One(Kind),
    /// Kind index 2: every kind present in the receiver, each with amount -1 (all).
    All,
}

/// `Take(from, kind, amount)` 0x4b1170 (called on the receiver `dst`): if `from`
/// has the kind, moves `amount < 0 ? from.value : min(amount, from.value)`
/// (`from.value` when it is below `amount`): `dst.Add(k, x)` then
/// `from.Add(k, -x)`.
pub fn take(dst: &mut dyn Keeper, from: &mut dyn Keeper, kind: TakeKind, amount: f32) -> Result<(), NegativeValue> {
    match kind {
        TakeKind::All => {
            for k in Kind::ALL {
                if dst.treasure().has(k) {
                    take(dst, from, TakeKind::One(k), -1.0)?;
                }
            }
            Ok(())
        }
        TakeKind::One(k) => {
            if !from.treasure().has(k) {
                return Ok(());
            }
            let have = from.treasure().get(k);
            let x = if amount < 0.0 {
                have
            } else if have < amount {
                have
            } else {
                amount
            };
            dst.add(k, x)?;
            from.add(k, -x)?;
            Ok(())
        }
    }
}

/// Read a TreasureKeeper body the way `TreasureKeeper::Load` (0x4b1f60) does.
/// Two forms are accepted:
/// * `{values N {"money" 50} ...}` (the first child is a node): N entries are
///   read, then an optional `{id N}`;
/// * a flat run of `name value` pairs (`{treasurekeeper "money" 50}`), where a
///   pair named `id` is the save-game id.
///
/// Load sets amounts only; present flags come from `allowed` (TreasureKeeperExtender)
/// or from a Cost DDA block. Unknown kind names are skipped here (the game
/// indexes with the map's end node; no shipped file has one).
pub fn load_values(dst: &mut Treasure, n: &Node) -> Result<(), NegativeValue> {
    let first_is_node = n.items.first().map(|i| matches!(i, Item::Node(_))).unwrap_or(false);
    if first_is_node {
        let Some(Item::Node(vals)) = n.items.first() else { return Ok(()) };
        // The head is read but not checked ("values").
        let count = vals.value(0).and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
        for e in vals.children().take(count) {
            // Each entry is `{name value}`: the head is the name.
            let v = e.value(0).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            if let Some(k) = Kind::from_name(&e.name) {
                dst.set_raw(k, v)?;
            }
        }
        return Ok(());
    }
    let vals: Vec<&Value> = n.values().collect();
    let mut i = 0;
    while i + 1 < vals.len() {
        let key = vals[i].as_str().map(str::to_string).unwrap_or_else(|| match vals[i] {
            Value::Int(v) => v.to_string(),
            Value::Float(f) => f.to_string(),
            _ => String::new(),
        });
        if key != "id" {
            let v = vals[i + 1].as_f64().unwrap_or(0.0) as f32;
            if let Some(k) = Kind::from_name(&key) {
                dst.set_raw(k, v)?;
            }
        }
        i += 2;
    }
    Ok(())
}

/// Read a DDA `Cost` sublevel (0x4b19a0 with name "Cost", 0x4b1cd0):
/// `{Cost {money} {"count money" 550}}`. For each kind a bool node named after
/// the kind sets the present flag (absent node: flag unchanged); when the flag
/// is on, `"count <kind>"` (f32, absent: amount unchanged) is applied through Set.
pub fn load_dda_cost(dst: &mut Treasure, cost: &Node) -> Result<(), NegativeValue> {
    for k in Kind::ALL {
        if let Some(flag) = super::sdl::child(cost, k.name()) {
            dst.present[k.index()] = super::sdl::i64_at(flag, 0).map(|v| v != 0).unwrap_or(true);
        }
        if dst.present[k.index()] {
            let key = format!("count {}", k.name());
            let v = super::sdl::f32_of(cost, &key).unwrap_or(dst.value[k.index()]);
            dst.set_raw(k, v)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_stores_then_errors() {
        let mut t = Treasure::zero();
        assert_eq!(t.set_raw(Kind::Money, -3.0), Err(NegativeValue(-3.0)));
        assert_eq!(t.get(Kind::Money), -3.0);
        assert!(t.set_raw(Kind::Money, f32::NAN).is_ok());
    }

    #[test]
    fn can_pay_rules() {
        let purse = Treasure { value: [100.0, 0.0], present: [true, false] };
        assert!(purse.can_pay(&Treasure::money(100.0)));
        assert!(!purse.can_pay(&Treasure::money(100.5)));
        // Wood present in the cost with 0: skipped.
        assert!(purse.can_pay(&Treasure { value: [10.0, 0.0], present: [true, true] }));
        // Wood present with 1 but the purse has no wood flag.
        assert!(!purse.can_pay(&Treasure { value: [10.0, 1.0], present: [true, true] }));
        // NaN cost passes.
        assert!(purse.can_pay(&Treasure { value: [f32::NAN, 0.0], present: [true, false] }));
    }

    #[test]
    fn pay_moves_gold() {
        let mut a = Treasure::money(250.0);
        let mut b = Treasure::money(10.0);
        assert_eq!(pay(&mut a, &Treasure::money(75.5), Some(&mut b), true), Ok(true));
        assert_eq!(a.get(Kind::Money), 174.5);
        assert_eq!(b.get(Kind::Money), 85.5);
        assert_eq!(pay(&mut a, &Treasure::money(1000.0), None, false), Ok(false));
        assert_eq!(pay(&mut a, &Treasure::money(1000.0), None, true), Err(PayError::NotEnough(NotEnoughTreasures)));
    }

    #[test]
    fn take_rules() {
        let mut dst = Treasure::money(0.0);
        let mut src = Treasure::money(30.0);
        take(&mut dst, &mut src, TakeKind::One(Kind::Money), 50.0).unwrap();
        assert_eq!((dst.get(Kind::Money), src.get(Kind::Money)), (30.0, 0.0));
        let mut src = Treasure::money(30.0);
        take(&mut dst, &mut src, TakeKind::One(Kind::Money), 12.0).unwrap();
        assert_eq!((dst.get(Kind::Money), src.get(Kind::Money)), (42.0, 18.0));
        take(&mut dst, &mut src, TakeKind::All, 0.0).unwrap();
        assert_eq!((dst.get(Kind::Money), src.get(Kind::Money)), (60.0, 0.0));
    }

    #[test]
    fn rounding_to_ten() {
        let t = Treasure::money(1125.0).rounded_to(10.0).unwrap();
        // 1125 * f32(0.1) = 112.5000016..., +0.5 -> 113 -> 1130.
        assert_eq!(t.get(Kind::Money), 1130.0);
        let t = Treasure::money(1124.9).rounded_to(10.0).unwrap();
        assert_eq!(t.get(Kind::Money), 1120.0);
        let t = Treasure::money(0.0).rounded_to(10.0).unwrap();
        assert_eq!(t.get(Kind::Money), 0.0);
    }

    #[test]
    fn scaling_rounds_to_f32() {
        let t = Treasure::money(550.0).scaled(1.5).unwrap();
        assert_eq!(t.get(Kind::Money), 825.0);
        assert!(Treasure::money(5.0).scaled(-1.0).is_err());
    }

    #[test]
    fn loaders() {
        let n = &super::super::sdl::parse(br#"{TreasureKeeper {values 1 {"money" 50}}}"#).unwrap()[0];
        let mut t = Treasure::empty();
        load_values(&mut t, n).unwrap();
        assert_eq!(t.get(Kind::Money), 50.0);
        assert!(!t.has(Kind::Money));
        let n = &super::super::sdl::parse(br#"{treasurekeeper "money" 100}"#).unwrap()[0];
        let mut t = Treasure::empty();
        load_values(&mut t, n).unwrap();
        assert_eq!(t.get(Kind::Money), 100.0);
        let n = &super::super::sdl::parse(br#"{Cost {money} {"count money" 550}}"#).unwrap()[0];
        let mut t = Treasure::empty();
        load_dda_cost(&mut t, n).unwrap();
        assert_eq!(t, Treasure { value: [550.0, 0.0], present: [true, false] });
    }
}
