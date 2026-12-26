//! `Game::Kingdom` (object size 0x4056c) seen from the money side, and the
//! `Game::Kingdoms` scene extender that owns the list of kingdoms.
//!
//! A kingdom *is* a TreasureKeeper (vtable 0x8ae834 at +0): its money is the
//! kingdom treasury. The kingdom overrides the keeper's Set (slot 3, 0x656320)
//! and Add (slot 4, 0x6563a0). Both keep a second f32 at +0x4054c, the
//! *reservable* money: the treasury minus what pending multiplayer user
//! actions have reserved ([`Reservation`]). Both also send event 0x6ad07f
//! `{kingdom, kind, new value, delta}`; the only reader found is the kingdom
//! statistic (0x676090, sums positive money deltas), so the event is modelled as
//! a log ([`Kingdom::events`]).
//!
//! Layout used here (all [O]):
//!
//! | Offset | Field |
//! |---|---|
//! | +0 | TreasureKeeper (amounts +4/+0xc, present +0x14/+0x15, save id +0x18) |
//! | +0x1c | SpellCaster (magic, not ported) |
//! | +0xf4 | color (u32, default 0xffffffff) |
//! | +0xf8 | KingdomDescriptor: +0xfc name tag, +0x100 human player |
//! | +0x4053c..+0x40548 | `defflagcosts`, 4 f32 (flag costs, targets part) |
//! | +0x4054c | reservable money f32 (not set by the constructors; Load sets it) |
//! | +0x40550 | `exist_statue` bool |
//! | +0x40554 / +0x40558 | a count and its limit (default 4; MP: 0x9b40e0), checked by 0x6560e0 [U] |
//! | +0x4055c | `min_duty_money` f32, default 100 (taxes part) |
//! | +0x40560 | `min_collect_money` f32, default 100 (taxes part) |
//! | +0x40564 | income-bonus deadline, game ms, 0 = off |
//! | +0x40568 | income-bonus percent f32 |

use m2_sdl::{Node, Value};
use m2_sim::num::{st, trunc0};

use super::sdl;
use super::treasure::{self, Keeper, Kind, NegativeValue, Treasure};

/// Event sent by Kingdom Set/Add: `{Kingdom*, kind, f32 new value, f32 delta}`.
pub const EV_TREASURY_CHANGED: u32 = 0x6ad07f;
/// Event sent by `Kingdoms` after a kingdom is created or loaded.
pub const EV_KINGDOM_CREATED: u32 = 0x6ad079;
/// Constructor default of `min_duty_money` (+0x4055c), 0x656de0.
pub const DEFAULT_MIN_DUTY_MONEY: f32 = 100.0;
/// Constructor default of `min_collect_money` (+0x40560), 0x656de0.
pub const DEFAULT_MIN_COLLECT_MONEY: f32 = 100.0;
/// Default caption of the HUD's `COUNTER_taxer_cap` (game_window.xml
/// ENTITY_CARD/PANEL_taxing: `25$` of `25$,50$,75$,100$,150$,250$,500$,750$,1000$`).
/// The counter's listener 0x5d9430 parses its caption with atof and applies
/// ChangeMinDutyMoneyUserAction (0x6561c0 -> 0x657370) to the local
/// kingdom, so the first time the counter syncs its caption the kingdom's
/// `min_duty_money` becomes 25 [O; R run 7804: 100 -> 25 at 9.2 s].
pub const HUD_TAXER_CAP: f32 = 25.0;
/// Default caption of `COUNTER_building_cap` (`10$` of `10$..1000$`), applied
/// as ChangeMinCollectMoneyUserAction (0x656270 -> 0x6573a0) [O; R run 7804].
pub const HUD_BUILDING_CAP: f32 = 10.0;
/// Constructor default of the color (+0xf4).
pub const DEFAULT_COLOR: u32 = 0xffff_ffff;
/// Constructor default of the limit at +0x40558 (multiplayer uses 0x9b40e0).
pub const DEFAULT_LIMIT: i32 = 4;
/// Relation value of a kingdom with itself (constant object 0x9b9a50, value 3),
/// returned by the diplomacy lookup 0x557310 when both sides are the same kingdom.
pub const RELATION_SELF: i32 = 3;
/// Relation value the kill reward asks for (0x43a220 passes 1). In the shipped
/// campaign the player and the enemy kingdom have relation 1 and the neutral
/// kingdom 0 with both, so 1 reads as "at war" [I].
pub const RELATION_WAR: i32 = 1;

