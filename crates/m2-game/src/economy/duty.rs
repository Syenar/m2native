//! Duty (tax) flows: a unit paying its tax card into a building (PayDutyTask
//! vtable 0x8942ec, PayDutyMovement 0x883af0, PayDutyTestFunctor 0x8943fc,
//! PayDutyStaticParams 0x8907b4), the taxer collecting building tax accounts
//! (CollectDutyTask 0x893bac, CollectDutyMovement 0x883a00,
//! CollectDutyTestFunctor 0x893cd8), the kingdom thresholds behind both
//! (Kingdom +0x4055c / +0x40560, `ChangeMinDutyMoneyUserAction` 0x8ae7ec,
//! `ChangeMinCollectMoneyUserAction` 0x8ae804), the taxer's target scoring
//! (TaxerTargetManager 0x88dfc4) and the extortion spell that empties tax
//! accounts straight into the treasury (`CollectMoneyOffPercent`).
//!
//! The money cycle: heroes spend gold in buildings, and the price goes to the
//! seller building's tax account (purchases, trading part). A taxer visits
//! buildings whose tax account holds at least `min_collect_money` and takes
//! the whole account onto its tax card; once that card holds at least
//! `min_duty_money` it pays the whole card into a castle or guard tower, whose
//! machine feeds the kingdom treasury. Caravans pay their tax card at a market
//! or the castle and disappear.

use m2_sdl::Node;

use super::cards::{CardType, CashCard, MissingCard, Unit};
use super::machine::CashMachine;
use super::sdl;
use super::treasure::{Keeper, Kind, NegativeValue};

/// `min_duty_money` default (Kingdom constructors around 0x6566f0 store 0x42c80000).
pub const DEFAULT_MIN_DUTY_MONEY: f32 = 100.0;
/// `min_collect_money` default (same constructors).
pub const DEFAULT_MIN_COLLECT_MONEY: f32 = 100.0;
/// CollectDutyTestFunctor threshold when the taxer has no kingdom (0x5106b0 stores 1.0 first).
pub const COLLECT_MIN_WITHOUT_KINGDOM: f32 = 1.0;
/// PayDuty/CollectDuty "amount": everything (0x882164, -1.0).
pub const ALL: f32 = -1.0;

/// A kingdom's duty thresholds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DutyLimits {
    /// +0x4055c `min_duty_money`: tax-card money at which a taxer goes to pay duty.
    pub min_duty_money: f32,
    /// +0x40560 `min_collect_money`: building tax-account money at which a taxer collects there.
    pub min_collect_money: f32,
}

impl Default for DutyLimits {
    fn default() -> Self {
        DutyLimits { min_duty_money: DEFAULT_MIN_DUTY_MONEY, min_collect_money: DEFAULT_MIN_COLLECT_MONEY }
    }
}

impl DutyLimits {
    /// The two keys of the kingdom save block (Kingdom Load 0x6568b0, Save 0x656f10):
    /// `{min_duty_money N}`, `{min_collect_money N}`; absent keys keep their value.
    pub fn load(&mut self, kingdom: &Node) {
        if let Some(v) = sdl::f32_of(kingdom, "min_duty_money") {
            self.min_duty_money = v;
        }
        if let Some(v) = sdl::f32_of(kingdom, "min_collect_money") {
            self.min_collect_money = v;
        }
    }
}

/// The two user actions (serialized as one f32, then the kingdom descriptor;
/// Load 0x657310, Save 0x657340). They are sent by the in-game counters
/// `COUNTER_taxer_cap` and `COUNTER_building_cap` (0x5d9430, value = atof of
/// the counter text) and by the editor panel "taxer properties" (0x655710).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DutyAction {
    /// `ChangeMinDutyMoneyUserAction`, Apply 0x657370.
    MinDutyMoney(f32),
    /// `ChangeMinCollectMoneyUserAction`, Apply 0x6573a0.
    MinCollectMoney(f32),
}

