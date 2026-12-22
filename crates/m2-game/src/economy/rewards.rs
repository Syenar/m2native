//! Death and rewards: gold handed to units (`Unit::GiveMoney`), what a dying
//! entity loses, the kill prize shared by nearby enemy heroes, chest gold,
//! the gold of an upgraded unit, `EntityPrimeCost` and the resurrection
//! price kept by `Game::GraveManager`.
//!
//! The unit's purses (tax card Unit+0x44, personal card Unit+0x48, each with
//! its treasure keeper at card+0x20) belong to the taxes part; here they are
//! reached through [`UnitCards`], and a building's cash machine through
//! [`CashMachine`].

use std::collections::BTreeMap;

use m2_sdl::Node;
use m2_sim::num::{st, trunc0, Lcg};

use super::sdl;
use super::treasure::{load_values, pay, Keeper, Kind, NegativeValue, PayError, Treasure};

/// `m2Radius_PresentPrize` default (value 0xac4d24, reader 0x4e3080); the
/// shipped `m2gameconst.con` sets 17.
pub const DEFAULT_RADIUS_PRESENT_PRIZE: f32 = 10.0;
/// `m2Economics_PercentTreasuresForDie` default (0xac4d54, reader 0x4e30b0);
/// shipped 20. Percent of its gold a dying unit with a grave keeps.
pub const DEFAULT_PERCENT_TREASURES_FOR_DIE: f32 = 20.0;
/// `m2DefaultUpgradedUnitTreasures` default (0xacb5c4, reader 0x564720); shipped 600.
pub const DEFAULT_UPGRADED_UNIT_TREASURES: f32 = 100.0;
/// `m2ResurrectCostCoefficient_1` / `_2` defaults (0xacc69c / 0xacc6cc, read
/// by 0x5a5380); shipped 1 and 0.5.
pub const DEFAULT_RESURRECT_K1: f32 = 0.5;
pub const DEFAULT_RESURRECT_K2: f32 = 0.5;
/// `m2ChestRandomGold` default (int, 0xa0ee28); shipped 100.
pub const DEFAULT_CHEST_RANDOM_GOLD: u32 = 0;
/// Most dead heroes a kingdom keeps for resurrection (0x5a5950); a hero
/// dying when the list is full is deleted.
pub const MAX_DEAD_HEROES: usize = 32;
/// Health fraction given back by a resurrection (0x5a5e40 → 0x56d260).
pub const RESURRECT_HEALTH: f32 = 0.8;
/// Diplomacy relation a prize recipient must have with the dead (war).
pub const RELATION_WAR: i32 = 1;
/// Death phase event `{entity, phase}` heard by the grave manager (0x5a61e0).
pub const EV_DEATH_PHASE: u32 = 0x6ad130;
pub const PHASE_DEAD: i32 = 7;
pub const PHASE_ALIVE: i32 = 3;

/// Which of a unit's two purses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// `TaxCashCard`, Unit+0x44 (DDA "Tax card").
    Tax,
    /// `PersonalCashCard`, Unit+0x48 (DDA "Personal card").
    Personal,
}

/// A unit's purses as the reward code reaches them: the keeper of the card
/// (card+0x20, virtual Set slot 3 / Add slot 4), `None` without that card.
pub trait UnitCards {
    fn card(&mut self, c: Card) -> Option<&mut dyn Keeper>;
}

/// A building's cash machine (Building+0x7c), virtual slot 6 (+0x18) with an
/// index: `CastleCashMachine` 0x431610 gives the kingdom treasury for any
/// index, `DefaultCashMachine` 0x431220 its own keeper `+0x24 + i*0x1c`.
pub trait CashMachine {
    fn keeper(&mut self, i: usize) -> Option<&mut dyn Keeper>;
}

/// `Unit::GiveMoney` 0x718280 (this = Unit): no card → false; both cards →
/// each gets `f32(amount * 0.5)`, tax card first; one card → it gets the
/// whole amount. Then the "loot_coin" effect at bone "head_fx_point" and true.
pub fn give_money(u: &mut dyn UnitCards, amount: f32) -> Result<bool, NegativeValue> {
    let tax = u.card(Card::Tax).is_some();
    let personal = u.card(Card::Personal).is_some();
    match (tax, personal) {
        (false, false) => return Ok(false),
        (true, true) => {
            let half = st(amount as f64 * 0.5);
            u.card(Card::Tax).expect("present").add(Kind::Money, half)?;
            u.card(Card::Personal).expect("present").add(Kind::Money, half)?;
        }
        (true, false) => u.card(Card::Tax).expect("present").add(Kind::Money, amount)?,
        (false, true) => u.card(Card::Personal).expect("present").add(Kind::Money, amount)?,
    }
    Ok(true)
}