/// One 0x6ad07f event.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct TreasuryEvent {
    pub kind: Kind,
    /// The amount read back after the store.
    pub value: f32,
    /// Set: `f32(new - old)`; Add: the added amount as passed.
    pub delta: f32,
}

/// `Game::Kingdom`, treasury part.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Kingdom {
    /// KingdomDescriptor name tag (+0xfc), e.g. "player_kingdom".
    pub name: String,
    /// KingdomDescriptor human-player flag (+0x100).
    pub human: bool,
    /// +0xf4.
    pub color: u32,
    /// The treasury (TreasureKeeper at +0).
    pub treasure: Treasure,
    /// Save-game id of the treasury keeper (`"id"` in `kingdomtreasure`); castle
    /// cash machines refer to it by `accountid`.
    pub treasure_id: Option<i64>,
    /// +0x4054c: money not reserved by pending user actions.
    pub reservable: f32,
    /// `defflagcosts` (+0x4053c..+0x40548).
    pub flag_costs: [f32; 4],
    /// `exist_statue` (+0x40550).
    pub exist_statue: bool,
    /// `min_duty_money` (+0x4055c).
    pub min_duty_money: f32,
    /// `min_collect_money` (+0x40560).
    pub min_collect_money: f32,
    /// Income bonus deadline in game ms (+0x40564); 0 = no bonus.
    pub bonus_deadline: i64,
    /// The HUD's tax counters have pushed their captions into this kingdom
    /// (see [`HUD_TAXER_CAP`]); not a game field but GUI state: the game's
    /// counters are new with every game window (MainGameWindow ctor 0x6247e0
    /// -> EntityCardPanel 0x5d9d70), so after a load they sync again; not
    /// saved.
    #[serde(skip)]
    pub caps_synced: bool,
    /// Income bonus percent (+0x40568).
    pub bonus_percent: f32,
    /// 0x6ad07f events sent by [`Keeper::set`] / [`Keeper::add`], oldest first.
    pub events: Vec<TreasuryEvent>,
}

impl Kingdom {
    /// The default constructor 0x656de0 (used by the `kingdoms` loader) with a
    /// name: both treasure kinds present with 0, color 0xffffffff, duty and
    /// collect minimums 100, no bonus. The game leaves +0x4054c unset until
    /// Load; it starts at 0 here.
    pub fn new(name: &str, human: bool) -> Self {
        Kingdom {
            name: name.to_string(),
            human,
            color: DEFAULT_COLOR,
            treasure: Treasure::zero(),
            treasure_id: None,
            reservable: 0.0,
            flag_costs: [0.0; 4],
            exist_statue: false,
            min_duty_money: DEFAULT_MIN_DUTY_MONEY,
            min_collect_money: DEFAULT_MIN_COLLECT_MONEY,
            bonus_deadline: 0,
            bonus_percent: 0.0,
            caps_synced: false,
            events: Vec::new(),
        }
    }

    /// The HUD tax counters' first sync (0x7b3d40 -> 0x7b3820 -> listener
    /// 0x5d9430): their default captions become the kingdom's duty and
    /// collect minimums, once. Returns whether it applied.
    pub fn sync_hud_caps(&mut self) -> bool {
        if self.caps_synced {
            return false;
        }
        self.min_duty_money = HUD_TAXER_CAP;
        self.min_collect_money = HUD_BUILDING_CAP;
        self.caps_synced = true;
        true
    }

    /// Treasury money.
    pub fn money(&self) -> f32 {
        self.treasure.get(Kind::Money)
    }

    /// `GetReservable(kind)` 0x6560a0: +0x4054c for money, 0 for any other kind.
    pub fn reservable(&self, kind: Kind) -> f32 {
        if kind == Kind::Money {
            self.reservable
        } else {
            0.0
        }
    }