impl DutyAction {
    /// Store the value into the addressed kingdom (no clamp; a missing kingdom ignores it).
    pub fn apply(self, kingdom: Option<&mut DutyLimits>) {
        let Some(k) = kingdom else { return };
        match self {
            DutyAction::MinDutyMoney(v) => k.min_duty_money = v,
            DutyAction::MinCollectMoney(v) => k.min_collect_money = v,
        }
    }

    /// The action's class name (0x656060 / 0x656070).
    pub fn class_name(self) -> &'static str {
        match self {
            DutyAction::MinDutyMoney(_) => "ChangeMinDutyMoneyUserAction",
            DutyAction::MinCollectMoney(_) => "ChangeMinCollectMoneyUserAction",
        }
    }
}

/// Errors of the duty transfers.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum DutyError {
    #[error(transparent)]
    Card(#[from] MissingCard),
    /// "Cannot find cash machine" (Building.cpp assert at 0x543cd0).
    #[error("cannot find cash machine")]
    NoMachine,
    #[error(transparent)]
    Negative(#[from] NegativeValue),
}

// ---------------------------------------------------------------- PayDuty

/// The amount a unit's tax card must reach before PayDutyTask can start
/// (0x516620): the card's `SatietyBarrier`, or for a unit of class `taxer`
/// (tag 0xacb754) its kingdom's `min_duty_money`. A taxer without a kingdom
/// never starts (`None`).
pub fn pay_duty_threshold(is_taxer: bool, tax_card: &CashCard, kingdom: Option<&DutyLimits>) -> Option<f32> {
    if is_taxer {
        kingdom.map(|k| k.min_duty_money)
    } else {
        Some(tax_card.satiety_barrier)
    }
}

/// 0x516620: the task looks for a target only when the tax card's money is
/// not below the threshold (`fcomp; test ah,1`: below or NaN stops).
pub fn wants_to_pay_duty(is_taxer: bool, tax_card: &CashCard, kingdom: Option<&DutyLimits>) -> bool {
    match pay_duty_threshold(is_taxer, tax_card, kingdom) {
        Some(t) => tax_card.money() >= t,
        None => false,
    }
}

/// `PayDutyStaticParams`: +4 `is_die` (the unit is removed after paying),
/// +8 the building classes it may pay at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PayDutyParams {
    pub is_die: bool,
    pub building_classes: Vec<String>,
}

impl PayDutyParams {
    /// TaxerBehaviour 0x4e3a50: castle or guard tower, the taxer stays.
    pub fn taxer() -> Self {
        PayDutyParams { is_die: false, building_classes: vec!["castle".into(), "tower_guard".into()] }
    }

    /// CaravanBehaviour 0x4e8aa0 with one class; 0x4e8cf0 tries `market`, then
    /// `castle`. The caravan is removed after paying.
    pub fn caravan(class: &str) -> Self {
        PayDutyParams { is_die: true, building_classes: vec![class.into()] }
    }

    /// Heroes (HeroBehaviour 0x4e6190) start PayDutyTask with no params: the
    /// class list is empty, so no building ever qualifies.
    pub fn hero() -> Self {
        PayDutyParams::default()
    }
}

/// Classes the caravan tries in order (0x4e8cf0: tags 0xacb7c0, 0xacb7a4).
pub const CARAVAN_TARGETS: [&str; 2] = ["market", "castle"];

/// What the PayDuty target test (PayDutyTestFunctor, 0x516d30) needs to know
/// about one building, besides its machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayDutyBuilding {
    /// The building has one of the params' classes (0x571fe0 per class, list order).
    pub class_match: bool,
    /// Kingdom relation of unit and building is 3 (0x5575d0(unit, building, 3)): own kingdom.
    pub same_kingdom: bool,
    /// Not dead: the 0x43a5d0 extender is missing or its +0x18 flag is set.
    pub alive: bool,
    /// BuildingLogic usable: not 0x544290 (flag +0x74 with 0x543a40() == 0)
    /// and not 0x544380 (health under 5%).
    pub usable: bool,
    /// Class `hall_lords` (tag 0xacb79c, 0x5724c0).
    pub hall_of_lords: bool,
}

