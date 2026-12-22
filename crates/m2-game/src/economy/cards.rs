//! Unit purses: `Game::Utils::CashCard` (vtable 0x88c2d0, 0x3c bytes) and the
//! money side of the `Game::Unit` extender (extender vtable 0x8bf1f8, object
//! 0x60 bytes, constructor 0x716590).
//!
//! A unit carries up to two cards, the tax card (Unit +0x44) and the personal
//! card (Unit +0x48). A card is a TreasureKeeper plus rules: may a cash machine
//! take the card's money (`CanGetFromCard`), may a machine pay into it
//! (`CanPutToCard`), at which amount does the unit go to pay duty
//! (`SatietyBarrier`), and which classes the card has for a building's
//! acceptable-card lists (`Classes`).
//!
//! Every gold gain that goes through the unit ([`Unit::add_money`], 0x718280)
//! is split half and half between the two cards. Purchases are paid from the
//! personal card; duty is paid from the tax card (see `duty`).

use m2_sdl::{Node, Value};

use super::sdl;
use super::treasure::{self, Keeper, Kind, NegativeValue, TakeKind, Treasure};

/// Card type (CashCard +4). Names "tax"/"personal" from the table at 0x9b4bfc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardType {
    /// "tax", index 0: a unit's `TaxCashCard`, a building's tax account.
    Tax = 0,
    /// "personal", index 1: a unit's `PersonalCashCard`, a building's personal account.
    Personal = 1,
}

impl CardType {
    /// Both types in index order.
    pub const ALL: [CardType; 2] = [CardType::Tax, CardType::Personal];

    /// The type's name (0x4aa310, table 0x9b4bfc).
    pub fn name(self) -> &'static str {
        match self {
            CardType::Tax => "tax",
            CardType::Personal => "personal",
        }
    }

    /// Name to type (0x4aaaa0: a `std::map` built from the name table, exact match).
    pub fn from_name(s: &str) -> Option<CardType> {
        match s {
            "tax" => Some(CardType::Tax),
            "personal" => Some(CardType::Personal),
            _ => None,
        }
    }

    /// [`CardType::from_name`] on a block head as written in data (`Tax`,
    /// `Personal`): the reader hands heads over lowercased.
    pub fn from_head(s: &str) -> Option<CardType> {
        Self::from_name(&s.to_ascii_lowercase())
    }

    /// Index 0 or 1.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// A unit's cash card (`Game::Utils::CashCard`).
#[derive(Debug, Clone, PartialEq)]
pub struct CashCard {
    /// +4 card type.
    pub ty: CardType,
    /// +8 `CanGetFromCard`: a cash machine may take this card's money (duty payment, 0x4319f0).
    pub can_get: bool,
    /// +9 `CanPutToCard`: a cash machine may pay into this card (tax collection, 0x431a30).
    pub can_put: bool,
    /// +0xc `SatietyBarrier`: tax-card money at which a unit that is not a taxer goes to pay duty (0x516620).
    pub satiety_barrier: f32,
    /// +0x10 `Classes` (vector of tags), matched against a machine's acceptable list (0x431990).
    pub classes: Vec<String>,
    /// +0x20 the card's TreasureKeeper: money present, wood not.
    pub treasure: Treasure,
}

impl CashCard {
    /// Constructor 0x4aa500(type, barrier): no flags, no classes, money present with 0.
    pub fn new(ty: CardType, satiety_barrier: f32) -> Self {
        Self::with_flags(ty, satiety_barrier, false, false)
    }

    /// Constructor 0x4aa5a0(type, barrier, can_get, can_put).
    pub fn with_flags(ty: CardType, satiety_barrier: f32, can_get: bool, can_put: bool) -> Self {
        let mut t = Treasure::empty();
        t.set_present(Kind::Money, true);
        CashCard { ty, can_get, can_put, satiety_barrier, classes: Vec::new(), treasure: t }
    }

    /// The card's money (0x4b1120 on the keeper at +0x20).
    pub fn money(&self) -> f32 {
        self.treasure.get(Kind::Money)
    }