    /// `AddReservable(kind, d)` 0x656080: `f32(d + reservable)`; the kind
    /// argument is not looked at.
    pub fn add_reservable(&mut self, _kind: Kind, d: f32) {
        self.reservable = st(d as f64 + self.reservable as f64);
    }

    /// `SetIncomeBonus(percent, secs)` 0x656860: deadline =
    /// `now - trunc(secs * f32(-1000))` (fistp with chop), percent stored.
    /// Callers: console atom `m2CheatMoneyGenaratorMulti` (0x7250b0: kingdom
    /// name, percent, seconds) and a spell effect 0x47f400 (percent at
    /// spell+0xfc, seconds at spell+0xc4, only when both exceed 1.19e-7).
    pub fn set_income_bonus(&mut self, percent: f32, secs: f32, now: i64) {
        self.bonus_deadline = now - trunc0(secs as f64 * -1000.0);
        self.bonus_percent = percent;
    }

    /// `GetIncomeBonus()` 0x656820. Side effect: an expired deadline
    /// (`now >= deadline`, unsigned 32-bit compare in the game) is cleared.
    /// Returns the percent while the deadline runs, else 0.
    pub fn income_bonus(&mut self, now: i64) -> f32 {
        if self.bonus_deadline != 0 && now >= self.bonus_deadline {
            self.bonus_deadline = 0;
        }
        if self.bonus_deadline == 0 {
            0.0
        } else {
            self.bonus_percent
        }
    }

    /// Take the logged 0x6ad07f events.
    pub fn drain_events(&mut self) -> Vec<TreasuryEvent> {
        std::mem::take(&mut self.events)
    }

    /// `Kingdom::Load` 0x6568b0 over one `{kingdom ...}` block. Tokens are read
    /// in file order:
    /// * `name` (tag);
    /// * `kingdomtreasure`: the keeper body (amounts only, plain setter
    ///   0x4b1070, no event), then `reservable = f32(money)`; when
    ///   `Multiplayer::CanSetupMultiplayerOptions()` the start gold
    ///   (`mp_start_gold`, the game's 0x9b40e4) is applied through the
    ///   kingdom's own Set (so it updates the reservable money and logs an event);
    /// * `color` (read as unsigned long: `-9655297` is 0xff6cabff);
    /// * `kingdomdescriptor` (`{kingdomdescriptor "name"} {humanplayer 1}`);
    /// * `defflagcosts` (4 floats), `exist_statue`, `min_duty_money`,
    ///   `min_collect_money`;
    /// * `moneypercenttime` (seconds left; deadline = `now - trunc(s * -1000)`)
    ///   and `moneypercent` (save games);
    /// * `spellbook` (SpellCaster, not ported).
    pub fn load(n: &Node, ctx: &LoadContext) -> Result<Kingdom, NegativeValue> {
        let mut k = Kingdom::new("", false);
        for c in n.children() {
            let tok = c.name.to_ascii_lowercase();
            match tok.as_str() {
                "name" => k.name = sdl::str_at(c, 0).unwrap_or_default(),
                "kingdomtreasure" => {
                    treasure::load_values(&mut k.treasure, c)?;
                    k.treasure_id = keeper_save_id(c);
                    k.reservable = k.treasure.get(Kind::Money);
                    if let Some(g) = ctx.mp_start_gold {
                        k.set(Kind::Money, g)?;
                    }
                }
                "color" => {
                    if let Some(v) = sdl::i64_at(c, 0) {
                        k.color = v as u32;
                    }
                }
                "kingdomdescriptor" => {
                    if let Some(d) = sdl::child(c, "kingdomdescriptor") {
                        k.name = sdl::str_at(d, 0).unwrap_or_default();
                    }
                    if let Some(h) = sdl::i64_of(c, "humanplayer") {
                        k.human = h != 0;
                    }
                }
                "defflagcosts" => {
                    for i in 0..4 {
                        if let Some(v) = sdl::f32_at(c, i) {
                            k.flag_costs[i] = v;
                        }
                    }
                }
                "exist_statue" => k.exist_statue = sdl::i64_at(c, 0).unwrap_or(0) != 0,
                "min_duty_money" => k.min_duty_money = sdl::f32_at(c, 0).unwrap_or(k.min_duty_money),
                "min_collect_money" => k.min_collect_money = sdl::f32_at(c, 0).unwrap_or(k.min_collect_money),
                "moneypercenttime" => {
                    let secs = sdl::f32_at(c, 0).unwrap_or(0.0);
                    k.bonus_deadline = ctx.now - trunc0(secs as f64 * -1000.0);
                }
                "moneypercent" => k.bonus_percent = sdl::f32_at(c, 0).unwrap_or(0.0),
                _ => {}
            }
        }
        Ok(k)
    }
}