/// PayDutyTestFunctor 0x516d30. A unit with a lord may pay only at a Hall of
/// Lords and needs no class check; any other unit needs a machine that
/// accepts its tax card.
pub fn pay_duty_target_ok(b: &PayDutyBuilding, unit_has_lord: bool, machine: Option<&CashMachine>, tax_card: &CashCard) -> bool {
    if !(b.class_match && b.same_kingdom && b.alive && b.usable) {
        return false;
    }
    if unit_has_lord {
        b.hall_of_lords
    } else {
        machine.map_or(false, |m| m.accepts(tax_card))
    }
}

/// The money move when a unit leaves the building it paid at (PayDutyMovement
/// slot 5 0x429270 → 0x4291d0): no tax card or no machine → false; otherwise
/// [`CashMachine::put_card`] of the whole card, skipping the class check when
/// the unit has a lord. `treasury` is the building owner's treasury, used by a
/// castle machine. The game ignores the result; afterwards a unit that is not
/// removed (`is_die` false) may buy rest there with its personal card when
/// below 95% health (0x5826b0, trading part).
pub fn pay_duty(unit: &mut Unit, machine: Option<&mut CashMachine>, treasury: Option<&mut dyn Keeper>) -> Result<bool, NegativeValue> {
    let skip = unit.has_lord();
    let Some(card) = unit.tax.as_mut() else { return Ok(false) };
    let Some(m) = machine else { return Ok(false) };
    m.put_card(card, ALL, skip, treasury)
}

// ---------------------------------------------------------------- CollectDuty

/// CollectDutyTestFunctor threshold (constructor 0x5106b0): the taxer
/// kingdom's `min_collect_money`, or 1.0 without kingdom.
pub fn collect_min(kingdom: Option<&DutyLimits>) -> f32 {
    kingdom.map_or(COLLECT_MIN_WITHOUT_KINGDOM, |k| k.min_collect_money)
}

/// What the CollectDuty target test (0x5109b0) needs to know about one building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectDutyBuilding {
    /// Kingdom relation of taxer and building is 3 (own kingdom).
    pub same_kingdom: bool,
    /// Class `castle` (tag 0xacb7a4, 0x5721c0).
    pub castle: bool,
    /// Class `tower_guard` (tag 0xacb7b4, 0x572280).
    pub tower_guard: bool,
    /// Dead (0x47f8b0: the 0x43a5d0 extender is present and its +0x18 flag is clear).
    pub dead: bool,
    /// BuildingLogic usable (not 0x544290, not 0x544380).
    pub usable: bool,
    /// Another taxer has claimed the building (tag `taxer` claim 0x56b7a0 held
    /// by someone else than this taxer, 0x56ba50).
    pub claimed_by_other: bool,
}

/// CollectDutyTestFunctor 0x5109b0: own kingdom, not a castle or guard tower,
/// not dead, usable, not claimed by another taxer, has a machine that accepts
/// the taxer's tax card, and `min <= ` the machine's tax-account money
/// (`treasury` is only read for a castle-type machine).
pub fn collect_duty_target_ok(
    b: &CollectDutyBuilding,
    machine: Option<&CashMachine>,
    taxer_card: &CashCard,
    min: f32,
    treasury: Option<&super::treasure::Treasure>,
) -> bool {
    if !b.same_kingdom || b.castle || b.tower_guard || b.dead || !b.usable || b.claimed_by_other {
        return false;
    }
    let Some(m) = machine else { return false };
    if !m.accepts(taxer_card) {
        return false;
    }
    match m.account_money(CardType::Tax, treasury) {
        // `fld [min]; fcomp money` style test: min <= money, false for NaN.
        Some(money) => min <= money,
        None => false,
    }
}