/// 0x4e30b0: percent of its gold the dead keeps. 0 for a `BuildingDeath`
/// (0x4e30f0) and for a `UnitDeath` without grave name (+0x50, .def token
/// `grave_name`); otherwise the setting. Heroes (`grave_hero`) and monsters
/// (`grave_monster`) have graves.
pub fn percent_kept_on_death(building_death: bool, has_grave: bool, setting: f32) -> f32 {
    if building_death || !has_grave {
        0.0
    } else {
        setting
    }
}

/// The part taken from one purse holding `v`: `(100 - pct) * v * f32(0.01)`,
/// unrounded (the caller rounds where it stores).
pub fn taken_part(pct: f32, v: f32) -> f64 {
    (100.0 - pct as f64) * v as f64 * (0.01f32 as f64)
}

/// 0x597000: takes the dead unit's money, tax card then personal card. Each
/// card gets `Add(money, f32(-x))`; the running total is rounded to f32
/// after each card.
pub fn take_unit_treasures(pct: f32, u: &mut dyn UnitCards) -> Result<f32, NegativeValue> {
    let mut total = 0.0f32;
    for c in [Card::Tax, Card::Personal] {
        if let Some(k) = u.card(c) {
            let x = taken_part(pct, k.treasure().get(Kind::Money));
            total = st(total as f64 + x);
            k.add(Kind::Money, st(-x))?;
        }
    }
    Ok(total)
}

/// 0x5970f0: the same over the dead building's cash machine, keepers 0 then
/// 1. For a castle both are the kingdom treasury, so the first take empties
/// it (pct is 0 for buildings) and the second takes what rounding left.
pub fn take_building_treasures(pct: f32, m: &mut dyn CashMachine) -> Result<f32, NegativeValue> {
    let mut total = 0.0f32;
    for i in 0..2 {
        if let Some(k) = m.keeper(i) {
            let x = taken_part(pct, k.treasure().get(Kind::Money));
            total = st(total as f64 + x);
            k.add(Kind::Money, st(-x))?;
        }
    }
    Ok(total)
}

/// What the prize query sees of one entity in the sphere of radius
/// `m2Radius_PresentPrize` around the dead (0x5975e0: eSphereGeneric
/// 0x52b630, `xSpatial::_IntersectMain(sphere, 1, dead)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrizeCandidate {
    pub is_dead_itself: bool,
    /// Class tag "hero".
    pub hero: bool,
    pub has_unit: bool,
    /// Unit extender +0x18 (inside a building).
    pub in_building: bool,
    /// Relation dead → candidate (0x5575d0).
    pub relation: i32,
    /// `UnitDeath` present and alive (+0x18).
    pub alive: bool,
}

/// The recipient filter of 0x5975e0 (relation argument 1).
pub fn is_prize_recipient(c: &PrizeCandidate) -> bool {
    !c.is_dead_itself && c.hero && c.has_unit && !c.in_building && c.relation == RELATION_WAR && c.alive
}

/// The scene query behind 0x5975e0. `sphere` returns the entities whose
/// area bounds meet the sphere around `centre` (the dead's +0x54/+0x58/+0x5c)
/// with radius `m2Radius_PresentPrize` (read through 0x4e3080 and stored as
/// f32 at 0x597605; eSphereGeneric 0x52b630), in the order of the scene's
/// spatial index (`xSpatial::_IntersectMain(sphere, 1, dead)`). It is a test
/// of 3D bounds against the sphere, not of the centre distance; the exact
/// inclusion rule lives in scene.dll and is one of the recorded checks.
pub trait PrizeQuery {
    type Id: Copy;
    fn sphere(&self, centre: [f32; 3], radius: f32) -> Vec<Self::Id>;
    fn candidate(&self, dead: Self::Id, id: Self::Id) -> PrizeCandidate;
}

/// 0x5975e0 (relation argument 1): the prize recipients, in query order.
pub fn prize_recipients<Q: PrizeQuery>(q: &Q, dead: Q::Id, centre: [f32; 3], radius_present_prize: f32) -> Vec<Q::Id> {
    q.sphere(centre, radius_present_prize)
        .into_iter()
        .filter(|&id| is_prize_recipient(&q.candidate(dead, id)))
        .collect()
}