/// The `"id" N` pair of a flat keeper body.
fn keeper_save_id(n: &Node) -> Option<i64> {
    let vals: Vec<&Value> = n.values().collect();
    vals.windows(2).find(|w| w[0].as_str() == Some("id")).and_then(|w| w[1].as_i64())
}

/// Inputs of a load that come from outside the file.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LoadContext {
    /// Current game time (ms), for `moneypercenttime`.
    pub now: i64,
    /// Multiplayer start gold (0x9b40e4) when the game sets up multiplayer options.
    pub mp_start_gold: Option<f32>,
}

impl Keeper for Kingdom {
    fn treasure(&self) -> &Treasure {
        &self.treasure
    }
    fn treasure_mut(&mut self) -> &mut Treasure {
        &mut self.treasure
    }

    /// `Kingdom::Set` 0x656320: `reservable = f32((v - old) + reservable)`
    /// (difference unrounded), then the plain Set (stores, then fails on a
    /// negative value: the reservable money is already changed and no event is
    /// sent), then event `{kind, readback, f32(v - old)}`. Any kind, not only money.
    fn set(&mut self, k: Kind, v: f32) -> Result<(), NegativeValue> {
        let old = self.treasure.get(k);
        let delta = v as f64 - old as f64;
        self.reservable = st(delta + self.reservable as f64);
        self.treasure.set_raw(k, v)?;
        let value = self.treasure.get(k);
        self.events.push(TreasuryEvent { kind: k, value, delta: st(delta) });
        Ok(())
    }

    /// `Kingdom::Add` 0x6563a0: `reservable = f32(d + reservable)`, plain Add
    /// (`f32(old + d)`, fails after storing a negative result), event
    /// `{kind, readback, d}`.
    fn add(&mut self, k: Kind, d: f32) -> Result<(), NegativeValue> {
        self.reservable = st(d as f64 + self.reservable as f64);
        self.treasure.add_raw(k, d)?;
        let value = self.treasure.get(k);
        self.events.push(TreasuryEvent { kind: k, value, delta: d });
        Ok(())
    }
}

/// A gold reservation held by a multiplayer user action while it waits to be
/// executed (`Game::Flags::ChangeOrderAction` 0x596080/0x5962b0,
/// `Game::Ui::InventUserAction` 0x634d20/0x635000, `MakeUpgradeAction`
/// 0x635a70/0x635bd0, `RecruitHeroUserAction` 0x636300/0x636560,
/// `UpgradeUnitActionUserAction` 0x635d30/0x636c40). Layout: +0 reserved
/// f32, +4 kind, +0xc kingdom tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Reservation {
    pub reserved: f32,
    pub kind: Kind,
    pub kingdom: String,
}

impl Reservation {
    pub fn new(kind: Kind, kingdom: &str) -> Self {
        Reservation { reserved: 0.0, kind, kingdom: kingdom.to_string() }
    }

    /// `CanReserve` 0x477bb0 / 0x477d30: false only when
    /// `reservable(kind) < amount` (NaN passes).
    pub fn can_reserve(&self, k: &Kingdom, amount: f32) -> bool {
        !(k.reservable(self.kind) < amount)
    }

    /// `Reserve` 0x477be0 / 0x477cd0: when `amount <= reservable(kind)` (or
    /// unordered) the reservation keeps `amount` and the kingdom's reservable
    /// money drops by it; otherwise the reservation is set to 0. The treasury
    /// itself does not change.
    pub fn reserve(&mut self, k: &mut Kingdom, amount: f32) -> bool {
        if amount > k.reservable(self.kind) {
            self.reserved = 0.0;
            return false;
        }
        self.reserved = amount;
        k.add_reservable(self.kind, -amount);
        true
    }