/// CollectDutyMovement slot 5 (0x428690): the taxer's tax card (asserting
/// 0x717ec0) takes everything from the building's machine (asserting 0x543cd0)
/// through [`CashMachine::get_to_card`]. The result is kept as `taxcollection`
/// (+0x14); slot 6 (0x428850) then warns "Put to taxer card failed." when it is
/// false, or plays `loot_coin` at the taxer's `head_fx_point` when true.
pub fn collect_duty(taxer: &mut Unit, machine: Option<&mut CashMachine>) -> Result<bool, DutyError> {
    let card = taxer.tax_card_mut()?;
    let m = machine.ok_or(DutyError::NoMachine)?;
    Ok(m.get_to_card(card, ALL)?)
}

// ---------------------------------------------------------------- Taxer targets

/// TaxerTargetManager allure factors (constructor 0x4c03f0, loader 0x4c0560:
/// `{allurefactors {dist N} {taxes N}}`; no shipped def sets them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaxerAllure {
    /// +8 distance factor.
    pub dist: f32,
    /// +0xc money factor.
    pub taxes: f32,
}

impl Default for TaxerAllure {
    fn default() -> Self {
        TaxerAllure { dist: 1.0, taxes: 1.0 }
    }
}

/// Money term of a taxer target (0x4c4a80) when the building is claimed by this taxer.
pub const CLAIMED_TARGET_MONEY: f32 = 10000.0;

impl TaxerAllure {
    /// Loader 0x4c0560 on the target manager's block.
    pub fn load(&mut self, n: &Node) {
        for a in sdl::children(n, "allurefactors") {
            if let Some(v) = sdl::f32_of(a, "dist") {
                self.dist = v;
            }
            if let Some(v) = sdl::f32_of(a, "taxes") {
                self.taxes = v;
            }
        }
    }

    /// Score of a PayDuty or CollectDuty target (0x4c06c0):
    /// `money * taxes + f32(dist * dist_factor * -1)`, left unrounded on the x87
    /// stack (returned as f64). Higher is better.
    pub fn score(&self, money: f32, dist: f64) -> f64 {
        let d = (dist * self.dist as f64 * -1.0) as f32;
        money as f64 * self.taxes as f64 + d as f64
    }
}

/// Money term of a taxer target (0x4c4a80): [`CLAIMED_TARGET_MONEY`] when this
/// taxer holds the building's claim, else the machine's tax-account money (a
/// castle machine reads the treasury), else 0.
pub fn taxer_target_money(claimed_by_me: bool, account_money: Option<f32>) -> f32 {
    if claimed_by_me {
        return CLAIMED_TARGET_MONEY;
    }
    account_money.unwrap_or(0.0)
}

/// Distance term (0x4c4590): `sqrt(dx*dx + dy*dy)` on the positions at
/// entity +0x54/+0x58, unrounded.
pub fn target_distance(target: (f32, f32), taxer: (f32, f32)) -> f64 {
    let dx = target.0 as f64 - taxer.0 as f64;
    let dy = target.1 as f64 - taxer.1 as f64;
    (dy * dy + dx * dx).sqrt()
}

/// One step of the taxer's task choice (TaxerBehaviour 0x4e3b70).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxerStep {
    /// No owner guild, or it is dead: notify 0x4f to the taxer and stop.
    LostHome,
    /// PayDutyTask with [`PayDutyParams::taxer`] (0x4e3a50).
    PayDuty,
    /// CollectDutyTask (0x4e3600).
    CollectDuty,
    /// WaitingTask, 2.0 (0x4e3560).
    Wait,
    /// GoSafetyBuildingTask (0x4e3650).
    GoSafety,
    /// RandomWalkTask (0x4e3250), always starts.
    RandomWalk,
}