/// 0x597280: nothing when `total <= 0` (NaN goes through); otherwise
/// `share = f32(total / n)` given to each recipient in query order through
/// `GiveMoney`. Returns the share.
pub fn pay_prize<R: UnitCards>(total: f32, recipients: &mut [R]) -> Result<Option<f32>, NegativeValue> {
    if total <= 0.0 || recipients.is_empty() {
        return Ok(None);
    }
    let share = st(total as f64 / recipients.len() as f64);
    for r in recipients.iter_mut() {
        give_money(r, share)?;
    }
    Ok(Some(share))
}

/// Result of the death prize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prize {
    /// The dead is a guard tower (Building + class "tower_guard", 0x572280).
    TowerGuard,
    /// The dead carries an attack flag with entries (OrderFlag, index
    /// 0x429370, entries +0x1c..+0x20); the flag pays instead (0x5984e0).
    PaidByFlag,
    /// No recipient: nothing is taken from the dead.
    NoRecipients,
    /// Taken and shared (`share` is None when the total was not positive).
    Shared { total: f32, share: Option<f32> },
}

/// The dead entity as the prize code sees it.
pub struct Dead<'a> {
    pub tower_guard: bool,
    pub flag_entries: usize,
    /// From [`percent_kept_on_death`].
    pub percent_kept: f32,
    pub cards: Option<&'a mut dyn UnitCards>,
    pub cash: Option<&'a mut dyn CashMachine>,
}

/// 0x43a220, called by the death handler 0x43a370 after the inventory drop.
/// `recipients` are the filtered query results in query order.
pub fn death_prize<R: UnitCards>(dead: &mut Dead, recipients: &mut [R]) -> Result<Prize, NegativeValue> {
    if dead.tower_guard {
        return Ok(Prize::TowerGuard);
    }
    if dead.flag_entries > 0 {
        return Ok(Prize::PaidByFlag);
    }
    if recipients.is_empty() {
        return Ok(Prize::NoRecipients);
    }
    let unit = match dead.cards.as_deref_mut() {
        Some(c) => take_unit_treasures(dead.percent_kept, c)?,
        None => 0.0,
    };
    let building = match dead.cash.as_deref_mut() {
        Some(m) => take_building_treasures(dead.percent_kept, m)?,
        None => 0.0,
    };
    let total = st(building as f64 + unit as f64);
    let share = pay_prize(total, recipients)?;
    Ok(Prize::Shared { total, share })
}

/// 0x5984e0: the attack flag's reward, `Σ trunc(entry.reward)` (each f32 at
/// entry+0x24 through `_ftol2`, entries 0x38 bytes apart) as f32.
pub fn flag_reward_sum(rewards: &[f32]) -> f32 {
    rewards.iter().map(|r| trunc0(*r as f64) as i32).fold(0i32, |a, b| a.wrapping_add(b)) as f32
}

/// 0x5984e0 total: a guard tower gives only the flag sum, anything else
/// `f32(building + f32(unit + flag))`; shared like the death prize (same
/// recipients). The flag's follow-up calls 0x598480(0), (1) are in
/// `crate::targets::flags`.
pub fn flag_prize_total(tower_guard: bool, building: f32, unit: f32, flag: f32) -> f32 {
    if tower_guard {
        flag
    } else {
        st(building as f64 + st(unit as f64 + flag as f64) as f64)
    }
}

/// `Game::EntityPrimeCost` (+0x18 f32, default 0). Read only by the AI's
/// target scoring (0x4c4620 ← 0x4c1bc0, 0x4c3f40); it moves no gold.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EntityPrimeCost {
    pub cost: f32,
}

impl EntityPrimeCost {
    /// .def reader 0x56f0d0 (`{Cost 35.0}`) and DDA 0x56f150 ("prime cost"):
    /// a negative value is refused with a warning and the old value kept.
    pub fn set(&mut self, v: f32) -> bool {
        if v < 0.0 {
            return false;
        }
        self.cost = v;
        true
    }
    pub fn load(&mut self, ext: &Node) -> bool {
        match sdl::f32_of(ext, "cost") {
            Some(v) => self.set(v),
            None => true,
        }
    }
}

/// The "treasures" extender of chests (`TreasureKeeperExtender`, vtable
/// 0x8bfe18; its keeper at +0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChestTreasures {
    pub keeper: Treasure,
}