    /// `Release` 0x477d80 (also 0x477dc0 / 0x477e40, which look the kingdom
    /// up first): for the reservation's own kingdom and unless
    /// `|reserved| < f32(1e-5)`, the amount goes back to the reservable money
    /// and the reservation becomes 0.
    pub fn release(&mut self, k: &mut Kingdom) {
        if k.name != self.kingdom {
            return;
        }
        if (self.reserved.abs() as f64) < (1e-5f32 as f64) {
            return;
        }
        k.add_reservable(self.kind, self.reserved);
        self.reserved = 0.0;
    }
}

/// Lookup failures of `Game::Kingdoms` (and of the console commands).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum KingdomsError {
    /// `Kingdoms::EDublicateKingdom` (0x654660), raised by the add 0x6553a0.
    #[error("duplicate kingdom {0}")]
    Duplicate(String),
    /// `Kingdoms::EKingdomNotFound` (0x654700); the console prints "Kingdom not found".
    #[error("kingdom {0} not found")]
    NotFound(String),
    /// `Kingdoms::EIndexOutOfRange` (0x6547a0).
    #[error("kingdom index {0} out of range")]
    IndexOutOfRange(usize),
    /// Console: "Unknown treasure" (0x4b1e20 returned 2).
    #[error("unknown treasure {0}")]
    UnknownTreasure(String),
    #[error(transparent)]
    Negative(#[from] NegativeValue),
}

/// `Game::Kingdoms` (scene extender, static info 0xacfeec): the kingdoms in
/// creation order (vector at +0x18..+0x1c).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Kingdoms {
    pub list: Vec<Kingdom>,
}

impl Kingdoms {
    /// The mission/save `{"kingdoms" {kingdom ...} ...}` block (reader
    /// 0x6554f0): one kingdom per `kingdom` child, in file order, each read by
    /// [`Kingdom::load`]. This path does not check for duplicate names.
    pub fn load(n: &Node, ctx: &LoadContext) -> Result<Kingdoms, NegativeValue> {
        let mut list = Vec::new();
        for c in sdl::children(n, "kingdom") {
            list.push(Kingdom::load(c, ctx)?);
        }
        Ok(Kingdoms { list })
    }

    /// The top-level `kingdoms` node of a mission file, if any.
    pub fn find_block(nodes: &[Node]) -> Option<&Node> {
        nodes.iter().find(|n| n.name.eq_ignore_ascii_case("kingdoms"))
    }

    /// Add 0x6553a0 (editor/DDA path): fails with `EDublicateKingdom` when the
    /// name is taken; otherwise appends (the game then sends 0x6ad079).
    pub fn add(&mut self, k: Kingdom) -> Result<usize, KingdomsError> {
        if self.find(&k.name).is_some() {
            return Err(KingdomsError::Duplicate(k.name));
        }
        self.list.push(k);
        Ok(self.list.len() - 1)
    }

    /// Lookup by name tag (0x654b60 by tag, 0x654bb0 by string): linear,
    /// first match. Exact comparison [I].
    pub fn find(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|k| k.name == name)
    }

    /// Lookup that raises `EKingdomNotFound`.
    pub fn get_by_name(&mut self, name: &str) -> Result<&mut Kingdom, KingdomsError> {
        match self.find(name) {
            Some(i) => Ok(&mut self.list[i]),
            None => Err(KingdomsError::NotFound(name.to_string())),
        }
    }

    /// Index access that raises `EIndexOutOfRange`.
    pub fn get(&self, i: usize) -> Result<&Kingdom, KingdomsError> {
        self.list.get(i).ok_or(KingdomsError::IndexOutOfRange(i))
    }
}