/// The order the taxer tries tasks in after a task ends; the first that can
/// start wins (a task starts only when its target search finds one).
pub fn taxer_plan(home_ok: bool, after_waiting: bool) -> &'static [TaxerStep] {
    use TaxerStep::*;
    if !home_ok {
        &[LostHome]
    } else if after_waiting {
        &[CollectDuty, GoSafety, PayDuty, CollectDuty, Wait, GoSafety, RandomWalk]
    } else {
        &[PayDuty, CollectDuty, Wait, GoSafety, RandomWalk]
    }
}

// ---------------------------------------------------------------- Extortion

/// Classes of the temporary card the extortion spell collects with (0x47f0b0:
/// tags 0xa135c4, 0xa135c8).
pub const EXTORTION_CARD_CLASSES: [&str; 2] = ["citizen_taxer", "mks_taxer"];

/// `CollectMoneyOffPercent {percent N}` spell block (loader 0x480b00): the
/// percent is clamped to [0, 100] (NaN stays NaN) and stored at spell +0xd8.
pub fn extortion_percent(raw: f32) -> f32 {
    if 0.0 <= raw {
        if raw <= 100.0 {
            raw
        } else {
            100.0
        }
    } else if raw.is_nan() {
        raw
    } else {
        0.0
    }
}

/// The fraction the cast (0x47f400) passes on: only when the percent is above
/// 1.1920929e-07, `f32(percent * f32(0.01))`.
pub fn extortion_fraction(percent: f32) -> Option<f32> {
    if 1.1920929e-07 < percent {
        Some((percent as f64 * 0.01f32 as f64) as f32)
    } else {
        None
    }
}

/// The cast-info block the spell hands over (three fields): the summed tax
/// accounts, the amount that would reach the treasury, and a preview flag that
/// turns collection off.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ExtortionInfo {
    /// [0] sum of the tax accounts seen, in list order (f32 adds).
    pub sum: f32,
    /// [1] `f32((1 - fraction) * sum)`.
    pub kept: f32,
    /// [2] preview only: nothing is collected or paid.
    pub preview: bool,
}