    /// `CashCard::Load` 0x4aa750. Children, heads compared lowercased:
    /// `cangetfromcard` and `canputtocard` set their flag by being present
    /// (they are never cleared), `satietybarrier` reads an f32, `classes`
    /// replaces the class list with the node's values (an empty string stands
    /// for the empty tag), `treasurekeeper` loads the keeper (0x4b1f60).
    pub fn load(&mut self, n: &Node) -> Result<(), NegativeValue> {
        for c in n.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "cangetfromcard" => self.can_get = true,
                "canputtocard" => self.can_put = true,
                "satietybarrier" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        self.satiety_barrier = v;
                    }
                }
                "classes" => self.classes = sdl::strings(c),
                "treasurekeeper" => treasure::load_values(&mut self.treasure, c)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// A card as the Unit reader builds it (0x717b40): [`CashCard::new`]`(ty, 0)`,
    /// then [`CashCard::load`]. The result replaces any card loaded before.
    pub fn read(ty: CardType, n: &Node) -> Result<Self, NegativeValue> {
        let mut c = CashCard::new(ty, 0.0);
        c.load(n)?;
        Ok(c)
    }
}

/// "Cannot find tax/personal cash card" (Unit.cpp asserts at 0x717ec0, 0x717fa0,
/// 0x718080, 0x718160).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("cannot find {} cash card", .0.name())]
pub struct MissingCard(pub CardType);