impl ChestTreasures {
    /// Reader 0x7253a0: `treasurekeeper` (keeper load, both the `{values N
    /// {...}}` and the flat `"money" N` form) and `allowed "kind"...` (marks
    /// the kind present).
    pub fn load(&mut self, ext: &Node) -> Result<(), NegativeValue> {
        for c in ext.children() {
            if c.name.eq_ignore_ascii_case("treasurekeeper") {
                load_values(&mut self.keeper, c)?;
            } else if c.name.eq_ignore_ascii_case("allowed") {
                for s in sdl::strings(c) {
                    if let Some(k) = Kind::from_name(&s) {
                        self.keeper.set_present(k, true);
                    }
                }
            }
        }
        Ok(())
    }
}

/// `LootPickup::PickUp` 0x726250 without a strategy: the hero gets the
/// chest keeper's money through `GiveMoney` (the chest keeper is not
/// emptied); when that returns true the hero gets notify 0x53 `{2, keeper}`.
pub fn open_chest_plain(chest: &ChestTreasures, hero: &mut dyn UnitCards) -> Result<bool, NegativeValue> {
    give_money(hero, chest.keeper.get(Kind::Money))
}

/// Category chances of `RandomizerLootPickUpStrategy` (int settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChestOdds {
    pub armour: i32,
    pub weapon: i32,
    pub elixir: i32,
    pub potion: i32,
    /// Not read by the roll: artefact is what is left.
    pub artefact: i32,
}

impl Default for ChestOdds {
    /// Compiled defaults: m2ChestPossibility_Armour 0xa0eef4, _Weapon
    /// 0xa0efb4, _Elixir 0xa0f074, _Potion 0xa0f0a4, _Artefact 0xa0f0d4.
    /// Shipped: 10, 10, 30, 43, 7.
    fn default() -> Self {
        ChestOdds { armour: 10, weapon: 10, elixir: 30, potion: 30, artefact: 20 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChestCategory {
    Armour,
    Weapon,
    Elixir,
    Potion,
    Artefact,
}

/// 0x414dc0 thresholds on `r` in 0..100.
pub fn chest_category(r: i32, o: &ChestOdds) -> ChestCategory {
    let a = o.armour;
    let w = a + o.weapon;
    let e = w + o.elixir;
    let p = e + o.potion;
    if r < a {
        ChestCategory::Armour
    } else if r < w {
        ChestCategory::Weapon
    } else if r < e {
        ChestCategory::Elixir
    } else if r < p {
        ChestCategory::Potion
    } else {
        ChestCategory::Artefact
    }
}

/// Draw #1 of `RandomizerLootPickUpStrategy::PickUp` 0x414dc0:
/// `r = (u >> 8) % 100`. The chosen category function (armour 0x414b00,
/// weapon 0x414330, elixir 0x414050, potion 0x413d50, artefact 0x414880)
/// draws next (items part).
pub fn roll_chest_category(rng: &mut Lcg, o: &ChestOdds) -> ChestCategory {
    let r = (rng.next_raw() >> 8) % 100;
    chest_category(r as i32, o)
}

/// Only when the category gave no item: `1 + (u >> 8) % n` (unsigned), with
/// no draw when `n` (m2ChestRandomGold) is 0, which gives 1. The hero gets it
/// through `GiveMoney` (log "... get ... gold from randomizible chest").
pub fn roll_chest_gold(rng: &mut Lcg, n: u32) -> u32 {
    if n == 0 {
        1
    } else {
        1 + (rng.next_raw() >> 8) % n
    }
}

/// 0x564720 (unit upgraded into a new entity): the new unit's personal card
/// gets money present and `Set(money, m2DefaultUpgradedUnitTreasures)` —
/// a set, not an add; the old entity is deleted and its gold is not moved.
/// Returns false when the new unit has no personal card [I].
pub fn on_unit_upgraded(new_unit: &mut dyn UnitCards, gold: f32) -> Result<bool, NegativeValue> {
    let Some(k) = new_unit.card(Card::Personal) else { return Ok(false) };
    k.treasure_mut().set_present(Kind::Money, true);
    k.set(Kind::Money, gold)?;
    Ok(true)
}

/// 0x5a5380 once the base price is known: `tmp = base.scaled(k1)`, `factor =
/// f32((level - 1) * k2 + 1)`, `cost = tmp.scaled(factor)`; each scaled kind
/// is `f32(v * k)`. Level is the Level extender's +0x1c (index 0x46ebc0), 1
/// without one.
pub fn resurrect_cost(base: &Treasure, level: Option<i32>, k1: f32, k2: f32) -> Result<Treasure, NegativeValue> {
    let l = level.unwrap_or(1);
    let tmp = base.scaled(k1)?;
    let factor = st((l as f64 - 1.0) * k2 as f64 + 1.0);
    tmp.scaled(factor)
}

/// A hero as the grave manager sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hero {
    /// Entity RawId (the cost map key and the trading `CommodityUnit` +0x190 eId).
    pub id: u32,
    pub level: Option<i32>,
}

/// `Game::GraveManager` (vtable 0x89f57c): the base resurrection price per
/// hero (map at +0x4b4) and per kingdom the list of dead heroes (records
/// with a list at +0x10).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraveManager {
    pub base_cost: BTreeMap<u32, Treasure>,
    pub dead: BTreeMap<String, Vec<u32>>,
}

/// What the grave manager did with a dead entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Burial {
    Kept,
    Deleted,
}