/// The extortion transfer (0x47f2f0 with 0x47f0b0). `buildings` are the
/// machines of the eligible buildings of the target list, in list order (the
/// caller drops dead buildings, unusable ones, and the caster's own castle);
/// castle machines among them are skipped here. A temporary tax card (both
/// flags, classes [`EXTORTION_CARD_CLASSES`]) takes every account it is
/// accepted at; then, unless previewing and when the caster's castle was in
/// the list, the card is set to `f32(m - fraction * m)` and paid into the
/// castle's machine (class check applies). Money collected without a castle is
/// lost with the card. Returns the amount paid into the castle machine.
pub fn extortion(
    fraction: f32,
    mut info: Option<&mut ExtortionInfo>,
    buildings: &mut [&mut CashMachine],
    castle: Option<&mut CashMachine>,
    treasury: Option<&mut dyn Keeper>,
) -> Result<f32, NegativeValue> {
    let mut card = CashCard::with_flags(CardType::Tax, 0.0, true, true);
    card.classes = EXTORTION_CARD_CLASSES.iter().map(|s| s.to_string()).collect();
    let preview = info.as_ref().map_or(false, |i| i.preview);
    if let Some(i) = info.as_deref_mut() {
        i.sum = 0.0;
    }
    for m in buildings.iter_mut() {
        if m.is_castle() {
            continue;
        }
        if let Some(i) = info.as_deref_mut() {
            if let Some(acc) = m.account(CardType::Tax) {
                i.sum = (acc.get(Kind::Money) as f64 + i.sum as f64) as f32;
            }
        }
        if !preview {
            m.get_to_card(&mut card, ALL)?;
        }
    }
    if let Some(i) = info.as_deref_mut() {
        i.kept = ((1.0 - fraction as f64) * i.sum as f64) as f32;
    }
    if preview {
        return Ok(0.0);
    }
    let Some(c) = castle else { return Ok(0.0) };
    let m = card.money();
    let keep = (m as f64 - fraction as f64 * m as f64) as f32;
    card.treasure.set(Kind::Money, keep)?;
    if c.put_card(&mut card, ALL, false, treasury)? {
        Ok(keep)
    } else {
        Ok(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::treasure::Treasure;
    use super::*;

    fn tax_card(class: &str, money: f32, barrier: f32, get: bool, put: bool) -> CashCard {
        let mut c = CashCard::with_flags(CardType::Tax, barrier, get, put);
        c.classes.push(class.into());
        c.treasure.value[0] = money;
        c
    }

    fn machine(tax: &[&str], money: f32) -> CashMachine {
        let mut m = CashMachine::default_machine();
        m.acceptable[0] = tax.iter().map(|s| s.to_string()).collect();
        m.account_mut(CardType::Tax).unwrap().value[0] = money;
        m
    }

    #[test]
    fn thresholds() {
        let k = DutyLimits::default();
        assert_eq!((k.min_duty_money, k.min_collect_money), (100.0, 100.0));
        let hero = tax_card("hero_warrior", 249.99, 250.0, true, false);
        assert!(!wants_to_pay_duty(false, &hero, Some(&k)));
        let hero = tax_card("hero_warrior", 250.0, 250.0, true, false);
        assert!(wants_to_pay_duty(false, &hero, None));
        // A taxer ignores its barrier and uses the kingdom's value.
        let taxer = tax_card("citizen_taxer", 100.0, 250.0, true, true);
        assert!(wants_to_pay_duty(true, &taxer, Some(&k)));
        assert!(!wants_to_pay_duty(true, &taxer, None));
        // Barrier 0 (caravan): always, but not with NaN money.
        assert!(wants_to_pay_duty(false, &tax_card("c", 0.0, 0.0, true, true), None));
        assert!(!wants_to_pay_duty(false, &tax_card("c", f32::NAN, 0.0, true, true), None));
        assert_eq!(collect_min(None), 1.0);
        assert_eq!(collect_min(Some(&k)), 100.0);
    }

    #[test]
    fn user_actions_and_save_keys() {
        let mut k = DutyLimits::default();
        DutyAction::MinDutyMoney(300.0).apply(Some(&mut k));
        DutyAction::MinCollectMoney(-5.0).apply(Some(&mut k));
        assert_eq!((k.min_duty_money, k.min_collect_money), (300.0, -5.0));
        DutyAction::MinDutyMoney(1.0).apply(None);
        k.load(&sdl::parse(b"{kingdom {min_duty_money 150} {min_collect_money 20.5}}").unwrap()[0]);
        assert_eq!((k.min_duty_money, k.min_collect_money), (150.0, 20.5));
        assert_eq!(DutyAction::MinCollectMoney(0.0).class_name(), "ChangeMinCollectMoneyUserAction");
    }

    #[test]
    fn pay_duty_targets() {
        let ok = PayDutyBuilding { class_match: true, same_kingdom: true, alive: true, usable: true, hall_of_lords: false };
        let guild = machine(&["citizen_taxer", "hero_warrior"], 0.0);
        let card = tax_card("hero_warrior", 300.0, 250.0, true, false);
        assert!(pay_duty_target_ok(&ok, false, Some(&guild), &card));
        assert!(!pay_duty_target_ok(&ok, false, None, &card));
        assert!(!pay_duty_target_ok(&PayDutyBuilding { usable: false, ..ok }, false, Some(&guild), &card));
        // A lord's hero: only a Hall of Lords, machine not needed.
        assert!(!pay_duty_target_ok(&ok, true, Some(&guild), &card));
        assert!(pay_duty_target_ok(&PayDutyBuilding { hall_of_lords: true, ..ok }, true, None, &card));
        assert_eq!(PayDutyParams::taxer().building_classes, ["castle", "tower_guard"]);
        assert!(PayDutyParams::caravan("market").is_die);
        assert!(PayDutyParams::hero().building_classes.is_empty());
    }

    #[test]
    fn pay_duty_moves_whole_card() {
        let mut hero = Unit { tax: Some(tax_card("hero_warrior", 312.75, 250.0, true, false)), ..Unit::default() };
        let mut guild = machine(&["hero_warrior"], 10.0);
        assert!(pay_duty(&mut hero, Some(&mut guild), None).unwrap());
        assert_eq!(hero.tax_card().unwrap().money(), 0.0);
        assert_eq!(guild.account(CardType::Tax).unwrap().get(Kind::Money), 322.75);
        assert!(!pay_duty(&mut hero, None, None).unwrap());
        assert!(!pay_duty(&mut Unit::default(), Some(&mut guild), None).unwrap());
        // Taxer into a castle: the treasury gets it.
        let mut taxer = Unit { tax: Some(tax_card("citizen_taxer", 180.5, 250.0, true, true)), ..Unit::default() };
        let mut castle = CashMachine::castle();
        castle.acceptable[0] = vec!["citizen_taxer".into()];
        let mut treasury = Treasure::money(1000.0);
        assert!(pay_duty(&mut taxer, Some(&mut castle), Some(&mut treasury)).unwrap());
        assert_eq!(treasury.get(Kind::Money), 1180.5);
        // A lord's hero pays where its class is not accepted.
        let mut lordly = Unit { lord_id: "lord_1".into(), tax: Some(tax_card("hero_x", 5.0, 0.0, true, false)), ..Unit::default() };
        let mut hall = machine(&[], 0.0);
        assert!(pay_duty(&mut lordly, Some(&mut hall), None).unwrap());
        assert_eq!(hall.account(CardType::Tax).unwrap().get(Kind::Money), 5.0);
    }

    #[test]
    fn collect_duty_targets_and_move() {
        let ok = CollectDutyBuilding { same_kingdom: true, castle: false, tower_guard: false, dead: false, usable: true, claimed_by_other: false };
        let taxer_card = tax_card("citizen_taxer", 0.0, 250.0, true, true);
        let m = machine(&["citizen_taxer", "hero_warrior"], 100.0);
        assert!(collect_duty_target_ok(&ok, Some(&m), &taxer_card, 100.0, None));
        assert!(!collect_duty_target_ok(&ok, Some(&m), &taxer_card, 100.5, None));
        assert!(!collect_duty_target_ok(&CollectDutyBuilding { castle: true, ..ok }, Some(&m), &taxer_card, 1.0, None));
        assert!(!collect_duty_target_ok(&CollectDutyBuilding { claimed_by_other: true, ..ok }, Some(&m), &taxer_card, 1.0, None));
        let other = machine(&["hero_warrior"], 500.0);
        assert!(!collect_duty_target_ok(&ok, Some(&other), &taxer_card, 1.0, None));
        let mut nan = machine(&["citizen_taxer"], f32::NAN);
        assert!(!collect_duty_target_ok(&ok, Some(&nan), &taxer_card, 1.0, None));

        let mut taxer = Unit { tax: Some(taxer_card.clone()), personal: Some(CashCard::new(CardType::Personal, 0.0)), ..Unit::default() };
        let mut m = machine(&["citizen_taxer"], 140.25);
        assert_eq!(collect_duty(&mut taxer, Some(&mut m)), Ok(true));
        assert_eq!(taxer.tax_card().unwrap().money(), 140.25);
        assert_eq!(m.account(CardType::Tax).unwrap().get(Kind::Money), 0.0);
        // Nothing left: "Put to taxer card failed."
        assert_eq!(collect_duty(&mut taxer, Some(&mut m)), Ok(false));
        assert_eq!(collect_duty(&mut taxer, Some(&mut nan)), Ok(false));
        assert_eq!(collect_duty(&mut taxer, None), Err(DutyError::NoMachine));
        assert_eq!(collect_duty(&mut Unit::default(), Some(&mut m)), Err(DutyError::Card(MissingCard(CardType::Tax))));
    }

    #[test]
    fn taxer_scoring() {
        let a = TaxerAllure::default();
        let d = target_distance((3.0, 4.0), (0.0, 0.0));
        assert_eq!(d, 5.0);
        assert_eq!(a.score(120.0, d), 115.0);
        assert_eq!(taxer_target_money(true, Some(3.0)), 10000.0);
        assert_eq!(taxer_target_money(false, None), 0.0);
        // The distance part is stored as f32 before the add.
        let s = a.score(0.0, 0.1);
        assert_eq!(s, -(0.1f32 as f64));
        let mut b = TaxerAllure::default();
        b.load(&sdl::parse(b"{TargetManager {allurefactors {dist 2} {taxes 0.5}}}").unwrap()[0]);
        assert_eq!((b.dist, b.taxes), (2.0, 0.5));
        assert_eq!(taxer_plan(false, false), [TaxerStep::LostHome]);
        assert_eq!(taxer_plan(true, false)[0], TaxerStep::PayDuty);
    }

    #[test]
    fn extortion_flow() {
        assert_eq!(extortion_percent(150.0), 100.0);
        assert_eq!(extortion_percent(-3.0), 0.0);
        assert_eq!(extortion_fraction(0.0), None);
        let f = extortion_fraction(25.0).unwrap();
        assert_eq!(f, (25.0f64 * 0.01f32 as f64) as f32);
        let mut a = machine(&["citizen_taxer"], 100.0);
        let mut b = machine(&["mks_taxer"], 50.5);
        let mut c = machine(&["hero_warrior"], 999.0); // not accepted: stays
        let mut castle = CashMachine::castle();
        castle.acceptable[0] = vec!["citizen_taxer".into()];
        let mut treasury = Treasure::money(0.0);
        let mut info = ExtortionInfo::default();
        let paid = {
            let mut list: Vec<&mut CashMachine> = vec![&mut a, &mut b, &mut c];
            extortion(f, Some(&mut info), &mut list, Some(&mut castle), Some(&mut treasury)).unwrap()
        };
        let m = 150.5f32;
        let keep = (m as f64 - f as f64 * m as f64) as f32;
        assert_eq!(info.sum, 100.0 + 50.5 + 999.0);
        assert_eq!(info.kept, ((1.0 - f as f64) * info.sum as f64) as f32);
        assert_eq!(paid, keep);
        assert_eq!(treasury.get(Kind::Money), keep);
        assert_eq!(a.account(CardType::Tax).unwrap().get(Kind::Money), 0.0);
        assert_eq!(c.account(CardType::Tax).unwrap().get(Kind::Money), 999.0);
        // Preview: sums only.
        let mut d = machine(&["citizen_taxer"], 10.0);
        let mut pinfo = ExtortionInfo { preview: true, ..ExtortionInfo::default() };
        let mut list: Vec<&mut CashMachine> = vec![&mut d];
        assert_eq!(extortion(f, Some(&mut pinfo), &mut list, None, None).unwrap(), 0.0);
        assert_eq!(pinfo.sum, 10.0);
        drop(list);
        assert_eq!(d.account(CardType::Tax).unwrap().get(Kind::Money), 10.0);
        // No castle: the money is gone.
        let mut e = machine(&["citizen_taxer"], 10.0);
        let mut list: Vec<&mut CashMachine> = vec![&mut e];
        assert_eq!(extortion(f, None, &mut list, None, None).unwrap(), 0.0);
        drop(list);
        assert_eq!(e.account(CardType::Tax).unwrap().get(Kind::Money), 0.0);
    }
}