/// Console `m2SetKingdomTreasure kingdom treasure value` (atom 0x55cc20 →
/// 0x5587c0) and `m2SetKingdomGold kingdom value` (0x55cd20 → 0x558840, name
/// "money"): both queue a `SetKingdomTreasureUserAction` through
/// `Game::ApplyUserAction` (synced in multiplayer). Its execution 0x55bb00
/// finds the kingdom (else warning "Kingdom not found"), maps the treasure
/// name (else "Unknown treasure"), sets the kind's present flag and calls the
/// kingdom's Set (so the reservable money follows and an event is sent).
pub fn set_kingdom_treasure(
    ks: &mut Kingdoms,
    kingdom: &str,
    treasure_name: &str,
    value: f32,
) -> Result<(), KingdomsError> {
    let k = ks.get_by_name(kingdom)?;
    let kind = Kind::from_name(treasure_name).ok_or_else(|| KingdomsError::UnknownTreasure(treasure_name.to_string()))?;
    k.treasure.set_present(kind, true);
    k.set(kind, value)?;
    Ok(())
}

/// Console `m2GetKingdomTreasure kingdom treasure` (0x558cb0): the amount.
pub fn get_kingdom_treasure(ks: &Kingdoms, kingdom: &str, treasure_name: &str) -> Result<f32, KingdomsError> {
    let i = ks.find(kingdom).ok_or_else(|| KingdomsError::NotFound(kingdom.to_string()))?;
    let kind = Kind::from_name(treasure_name).ok_or_else(|| KingdomsError::UnknownTreasure(treasure_name.to_string()))?;
    Ok(ks.list[i].treasure.get(kind))
}

#[cfg(test)]
mod tests {
    use super::super::sdl::parse;
    use super::super::treasure::pay;
    use super::*;