/// Errors of the data loaders in this crate.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Vfs(#[from] m2_vfs::VfsError),
    #[error(transparent)]
    Parse(#[from] m2_sdl::ParseError),
    #[error(transparent)]
    Def(#[from] m2_def::DefError),
    #[error(transparent)]
    Negative(#[from] NegativeValue),
}

/// `sos` default stored by the Unit constructor 0x716590 (0x3f400000).
pub const DEFAULT_SOS: f32 = 0.75;

/// The money side of `Game::Unit`, with the other flags its reader fills.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// +0x20 `in_building` / `inbuilding` (default false).
    pub in_building: bool,
    /// +0x21 `can_interact` (default true).
    pub can_interact: bool,
    /// +0x24 `sos`: chance to answer a call for help from a building that is not the unit's guild (0x4b6980).
    pub sos: f32,
    /// +0x28 `lord_id`: set for heroes that belong to a lord; such a unit pays duty only at a Hall of Lords.
    pub lord_id: String,
    /// +0x44 `TaxCashCard`.
    pub tax: Option<CashCard>,
    /// +0x48 `PersonalCashCard`.
    pub personal: Option<CashCard>,
}

impl Default for Unit {
    fn default() -> Self {
        Unit { in_building: false, can_interact: true, sos: DEFAULT_SOS, lord_id: String::new(), tax: None, personal: None }
    }
}

fn bool_at(n: &Node, i: usize) -> Option<bool> {
    match n.value(i)? {
        Value::Int(v) => Some(*v != 0),
        Value::Float(f) => Some(*f != 0.0),
        Value::Word(w) | Value::Str(w) => match w.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
    }
}

impl Unit {
    /// The Unit reader 0x717b40 (keys lowercased). Fields kept here: `in_building`,
    /// `inbuilding`, `can_interact`, `sos` (f32, 0x897954), `lord_id`,
    /// `taxcashcard`, `personalcashcard`. Save-game links (`building`,
    /// `owner_building`, `ownerguild`/`owner_guild`, `last_id`) are ignored here.
    /// Keys not present keep their value, so several `Unit` blocks of one def
    /// apply in order; a card block replaces the whole card.
    pub fn load(&mut self, n: &Node) -> Result<(), NegativeValue> {
        for c in n.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "in_building" | "inbuilding" => {
                    if let Some(b) = bool_at(c, 0) {
                        self.in_building = b;
                    }
                }
                "can_interact" => {
                    if let Some(b) = bool_at(c, 0) {
                        self.can_interact = b;
                    }
                }
                "sos" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        self.sos = v;
                    }
                }
                "lord_id" => {
                    if let Some(s) = sdl::str_at(c, 0) {
                        self.lord_id = s;
                    }
                }
                "taxcashcard" => self.tax = Some(CashCard::read(CardType::Tax, c)?),
                "personalcashcard" => self.personal = Some(CashCard::read(CardType::Personal, c)?),
                _ => {}
            }
        }
        Ok(())
    }

    /// The unit of an entity def: every `Unit` block in file order applied to
    /// one default unit; `None` when the def has no `Unit` block.
    pub fn from_def(def: &m2_def::EntityDef) -> Result<Option<Unit>, NegativeValue> {
        let mut u: Option<Unit> = None;
        for n in def.components("Unit") {
            u.get_or_insert_with(Unit::default).load(n)?;
        }
        Ok(u)
    }

    /// The tax card or the "Cannot find tax cash card" error (0x717ec0 / 0x717fa0).
    pub fn tax_card(&self) -> Result<&CashCard, MissingCard> {
        self.tax.as_ref().ok_or(MissingCard(CardType::Tax))
    }

    /// Mutable [`Unit::tax_card`].
    pub fn tax_card_mut(&mut self) -> Result<&mut CashCard, MissingCard> {
        self.tax.as_mut().ok_or(MissingCard(CardType::Tax))
    }

    /// The personal card or the "Cannot find personal cash card" error (0x718080 / 0x718160).
    pub fn personal_card(&self) -> Result<&CashCard, MissingCard> {
        self.personal.as_ref().ok_or(MissingCard(CardType::Personal))
    }

    /// Mutable [`Unit::personal_card`].
    pub fn personal_card_mut(&mut self) -> Result<&mut CashCard, MissingCard> {
        self.personal.as_mut().ok_or(MissingCard(CardType::Personal))
    }

    /// Money on the personal card (0x718260), the amount shops compare prices with.
    pub fn personal_money(&self) -> Result<f32, MissingCard> {
        self.personal_card().map(CashCard::money)
    }

    /// The card of a type, if the unit has it.
    pub fn card(&self, ty: CardType) -> Option<&CashCard> {
        match ty {
            CardType::Tax => self.tax.as_ref(),
            CardType::Personal => self.personal.as_ref(),
        }
    }

    /// Mutable [`Unit::card`].
    pub fn card_mut(&mut self, ty: CardType) -> Option<&mut CashCard> {
        match ty {
            CardType::Tax => self.tax.as_mut(),
            CardType::Personal => self.personal.as_mut(),
        }
    }

    /// True when `lord_id` is set (0x429208 `!lord_id.empty()`).
    pub fn has_lord(&self) -> bool {
        !self.lord_id.is_empty()
    }

    /// Give gold to the unit (0x718280). With both cards each gets
    /// `f32(amount * 0.5)` through its keeper's Add (tax card first); with one
    /// card that card gets `amount`; with none nothing happens and the result
    /// is false. On success the game also plays the `loot_coin` effect at the
    /// unit's `head_fx_point` (presentation only).
    pub fn add_money(&mut self, amount: f32) -> Result<bool, NegativeValue> {
        match (self.tax.as_mut(), self.personal.as_mut()) {
            (None, None) => Ok(false),
            (Some(t), Some(p)) => {
                // fmul [0x880130] (0.5) then fst dword: one f32 rounding.
                let half = (amount as f64 * 0.5) as f32;
                t.treasure.add(Kind::Money, half)?;
                p.treasure.add(Kind::Money, half)?;
                Ok(true)
            }
            (Some(c), None) | (None, Some(c)) => {
                c.treasure.add(Kind::Money, amount)?;
                Ok(true)
            }
        }
    }

    /// Hand all of both cards to `dst` (0x716400): `dst.Take(card, all kinds, -1)`
    /// for the tax card, then the personal card. False when the unit has no card.
    /// No caller was found in the exe; death and grave code moves the cards itself.
    pub fn give_all_to(&mut self, dst: &mut dyn Keeper) -> Result<bool, NegativeValue> {
        if self.tax.is_none() && self.personal.is_none() {
            return Ok(false);
        }
        if let Some(t) = self.tax.as_mut() {
            treasure::take(dst, &mut t.treasure, TakeKind::All, -1.0)?;
        }
        if let Some(p) = self.personal.as_mut() {
            treasure::take(dst, &mut p.treasure, TakeKind::All, -1.0)?;
        }
        Ok(true)
    }

    /// The `sos` draw (0x4b6980, notify 0x48 "SOS building"): one synced draw
    /// `r = (state >> 8) * 2^-24` stored as f32; the unit answers when
    /// `r < sos` (false for NaN). The game draws only for a call from a building
    /// other than the unit's owner guild; a call from the own guild is always
    /// answered without a draw.
    pub fn sos_draw(&self, rng: &mut m2_sim::num::Lcg) -> bool {
        let r = rng.unit() as f32;
        r < self.sos
    }
}