/// Outcome of a resurrection request (0x5a5e40).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resurrect {
    CannotPay,
    NotDead,
    /// True without effect: no kingdom record, or no UnitDeath.
    NoEffect,
    /// Paid; the new health is `f32(max_health * 0.8)`.
    Done { health: f32 },
}

impl GraveManager {
    /// `price` is the trading price of the hero's `CommodityUnit` for the
    /// kingdom (0x449670 → its virtual slot 6), zero when the hero is not on
    /// sale.
    fn base(&mut self, h: Hero, price: impl FnOnce() -> Treasure) -> Treasure {
        *self.base_cost.entry(h.id).or_insert_with(price)
    }

    /// Event 0x6ad130 phase 7 (0x5a61e0 → 0x5a5950). A non-hero is deleted.
    /// A hero joins its kingdom's list while it holds fewer than 32; its
    /// base price is cached at the first death and never refreshed.
    pub fn on_dead(&mut self, kingdom: &str, hero: Option<Hero>, price: impl FnOnce() -> Treasure) -> Burial {
        let Some(h) = hero else { return Burial::Deleted };
        let list = self.dead.entry(kingdom.to_string()).or_default();
        if list.len() >= MAX_DEAD_HEROES {
            return Burial::Deleted;
        }
        list.push(h.id);
        self.base(h, price);
        Burial::Kept
    }

    /// Phase 3 (back alive, 0x5a4fd0): out of the list; the cached price stays.
    pub fn on_alive(&mut self, kingdom: &str, id: u32) {
        if let Some(l) = self.dead.get_mut(kingdom) {
            l.retain(|x| *x != id);
        }
    }

    /// 0x5a5380: `Treasure::max()` copy when the entity is not a hero; the
    /// base price is fetched and cached on first use.
    pub fn cost(&mut self, hero: Option<Hero>, k1: f32, k2: f32, price: impl FnOnce() -> Treasure) -> Result<Treasure, NegativeValue> {
        let Some(h) = hero else { return Ok(Treasure::max()) };
        let base = self.base(h, price);
        resurrect_cost(&base, h.level, k1, k2)
    }

    /// 0x5a5e40(hero, payer). `max_health` is Health(0x417810)+0x24, None
    /// without a UnitDeath. The payment is `pay(cost, no receiver, throw)`
    /// (0x4b13d0); the hero leaves the list through its phase-3 event.
    pub fn resurrect(
        &mut self,
        kingdom: &str,
        hero: Hero,
        cost: &Treasure,
        payer: &mut dyn Keeper,
        max_health: Option<f32>,
    ) -> Result<Resurrect, PayError> {
        if !payer.treasure().can_pay(cost) {
            return Ok(Resurrect::CannotPay);
        }
        let Some(list) = self.dead.get(kingdom) else { return Ok(Resurrect::NoEffect) };
        if !list.contains(&hero.id) {
            return Ok(Resurrect::NotDead);
        }
        let Some(h) = max_health else { return Ok(Resurrect::NoEffect) };
        pay(payer, cost, None, true)?;
        self.on_alive(kingdom, hero.id);
        Ok(Resurrect::Done { health: st(h as f64 * RESURRECT_HEALTH as f64) })
    }
}

#[cfg(test)]
mod tests {
    use super::super::sdl::{parse, parse_root};
    use super::*;