    const KINGDOMS: &[u8] = br#"{"kingdoms"
	{kingdom {kingdomdescriptor {kingdomdescriptor "player_kingdom"}
			{humanplayer 1}
		}
		{kingdomtreasure "money" 3000 "wood" 0 "id" 1}
		{color -9655297}
		{"defflagcosts"
			0 0 0 0}
		{exist_statue 0}
		{min_duty_money 100}
		{min_collect_money 100}
	}
	{kingdom {kingdomdescriptor {kingdomdescriptor "enemy"}
			{humanplayer 0}
		}
		{kingdomtreasure "money" 0 "wood" 0 "id" 2}
		{color -40098}
		{min_duty_money 150}
		{moneypercenttime 2.5}
		{moneypercent 50}
	}
}"#;

    #[test]
    fn hud_caps_sync_once() {
        let mut k = Kingdom::new("player", true);
        assert_eq!((k.min_duty_money, k.min_collect_money), (100.0, 100.0));
        assert!(k.sync_hud_caps());
        assert_eq!((k.min_duty_money, k.min_collect_money), (25.0, 10.0));
        k.min_duty_money = 500.0;
        assert!(!k.sync_hud_caps());
        assert_eq!(k.min_duty_money, 500.0);
    }

    #[test]
    fn set_and_add_keep_the_reservable_total() {
        let mut k = Kingdom::new("player", true);
        k.set(Kind::Money, 3000.0).unwrap();
        assert_eq!((k.money(), k.reservable), (3000.0, 3000.0));
        k.add(Kind::Money, -500.0).unwrap();
        assert_eq!((k.money(), k.reservable), (2500.0, 2500.0));
        k.set(Kind::Money, 2500.5).unwrap();
        assert_eq!(k.reservable, 2500.5);
        let ev = k.drain_events();
        assert_eq!(ev.len(), 3);
        assert_eq!(ev[0], TreasuryEvent { kind: Kind::Money, value: 3000.0, delta: 3000.0 });
        assert_eq!(ev[1], TreasuryEvent { kind: Kind::Money, value: 2500.0, delta: -500.0 });
        assert_eq!(ev[2].delta, 0.5);
    }

    #[test]
    fn f32_rounding_of_both_stores() {
        let mut k = Kingdom::new("p", true);
        k.set(Kind::Money, 16_777_216.0).unwrap();
        // 2^24 + 1 is not an f32: both the amount and the running total stay.
        k.add(Kind::Money, 1.0).unwrap();
        assert_eq!((k.money(), k.reservable), (16_777_216.0, 16_777_216.0));
        assert_eq!(k.events.last().unwrap().delta, 1.0);
        // Set computes the difference unrounded: 0.1f - 0 = 0.100000001490116...
        let mut k = Kingdom::new("p", true);
        k.reservable = 1.0;
        k.set(Kind::Money, 0.1).unwrap();
        assert_eq!(k.reservable, st(1.0 + 0.1f32 as f64));
    }

    #[test]
    fn negative_store_changes_the_total_but_sends_nothing() {
        let mut k = Kingdom::new("p", true);
        k.set(Kind::Money, 100.0).unwrap();
        k.drain_events();
        assert_eq!(k.add(Kind::Money, -150.0), Err(NegativeValue(-50.0)));
        assert_eq!((k.money(), k.reservable), (-50.0, -50.0));
        assert!(k.events.is_empty());
    }

    #[test]
    fn paying_from_a_kingdom_uses_its_add() {
        let mut k = Kingdom::new("p", true);
        k.set(Kind::Money, 1000.0).unwrap();
        assert_eq!(pay(&mut k, &Treasure::money(250.0), None, true), Ok(true));
        assert_eq!((k.money(), k.reservable), (750.0, 750.0));
    }

    #[test]
    fn reservations() {
        let mut k = Kingdom::new("p", true);
        k.set(Kind::Money, 1000.0).unwrap();
        let mut r = Reservation::new(Kind::Money, "p");
        assert!(r.can_reserve(&k, 1000.0));
        assert!(!r.can_reserve(&k, 1000.5));
        assert!(r.reserve(&mut k, 600.0));
        assert_eq!((r.reserved, k.reservable, k.money()), (600.0, 400.0, 1000.0));
        let mut r2 = Reservation::new(Kind::Money, "p");
        assert!(!r2.reserve(&mut k, 401.0));
        assert_eq!((r2.reserved, k.reservable), (0.0, 400.0));
        // Another kingdom's reservation is not released here.
        let mut other = Reservation { reserved: 50.0, kind: Kind::Money, kingdom: "q".into() };
        other.release(&mut k);
        assert_eq!((other.reserved, k.reservable), (50.0, 400.0));
        r.release(&mut k);
        assert_eq!((r.reserved, k.reservable), (0.0, 1000.0));
        // Wood: nothing is reservable, a 0 reservation succeeds.
        let mut w = Reservation::new(Kind::Wood, "p");
        assert!(!w.can_reserve(&k, 1.0));
        assert!(w.reserve(&mut k, 0.0));
        // Tiny amounts are not given back.
        let mut tiny = Reservation { reserved: 5e-6, kind: Kind::Money, kingdom: "p".into() };
        tiny.release(&mut k);
        assert_eq!(tiny.reserved, 5e-6);
    }

    #[test]
    fn income_bonus_deadline() {
        let mut k = Kingdom::new("p", true);
        k.set_income_bonus(50.0, 2.5, 1000);
        assert_eq!(k.bonus_deadline, 3500);
        assert_eq!(k.income_bonus(3499), 50.0);
        assert_eq!(k.income_bonus(3500), 0.0);
        assert_eq!(k.bonus_deadline, 0);
        // f32(0.0015) * -1000 = -1.50000004...: truncated to -1.
        k.set_income_bonus(10.0, 0.0015, 1000);
        assert_eq!(k.bonus_deadline, 1001);
        k.set_income_bonus(10.0, 0.0, 1000);
        // A zero time leaves the deadline at `now`, which expires at once.
        assert_eq!(k.income_bonus(1000), 0.0);
    }

    #[test]
    fn mission_block() {
        let nodes = parse(KINGDOMS).unwrap();
        let block = Kingdoms::find_block(&nodes).unwrap();
        let ks = Kingdoms::load(block, &LoadContext { now: 10_000, mp_start_gold: None }).unwrap();
        assert_eq!(ks.list.len(), 2);
        let p = &ks.list[0];
        assert_eq!((p.name.as_str(), p.human, p.money(), p.reservable), ("player_kingdom", true, 3000.0, 3000.0));
        assert_eq!(p.treasure_id, Some(1));
        assert_eq!(p.color, 0xff6c_abff);
        assert!(p.events.is_empty());
        let e = &ks.list[1];
        assert_eq!((e.name.as_str(), e.human, e.money()), ("enemy", false, 0.0));
        assert_eq!((e.min_duty_money, e.min_collect_money), (150.0, 100.0));
        assert_eq!((e.bonus_deadline, e.bonus_percent), (12_500, 50.0));
        // Multiplayer start gold goes through Set.
        let ks = Kingdoms::load(block, &LoadContext { now: 0, mp_start_gold: Some(1500.0) }).unwrap();
        let p = &ks.list[0];
        assert_eq!((p.money(), p.reservable), (1500.0, 1500.0));
        assert_eq!(p.events, vec![TreasuryEvent { kind: Kind::Money, value: 1500.0, delta: -1500.0 }]);
    }

    #[test]
    fn kingdoms_lookups_and_console() {
        let mut ks = Kingdoms::default();
        assert_eq!(ks.add(Kingdom::new("a", true)), Ok(0));
        assert_eq!(ks.add(Kingdom::new("b", false)), Ok(1));
        assert_eq!(ks.add(Kingdom::new("a", false)), Err(KingdomsError::Duplicate("a".into())));
        assert_eq!(ks.get(2).unwrap_err(), KingdomsError::IndexOutOfRange(2));
        set_kingdom_treasure(&mut ks, "b", "money", 123.5).unwrap();
        assert_eq!(get_kingdom_treasure(&ks, "b", "money"), Ok(123.5));
        assert_eq!(ks.list[1].reservable, 123.5);
        assert_eq!(set_kingdom_treasure(&mut ks, "c", "money", 1.0), Err(KingdomsError::NotFound("c".into())));
        assert_eq!(set_kingdom_treasure(&mut ks, "a", "gold", 1.0), Err(KingdomsError::UnknownTreasure("gold".into())));
        // The present flag is switched on before the store.
        ks.list[0].treasure.set_present(Kind::Wood, false);
        set_kingdom_treasure(&mut ks, "a", "wood", 5.0).unwrap();
        assert!(ks.list[0].treasure.has(Kind::Wood));
    }

    fn game_dir() -> Option<std::path::PathBuf> {
        let p = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        let p = std::path::PathBuf::from(p);
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }

    /// Every mission file's `kingdoms` block loads; known start treasuries.
    #[test]
    fn install_mission_kingdoms() {
        let Some(dir) = game_dir() else {
            eprintln!("install not found, skipped (set M2_GAME)");
            return;
        };
        let vfs = m2_vfs::Vfs::mount_install(&dir, m2_vfs::Edition::Expansion(3)).unwrap();
        let mut files = 0;
        let mut kingdoms = 0;
        let mut humans = 0;
        let ctx = LoadContext::default();
        for name in vfs.names().into_iter().filter(|n| n.ends_with(".mi")) {
            let nodes = parse(&vfs.read(name).unwrap()).unwrap();
            let Some(block) = Kingdoms::find_block(&nodes) else { continue };
            let ks = Kingdoms::load(block, &ctx).unwrap();
            files += 1;
            kingdoms += ks.list.len();
            for k in &ks.list {
                assert!(!k.name.is_empty(), "{name}");
                assert!(k.money() >= 0.0, "{name}");
                assert_eq!(k.reservable, k.money(), "{name}");
                assert!(k.treasure.has(Kind::Money));
            }
            humans += ks.list.iter().filter(|k| k.human).count();
            let get = |n: &str| ks.list.iter().find(|k| k.name == n).map(|k| k.money());
            if name.ends_with("12_trade_posts/12_tradepost.mi") {
                assert_eq!(ks.list.len(), 3);
                assert_eq!(get("player_kingdom"), Some(3000.0));
                assert_eq!(get("enemy"), Some(0.0));
                assert_eq!(get("neutral"), Some(600.0));
                assert_eq!(ks.list[0].treasure_id, Some(1));
            }
            if name.ends_with("11_tutorial/11_tutorial.mi") {
                assert_eq!(get("player"), Some(2000.0));
                assert_eq!(get("enemy"), Some(0.0));
            }
        }
        eprintln!("mission files with kingdoms: {files}, kingdoms: {kingdoms}, human: {humans}");
        assert!(files > 20);
        assert!(humans >= files);
    }
}