/// Path of the card class registry.
pub const CASH_CARDS_SET: &str = "set/cash_cards.set";

/// The class names in `set/cash_cards.set`, in file order. The file is one
/// head-less block of strings (its comment says a new card name only has to
/// be added there). No code in Majesty2.exe, M2Editor.exe or the game dlls
/// refers to it, so it is a data-side registry, not read by the engine.
pub fn parse_cash_cards_set(data: &[u8]) -> Result<Vec<String>, m2_sdl::ParseError> {
    let doc = m2_sdl::parse(data)?;
    let mut out = Vec::new();
    for n in doc.nodes() {
        // `{ "monster" "hero_mage" ...}`: the first string is parsed as the head.
        if !n.name.is_empty() {
            out.push(n.name.clone());
        }
        out.extend(sdl::strings(n));
    }
    Ok(out)
}

/// [`parse_cash_cards_set`] on the install's file.
pub fn load_cash_cards_set(vfs: &m2_vfs::Vfs) -> Result<Vec<String>, LoadError> {
    Ok(parse_cash_cards_set(&vfs.read(CASH_CARDS_SET)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(src: &str) -> Unit {
        let n = &sdl::parse(src.as_bytes()).unwrap()[0];
        let mut u = Unit::default();
        u.load(n).unwrap();
        u
    }

    #[test]
    fn card_reader() {
        let u = unit(
            r#"{"Unit" {sos 0.6}
                {TaxCashCard {CanGetFromCard} {SatietyBarrier 250.0} {Classes "hero_warrior"}}
                {PersonalCashCard {CanGetFromCard} {CanPutToCard} {SatietyBarrier 250} {Classes "a" "b"}}}"#,
        );
        assert_eq!(u.sos, 0.6);
        assert!(u.can_interact && !u.in_building);
        let t = u.tax_card().unwrap();
        assert_eq!((t.ty, t.can_get, t.can_put, t.satiety_barrier), (CardType::Tax, true, false, 250.0));
        assert_eq!(t.classes, vec!["hero_warrior"]);
        assert_eq!(t.treasure, Treasure { value: [0.0, 0.0], present: [true, false] });
        let p = u.personal_card().unwrap();
        assert_eq!((p.ty, p.can_get, p.can_put), (CardType::Personal, true, true));
        assert_eq!(p.classes, vec!["a", "b"]);
    }

    #[test]
    fn caravan_card_money_and_defaults() {
        let u = unit(r#"{"Unit" {TaxCashCard {CanGetFromCard} {CanPutToCard} {SatietyBarrier 0.0} {Classes "citizen_caravan"} {treasurekeeper "money" 100}}}"#);
        assert_eq!(u.sos, DEFAULT_SOS);
        assert_eq!(u.tax_card().unwrap().money(), 100.0);
        assert_eq!(u.personal_card(), Err(MissingCard(CardType::Personal)));
        assert_eq!(MissingCard(CardType::Tax).to_string(), "cannot find tax cash card");
    }

    #[test]
    fn second_card_block_replaces_and_flags_stick() {
        let u = unit(r#"{"Unit" {TaxCashCard {CanPutToCard} {Classes "x"}} {TaxCashCard {SatietyBarrier 5}}}"#);
        let t = u.tax_card().unwrap();
        // A fresh card per block: flags and classes of the first are gone.
        assert!(!t.can_put);
        assert!(t.classes.is_empty());
        assert_eq!(t.satiety_barrier, 5.0);
        let mut c = CashCard::new(CardType::Tax, 1.0);
        c.can_get = true;
        c.load(&sdl::parse(b"{c}").unwrap()[0]).unwrap();
        assert!(c.can_get, "load never clears a flag");
        assert_eq!(c.satiety_barrier, 1.0);
    }

    #[test]
    fn add_money_split() {
        let mut u = unit(r#"{"Unit" {TaxCashCard} {PersonalCashCard}}"#);
        assert!(u.add_money(25.0).unwrap());
        assert_eq!((u.tax.as_ref().unwrap().money(), u.personal_money().unwrap()), (12.5, 12.5));
        // Each card's Add rounds to f32: 16777216 + 1 stays 16777216 (ties to even).
        u.personal.as_mut().unwrap().treasure.value[0] = 16_777_216.0;
        assert!(u.add_money(2.0).unwrap());
        assert_eq!(u.personal_money().unwrap(), 16_777_216.0);
        assert_eq!(u.tax_card().unwrap().money(), 13.5);
        // The smallest subnormal halves to 0 (round to even) on each card.
        let mut v = unit(r#"{"Unit" {TaxCashCard} {PersonalCashCard}}"#);
        v.add_money(f32::from_bits(1)).unwrap();
        assert_eq!(v.personal_money().unwrap(), 0.0);
        // One card takes everything.
        let mut w = unit(r#"{"Unit" {TaxCashCard}}"#);
        w.add_money(7.0).unwrap();
        assert_eq!(w.tax_card().unwrap().money(), 7.0);
        let mut g = unit(r#"{"Unit" {PersonalCashCard}}"#);
        g.add_money(3.0).unwrap();
        assert_eq!(g.personal_money().unwrap(), 3.0);
        let mut none = Unit::default();
        assert!(!none.add_money(5.0).unwrap());
        // Taking more than there is: stored, then the keeper reports it.
        let mut neg = unit(r#"{"Unit" {TaxCashCard} {PersonalCashCard}}"#);
        assert_eq!(neg.add_money(-2.0), Err(NegativeValue(-1.0)));
        assert_eq!(neg.tax_card().unwrap().money(), -1.0);
        assert_eq!(neg.personal_money().unwrap(), 0.0, "personal is not reached after the tax card throws");
    }

    #[test]
    fn give_all() {
        let mut u = unit(r#"{"Unit" {TaxCashCard {treasurekeeper "money" 30}} {PersonalCashCard {treasurekeeper "money" 12.25}}}"#);
        let mut dst = Treasure::zero();
        assert!(u.give_all_to(&mut dst).unwrap());
        assert_eq!(dst.get(Kind::Money), 42.25);
        assert_eq!((u.tax_card().unwrap().money(), u.personal_money().unwrap()), (0.0, 0.0));
        // A receiver without money present takes nothing.
        let mut u2 = unit(r#"{"Unit" {TaxCashCard {treasurekeeper "money" 30}}}"#);
        let mut none = Treasure::empty();
        assert!(u2.give_all_to(&mut none).unwrap());
        assert_eq!(u2.tax_card().unwrap().money(), 30.0);
        assert!(!Unit::default().give_all_to(&mut dst).unwrap());
    }

    #[test]
    fn sos_draw_matches_lcg() {
        let u = Unit { sos: 0.6, ..Unit::default() };
        let mut a = m2_sim::num::Lcg::new(1);
        let mut b = a;
        let r = ((b.next_raw() >> 8) as f32) * 5.9604645e-08;
        assert_eq!(u.sos_draw(&mut a), r < 0.6);
        assert_eq!(a, b);
        // seed 1: state 0xaa98c11e, r = 0x00aa98c1 / 2^24 = 0.6664...
        assert!(!Unit { sos: 0.6, ..Unit::default() }.sos_draw(&mut m2_sim::num::Lcg::new(1)));
        assert!(Unit { sos: 0.75, ..Unit::default() }.sos_draw(&mut m2_sim::num::Lcg::new(1)));
        assert!(!Unit { sos: f32::NAN, ..Unit::default() }.sos_draw(&mut m2_sim::num::Lcg::new(1)));
    }

    #[test]
    fn cash_cards_set_parse() {
        let v = parse_cash_cards_set(b"{\n ; comment\n \"monster\"\n \"hero_mage\"\n\n \"mks_taxer\" }").unwrap();
        assert_eq!(v, vec!["monster", "hero_mage", "mks_taxer"]);
    }

    #[test]
    fn card_type_names() {
        assert_eq!(CardType::from_head("Personal"), Some(CardType::Personal));
        assert_eq!(CardType::from_name("Tax"), None);
        assert_eq!(CardType::ALL.map(CardType::name), ["tax", "personal"]);
    }

    /// Install tests: every def with a `Unit` cash card, and `set/cash_cards.set`.
    mod install {
        use super::super::*;
        use std::collections::BTreeSet;

        fn vfs() -> Option<m2_vfs::Vfs> {
            let p = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
            let path = std::path::Path::new(&p);
            if !path.join("Majesty2.exe").exists() {
                eprintln!("install tests skipped: no game at {p}");
                return None;
            }
            Some(m2_vfs::Vfs::mount_install(path, m2_vfs::Edition::Expansion(3)).expect("mount install"))
        }

        #[test]
        fn unit_cards() {
            let Some(vfs) = vfs() else { return };
            let rep = m2_def::load_all(&vfs).unwrap();
            let mut with_unit = 0;
            let mut with_cards = 0;
            let (mut n_tax, mut n_pers, mut n_both) = (0, 0, 0);
            let mut barriers = BTreeSet::new();
            let mut card_classes = BTreeSet::new();
            let mut start_money = Vec::new();
            let mut sos_set = BTreeSet::new();
            let mut by_name = std::collections::BTreeMap::new();
            for d in &rep.defs {
                let Some(u) = Unit::from_def(d).unwrap() else { continue };
                with_unit += 1;
                if u.tax.is_none() && u.personal.is_none() {
                    continue;
                }
                with_cards += 1;
                n_tax += u.tax.is_some() as usize;
                n_pers += u.personal.is_some() as usize;
                n_both += (u.tax.is_some() && u.personal.is_some()) as usize;
                for c in u.tax.iter().chain(u.personal.iter()) {
                    barriers.insert(c.satiety_barrier.to_bits());
                    card_classes.extend(c.classes.iter().cloned());
                    if c.money() != 0.0 {
                        start_money.push((d.name.clone(), c.ty, c.money()));
                    }
                }
                sos_set.insert(u.sos.to_bits());
                by_name.insert(d.name.clone(), u);
            }
            eprintln!(
                "defs {} / Unit {} / with cards {} (tax {}, personal {}, both {})",
                rep.defs.len(),
                with_unit,
                with_cards,
                n_tax,
                n_pers,
                n_both
            );
            eprintln!("barriers {:?}", barriers.iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>());
            eprintln!("sos {:?}", sos_set.iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>());
            eprintln!("start money {:?}", start_money);
            eprintln!("card classes {:?}", card_classes);

            let w = &by_name["hero_warrior"];
            assert_eq!(w.sos, 0.6);
            for c in [w.tax_card().unwrap(), w.personal_card().unwrap()] {
                assert!(c.can_get && !c.can_put);
                assert_eq!(c.satiety_barrier, 250.0);
                assert_eq!(c.classes, vec!["hero_warrior"]);
                assert_eq!(c.money(), 0.0);
            }
            let cv = &by_name["caravan"];
            let t = cv.tax_card().unwrap();
            assert!(t.can_get && t.can_put && cv.personal.is_none());
            assert_eq!((t.satiety_barrier, t.money()), (0.0, 100.0));
            assert_eq!(t.classes, vec!["citizen_caravan"]);
            for (name, class) in [("taxer", "citizen_taxer"), ("mks_taxer", "mks_taxer")] {
                let tx = &by_name[name];
                for c in [tx.tax_card().unwrap(), tx.personal_card().unwrap()] {
                    assert!(c.can_get && c.can_put, "{name}");
                    assert_eq!(c.satiety_barrier, 250.0);
                    assert_eq!(c.classes, vec![class]);
                }
            }
            let g = &by_name["guard"];
            assert!(g.tax.is_none());
            let gp = g.personal_card().unwrap();
            assert!(gp.can_get && !gp.can_put);
            assert_eq!((gp.satiety_barrier, gp.classes.as_slice()), (0.0, &["citizen_guard".to_string()][..]));

            assert_eq!((with_unit, with_cards, n_tax, n_pers, n_both), EXPECT_UNIT_COUNTS);

            let set = load_cash_cards_set(&vfs).unwrap();
            eprintln!("cash_cards.set: {} names", set.len());
            assert_eq!(set.len(), 37);
            assert_eq!(set.first().map(String::as_str), Some("monster"));
            assert_eq!(set.last().map(String::as_str), Some("mks_gnomes"));
            let set: BTreeSet<String> = set.into_iter().collect();
            let missing: Vec<&String> = card_classes.iter().filter(|c| !set.contains(*c)).collect();
            eprintln!("card classes not in cash_cards.set: {missing:?}");
        }

        /// (defs with a Unit block, of which with a card, tax cards, personal cards, both).
        const EXPECT_UNIT_COUNTS: (usize, usize, usize, usize, usize) = (125, 121, 39, 116, 34);
    }
}