    #[derive(Debug, Default)]
    struct Cards {
        tax: Option<Treasure>,
        personal: Option<Treasure>,
    }
    impl UnitCards for Cards {
        fn card(&mut self, c: Card) -> Option<&mut dyn Keeper> {
            match c {
                Card::Tax => self.tax.as_mut().map(|t| t as &mut dyn Keeper),
                Card::Personal => self.personal.as_mut().map(|t| t as &mut dyn Keeper),
            }
        }
    }
    fn both(t: f32, p: f32) -> Cards {
        Cards { tax: Some(Treasure::money(t)), personal: Some(Treasure::money(p)) }
    }
    fn money(t: &Option<Treasure>) -> f32 {
        t.unwrap().get(Kind::Money)
    }
    struct Machine(Vec<Treasure>);
    impl CashMachine for Machine {
        fn keeper(&mut self, i: usize) -> Option<&mut dyn Keeper> {
            self.0.get_mut(i).map(|t| t as &mut dyn Keeper)
        }
    }

    #[test]
    fn give_money_split() {
        let mut c = both(0.0, 0.0);
        assert_eq!(give_money(&mut c, 101.0), Ok(true));
        assert_eq!((money(&c.tax), money(&c.personal)), (50.5, 50.5));
        let mut c = Cards { tax: Some(Treasure::money(100.0)), personal: None };
        assert_eq!(give_money(&mut c, 33.0), Ok(true));
        assert_eq!(money(&c.tax), 133.0);
        assert_eq!(give_money(&mut Cards::default(), 5.0), Ok(false));
    }

    #[test]
    fn death_takes() {
        assert_eq!(percent_kept_on_death(true, true, 20.0), 0.0);
        assert_eq!(percent_kept_on_death(false, false, 20.0), 0.0);
        assert_eq!(percent_kept_on_death(false, true, 20.0), 20.0);
        // 80 * 100 * 0.0099999998 = 79.99999821 -> 80; 80 * 50 * ... -> 40.
        let mut c = both(100.0, 50.0);
        assert_eq!(take_unit_treasures(20.0, &mut c), Ok(120.0));
        assert_eq!((money(&c.tax), money(&c.personal)), (20.0, 10.0));
        // pct 0: 100 * 100 * 0.0099999998 = 99.9999978 -> f32 100, card empty.
        let mut c = Cards { tax: Some(Treasure::money(100.0)), personal: None };
        assert_eq!(take_unit_treasures(0.0, &mut c), Ok(100.0));
        assert_eq!(money(&c.tax), 0.0);
        let mut m = Machine(vec![Treasure::money(300.0), Treasure::money(10.0)]);
        assert_eq!(take_building_treasures(0.0, &mut m), Ok(310.0));
        assert_eq!((m.0[0].get(Kind::Money), m.0[1].get(Kind::Money)), (0.0, 0.0));
    }

    #[test]
    fn prize_split() {
        let cand = PrizeCandidate { is_dead_itself: false, hero: true, has_unit: true, in_building: false, relation: 1, alive: true };
        assert!(is_prize_recipient(&cand));
        assert!(!is_prize_recipient(&PrizeCandidate { relation: 0, ..cand }));
        assert!(!is_prize_recipient(&PrizeCandidate { in_building: true, ..cand }));
        assert!(!is_prize_recipient(&PrizeCandidate { hero: false, ..cand }));
        let mut heroes = vec![both(0.0, 0.0), both(0.0, 0.0), Cards { tax: None, personal: Some(Treasure::money(0.0)) }];
        // 100 / 3 = 33.333333.. -> f32 33.333332
        assert_eq!(pay_prize(100.0, &mut heroes), Ok(Some(33.333332)));
        assert_eq!(money(&heroes[0].tax), st(33.333332f64 * 0.5));
        assert_eq!(money(&heroes[2].personal), 33.333332);
        assert_eq!(pay_prize(0.0, &mut heroes), Ok(None));
        // A dead monster with 100 gold on its tax card, grave, 20% kept.
        let mut monster = Cards { tax: Some(Treasure::money(100.0)), personal: None };
        let mut heroes = vec![both(0.0, 0.0), both(0.0, 0.0)];
        let mut dead = Dead { tower_guard: false, flag_entries: 0, percent_kept: 20.0, cards: Some(&mut monster), cash: None };
        assert_eq!(death_prize(&mut dead, &mut heroes), Ok(Prize::Shared { total: 80.0, share: Some(40.0) }));
        assert_eq!((money(&heroes[1].tax), money(&heroes[1].personal)), (20.0, 20.0));
        assert_eq!(money(&monster.tax), 20.0);
        let mut none: Vec<Cards> = Vec::new();
        let mut dead = Dead { tower_guard: false, flag_entries: 0, percent_kept: 20.0, cards: Some(&mut monster), cash: None };
        assert_eq!(death_prize(&mut dead, &mut none), Ok(Prize::NoRecipients));
        assert_eq!(money(&monster.tax), 20.0);
        let mut dead = Dead { tower_guard: false, flag_entries: 2, percent_kept: 0.0, cards: None, cash: None };
        assert_eq!(death_prize(&mut dead, &mut heroes), Ok(Prize::PaidByFlag));
        assert_eq!(flag_reward_sum(&[10.9, 5.5, -2.7]), 13.0);
        assert_eq!(flag_prize_total(false, 300.0, 80.0, 13.0), 393.0);
        assert_eq!(flag_prize_total(true, 300.0, 80.0, 13.0), 13.0);
    }

    #[test]
    fn chest_rolls() {
        let o = ChestOdds { armour: 10, weapon: 10, elixir: 30, potion: 43, artefact: 7 };
        let cats: Vec<_> = [0, 9, 10, 19, 20, 49, 50, 92, 93, 99].iter().map(|r| chest_category(*r, &o)).collect();
        use ChestCategory::*;
        assert_eq!(cats, vec![Armour, Armour, Weapon, Weapon, Elixir, Elixir, Potion, Potion, Artefact, Artefact]);
        // From state 0 the first draw is 0x2AA01D31: (u >> 8) = 2793501.
        let mut r = Lcg { state: 0, counter: 0 };
        assert_eq!(roll_chest_category(&mut r, &o), Armour); // 2793501 % 100 = 1
        let mut r = Lcg { state: 0, counter: 0 };
        assert_eq!(roll_chest_gold(&mut r, 100), 2);
        assert_eq!(r.counter, 1);
        assert_eq!(roll_chest_gold(&mut r, 0), 1);
        assert_eq!(r.counter, 1);
        let n = &parse(br#"{"treasures" {allowed "money"} {TreasureKeeper {values 1 {"money" 50}}}}"#).unwrap()[0];
        let mut t = ChestTreasures::default();
        t.load(n).unwrap();
        assert!(t.keeper.has(Kind::Money) && !t.keeper.has(Kind::Wood));
        assert_eq!(t.keeper.get(Kind::Money), 50.0);
        let mut hero = both(0.0, 0.0);
        assert_eq!(open_chest_plain(&t, &mut hero), Ok(true));
        assert_eq!(money(&hero.tax), 25.0);
        assert_eq!(t.keeper.get(Kind::Money), 50.0);
    }

    #[test]
    fn upgrade_and_prime_cost() {
        let mut u = both(10.0, 77.0);
        assert_eq!(on_unit_upgraded(&mut u, 600.0), Ok(true));
        assert_eq!((money(&u.tax), money(&u.personal)), (10.0, 600.0));
        let mut p = EntityPrimeCost::default();
        let n = &parse(b"{\"EntityPrimeCost\" {Cost 35.0}}").unwrap()[0];
        assert!(p.load(n));
        assert_eq!(p.cost, 35.0);
        assert!(!p.set(-1.0));
        assert_eq!(p.cost, 35.0);
    }

    #[test]
    fn resurrection() {
        let base = Treasure::money(1000.0);
        assert_eq!(resurrect_cost(&base, Some(5), 1.0, 0.5).unwrap().get(Kind::Money), 3000.0);
        assert_eq!(resurrect_cost(&base, Some(5), 0.5, 0.5).unwrap().get(Kind::Money), 1500.0);
        assert_eq!(resurrect_cost(&base, None, 1.0, 0.5).unwrap().get(Kind::Money), 1000.0);
        // Level 2, k2 0.3: factor f32(1.3) = 1.29999995, 1000 * that = 1299.99995 -> 1300.
        assert_eq!(resurrect_cost(&base, Some(2), 1.0, 0.3).unwrap().get(Kind::Money), 1300.0);
        let mut g = GraveManager::default();
        let h = Hero { id: 7, level: Some(3) };
        assert_eq!(g.on_dead("p", Some(h), || Treasure::money(1000.0)), Burial::Kept);
        assert_eq!(g.on_dead("p", None, Treasure::zero), Burial::Deleted);
        // The price at first death is kept even if the shop price changed.
        let cost = g.cost(Some(h), 1.0, 0.5, || Treasure::money(5000.0)).unwrap();
        assert_eq!(cost.get(Kind::Money), 2000.0);
        assert_eq!(g.cost(None, 1.0, 0.5, Treasure::zero).unwrap(), Treasure::max());
        let mut purse = Treasure::money(1500.0);
        assert_eq!(g.resurrect("p", h, &cost, &mut purse, Some(200.0)), Ok(Resurrect::CannotPay));
        let mut purse = Treasure::money(2500.0);
        assert_eq!(g.resurrect("p", Hero { id: 8, level: None }, &cost, &mut purse, Some(200.0)), Ok(Resurrect::NotDead));
        assert_eq!(g.resurrect("p", h, &cost, &mut purse, Some(200.0)), Ok(Resurrect::Done { health: 160.0 }));
        assert_eq!(purse.get(Kind::Money), 500.0);
        assert!(g.dead["p"].is_empty());
        for i in 0..40 {
            let b = g.on_dead("p", Some(Hero { id: 100 + i, level: None }), Treasure::zero);
            assert_eq!(b, if i < 32 { Burial::Kept } else { Burial::Deleted });
        }
    }

    fn game_dir() -> Option<std::path::PathBuf> {
        let p = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        let p = std::path::PathBuf::from(p);
        p.exists().then_some(p)
    }

    fn find<'a>(n: &'a Node, name: &str, out: &mut Vec<&'a Node>) {
        for c in n.children() {
            if c.name.eq_ignore_ascii_case(name) {
                out.push(c);
            } else {
                find(c, name, out);
            }
        }
    }

    /// Every EntityPrimeCost and every chest "treasures" block in the .def files.
    #[test]
    fn install_reward_defs() {
        let Some(dir) = game_dir() else {
            eprintln!("install not found, skipped (set M2_GAME)");
            return;
        };
        let vfs = m2_vfs::Vfs::mount_install(&dir, m2_vfs::Edition::Expansion(3)).unwrap();
        let (mut primes, mut chests) = (Vec::new(), Vec::new());
        for name in vfs.names().into_iter().filter(|n| n.ends_with(".def")) {
            let Ok(root) = parse_root(&vfs.read(name).unwrap()) else { continue };
            let file = name.rsplit('/').next().unwrap_or(name).to_string();
            let mut found = Vec::new();
            find(&root, "entityprimecost", &mut found);
            for n in found {
                let mut p = EntityPrimeCost::default();
                assert!(p.load(n), "{name}");
                primes.push((file.clone(), p.cost));
            }
            let mut found = Vec::new();
            find(&root, "treasures", &mut found);
            for n in found.into_iter().filter(|n| sdl::child(n, "treasurekeeper").is_some()) {
                let mut t = ChestTreasures::default();
                t.load(n).unwrap();
                chests.push((file.clone(), t.keeper));
            }
        }
        eprintln!("EntityPrimeCost in {} blocks; treasures: {:?}", primes.len(), chests);
        assert!(primes.len() >= 200);
        let prime = |f: &str| primes.iter().find(|p| p.0 == f).map(|p| p.1);
        assert_eq!(prime("chest.def"), Some(300.0));
        assert_eq!(prime("tradepost.def"), Some(35.0));
        let chest = chests.iter().find(|c| c.0 == "chest.def").expect("chest.def treasures").1;
        assert!(chest.has(Kind::Money));
        assert_eq!(chest.get(Kind::Money), 50.0);
    }

    #[test]
    fn prize_query_filters_in_order() {
        struct W;
        impl PrizeQuery for W {
            type Id = u32;
            fn sphere(&self, _c: [f32; 3], r: f32) -> Vec<u32> {
                assert_eq!(r, 17.0);
                vec![5, 1, 9, 3]
            }
            fn candidate(&self, dead: u32, id: u32) -> PrizeCandidate {
                PrizeCandidate {
                    is_dead_itself: id == dead,
                    hero: id != 9,
                    has_unit: true,
                    in_building: false,
                    relation: RELATION_WAR,
                    alive: true,
                }
            }
        }
        assert_eq!(prize_recipients(&W, 1, [0.0; 3], 17.0), vec![5, 3]);
    }
}
