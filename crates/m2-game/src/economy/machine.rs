//! Building cash machines: the `Game::Utils::CashMachine` base (vtable
//! 0x8845b8), `DefaultCashMachine` (vtable 0x884538, 0x5c bytes) and
//! `CastleCashMachine` (vtable 0x884578, 0x28 bytes). A building holds at most
//! one, at Building+0x7c (the BuildingLogic sub-object at Building+0x20, field
//! +0x5c).
//!
//! A default machine keeps two accounts of its own, one per card type. A castle
//! machine has no money of its own: both "accounts" are the owner kingdom's
//! treasury keeper, so paying a card into a castle or guard tower feeds the
//! treasury directly. The base keeps, per card type, the card classes the
//! building accepts.
//!
//! Virtual slots used here: [4] is-castle, [5]/[6] account(type), [7] set owner,
//! [8] Put(card, amount) = take from the card, [9] Get(card, amount) = pay into
//! the card.

use m2_sdl::Node;

use super::cards::{CardType, CashCard, LoadError};
use super::sdl;
use super::treasure::{self, Keeper, Kind, NegativeValue, TakeKind, Treasure};

/// Registry id a castle machine starts with (DAT_009b4e70 = 0xffffffff).
pub const NO_ACCOUNT_ID: i32 = -1;

/// Where a machine's money lives.
#[derive(Debug, Clone, PartialEq)]
pub enum Accounts {
    /// `DefaultCashMachine` +0x24 + type*0x1c: one keeper per card type, money present, 0 (ctor 0x431190).
    Own([Treasure; 2]),
    /// `CastleCashMachine` +0x24: registry id of the owner kingdom's treasury keeper
    /// (`accountid`; bound by SetOwner 0x431680 from the kingdom, not from data).
    Treasury { account_id: i32 },
}

/// A building's cash machine.
#[derive(Debug, Clone, PartialEq)]
pub struct CashMachine {
    /// Base +4 + type*0x10: accepted card classes per card type (tax, personal).
    pub acceptable: [Vec<String>; 2],
    /// The money side.
    pub accounts: Accounts,
}

fn money_keeper() -> Treasure {
    let mut t = Treasure::empty();
    t.set_present(Kind::Money, true);
    t
}

impl CashMachine {
    /// `DefaultCashMachine` constructor 0x431190.
    pub fn default_machine() -> Self {
        CashMachine { acceptable: [Vec::new(), Vec::new()], accounts: Accounts::Own([money_keeper(), money_keeper()]) }
    }

    /// `CastleCashMachine` constructor 0x4317f0.
    pub fn castle() -> Self {
        CashMachine { acceptable: [Vec::new(), Vec::new()], accounts: Accounts::Treasury { account_id: NO_ACCOUNT_ID } }
    }

    /// Slot 4: 0x40a770 (default, false) / 0x6e49c0 (castle, true).
    pub fn is_castle(&self) -> bool {
        matches!(self.accounts, Accounts::Treasury { .. })
    }

    /// Accepted classes for a card type.
    pub fn acceptable(&self, ty: CardType) -> &[String] {
        &self.acceptable[ty.index()]
    }

    /// 0x431990: true when any of the card's classes is in this machine's list
    /// for the card's type. A card without classes is never accepted.
    pub fn accepts(&self, card: &CashCard) -> bool {
        let list = &self.acceptable[card.ty.index()];
        card.classes.iter().any(|c| list.iter().any(|a| a == c))
    }

    /// A default machine's own account of a type (slots 5/6: 0x431240 / 0x431220);
    /// `None` for a castle machine, whose account is the kingdom treasury.
    pub fn account(&self, ty: CardType) -> Option<&Treasure> {
        match &self.accounts {
            Accounts::Own(a) => Some(&a[ty.index()]),
            Accounts::Treasury { .. } => None,
        }
    }

    /// Mutable [`CashMachine::account`].
    pub fn account_mut(&mut self, ty: CardType) -> Option<&mut Treasure> {
        match &mut self.accounts {
            Accounts::Own(a) => Some(&mut a[ty.index()]),
            Accounts::Treasury { .. } => None,
        }
    }

    /// Slots 5/6 as the game sees them: the own account, or for a castle machine
    /// the treasury keeper (0x431620 / 0x431610 look it up by `account_id`; any
    /// type gives the same keeper). The caller passes the owner kingdom's treasury.
    pub fn account_keeper<'a>(&'a mut self, ty: CardType, treasury: Option<&'a mut dyn Keeper>) -> Option<&'a mut dyn Keeper> {
        match &mut self.accounts {
            Accounts::Own(a) => Some(&mut a[ty.index()]),
            Accounts::Treasury { .. } => treasury,
        }
    }

    /// Money a reader of slot 5/6 sees: the own account's money, or the
    /// treasury's for a castle machine (`treasury` is the kingdom's keeper value).
    pub fn account_money(&self, ty: CardType, treasury: Option<&Treasure>) -> Option<f32> {
        match &self.accounts {
            Accounts::Own(a) => Some(a[ty.index()].get(Kind::Money)),
            Accounts::Treasury { .. } => treasury.map(|t| t.get(Kind::Money)),
        }
    }

    /// Slot 8, Put(card, amount): move money from the card into the account of
    /// the card's type: `account.Take(card, money, amount)` (`amount < 0`: all).
    /// Default 0x4310d0 always answers true; castle 0x431630 answers false when
    /// the treasury keeper is not found (`treasury` is `None`).
    pub fn put(&mut self, card: &mut CashCard, amount: f32, treasury: Option<&mut dyn Keeper>) -> Result<bool, NegativeValue> {
        let ty = card.ty;
        match &mut self.accounts {
            Accounts::Own(a) => treasure::take(&mut a[ty.index()], &mut card.treasure, TakeKind::One(Kind::Money), amount)?,
            Accounts::Treasury { .. } => match treasury {
                Some(t) => treasure::take(t, &mut card.treasure, TakeKind::One(Kind::Money), amount)?,
                None => return Ok(false),
            },
        }
        Ok(true)
    }

    /// Slot 9, Get(card, amount): pay from the account of the card's type into
    /// the card. Default 0x431100: only when the account's money is above 0
    /// (`fcomp 0; test ah,0x41`: false for 0, negative and NaN), then
    /// `card.Take(account, money, amount)` and true. Castle 0x431660: always false.
    pub fn get(&mut self, card: &mut CashCard, amount: f32) -> Result<bool, NegativeValue> {
        let Accounts::Own(a) = &mut self.accounts else { return Ok(false) };
        let acc = &mut a[card.ty.index()];
        if !(acc.get(Kind::Money) > 0.0) {
            return Ok(false);
        }
        treasure::take(&mut card.treasure, acc, TakeKind::One(Kind::Money), amount)?;
        Ok(true)
    }

    /// BuildingLogic 0x4319f0, used by duty payment: the card must allow
    /// `CanGetFromCard`; unless `skip_accept` (the paying unit has a lord) the
    /// machine must accept the card; then [`CashMachine::put`].
    pub fn put_card(&mut self, card: &mut CashCard, amount: f32, skip_accept: bool, treasury: Option<&mut dyn Keeper>) -> Result<bool, NegativeValue> {
        if !card.can_get {
            return Ok(false);
        }
        if !skip_accept && !self.accepts(card) {
            return Ok(false);
        }
        self.put(card, amount, treasury)
    }

    /// BuildingLogic 0x431a30, used by tax collection: the card must allow
    /// `CanPutToCard` and be accepted; then [`CashMachine::get`].
    pub fn get_to_card(&mut self, card: &mut CashCard, amount: f32) -> Result<bool, NegativeValue> {
        if !card.can_put || !self.accepts(card) {
            return Ok(false);
        }
        self.get(card, amount)
    }

    /// Base loader 0x431b50: `{AcceptableCards {Tax ...} {Personal ...}}`. Each
    /// type block clears that list and appends its strings; an unknown type head
    /// is skipped (the game would index with the end of its name map).
    pub fn load_base(&mut self, n: &Node) {
        for c in n.children() {
            if !c.name.eq_ignore_ascii_case("acceptablecards") {
                continue;
            }
            for t in c.children() {
                if let Some(ty) = CardType::from_head(&t.name) {
                    self.acceptable[ty.index()] = sdl::strings(t);
                }
            }
        }
    }

    /// `DefaultCashMachine::Load` 0x4313d0 (`base`, `accounts`) or
    /// `CastleCashMachine::Load` 0x431810 (`base`, `accountid`), by kind.
    /// `accounts` holds one keeper block per type head: `{accounts {tax "money" 5}}`.
    pub fn load(&mut self, n: &Node) -> Result<(), NegativeValue> {
        for c in n.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "base" => self.load_base(c),
                "accounts" => {
                    if let Accounts::Own(a) = &mut self.accounts {
                        for t in c.children() {
                            if let Some(ty) = CardType::from_head(&t.name) {
                                treasure::load_values(&mut a[ty.index()], t)?;
                            }
                        }
                    }
                }
                "accountid" => {
                    if let Accounts::Treasury { account_id } = &mut self.accounts {
                        if let Some(v) = sdl::i64_at(c, 0) {
                            *account_id = v as i32;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// SetOwner, slot 7 (castle 0x431680, called from Building OnNotify 0x54b080):
    /// bind the castle machine to the new owner kingdom's treasury id. No-op on a
    /// default machine.
    pub fn set_owner(&mut self, treasury_id: i32) {
        if let Accounts::Treasury { account_id } = &mut self.accounts {
            *account_id = treasury_id;
        }
    }
}

/// `BuildingLogic::SetCashMachine` 0x432a10: a building that already has a
/// machine gets a copy of the new one that keeps the OLD acceptable lists
/// (0x432f60); otherwise the new machine is stored as given.
pub fn set_cash_machine(slot: &mut Option<CashMachine>, new: CashMachine) {
    match slot.take() {
        Some(old) => {
            let mut m = new;
            m.acceptable = old.acceptable;
            *slot = Some(m);
        }
        None => *slot = Some(new),
    }
}

/// The cash-machine part of the Building reader 0x548100: children
/// `cashmachine` (a default machine) and `castlecashmachine`, each built
/// fresh, loaded and stored with [`set_cash_machine`], in file order.
pub fn load_building(n: &Node, slot: &mut Option<CashMachine>) -> Result<(), NegativeValue> {
    for c in n.children() {
        let mut m = match c.name.to_ascii_lowercase().as_str() {
            "cashmachine" => CashMachine::default_machine(),
            "castlecashmachine" => CashMachine::castle(),
            _ => continue,
        };
        m.load(c)?;
        set_cash_machine(slot, m);
    }
    Ok(())
}

/// The machine of an entity def: every `Building` block in file order.
pub fn from_def(def: &m2_def::EntityDef) -> Result<Option<CashMachine>, LoadError> {
    let mut slot = None;
    for n in def.components("Building") {
        load_building(n, &mut slot)?;
    }
    Ok(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(src: &str) -> Node {
        sdl::parse(src.as_bytes()).unwrap().remove(0)
    }

    fn card(ty: CardType, class: &str, money: f32, get: bool, put: bool) -> CashCard {
        let mut c = CashCard::with_flags(ty, 0.0, get, put);
        c.classes.push(class.into());
        c.treasure.value[0] = money;
        c
    }

    const GUILD: &str = r#"{"Building" {CashMachine {Base {AcceptableCards {Tax "citizen_taxer" "hero_warrior"} {Personal "hero_warrior"}}}}}"#;

    #[test]
    fn loader_and_accept() {
        let mut slot = None;
        load_building(&node(GUILD), &mut slot).unwrap();
        let m = slot.unwrap();
        assert!(!m.is_castle());
        assert_eq!(m.acceptable(CardType::Tax), ["citizen_taxer", "hero_warrior"]);
        assert_eq!(m.acceptable(CardType::Personal), ["hero_warrior"]);
        assert_eq!(m.account(CardType::Tax), Some(&money_keeper()));
        assert!(m.accepts(&card(CardType::Tax, "hero_warrior", 0.0, true, false)));
        assert!(m.accepts(&card(CardType::Personal, "hero_warrior", 0.0, true, false)));
        assert!(!m.accepts(&card(CardType::Personal, "citizen_taxer", 0.0, true, true)));
        assert!(!m.accepts(&CashCard::new(CardType::Tax, 0.0)));
    }

    #[test]
    fn put_and_get_default() {
        let mut m = CashMachine::default_machine();
        m.acceptable[0] = vec!["hero_warrior".into(), "citizen_taxer".into()];
        let mut hero = card(CardType::Tax, "hero_warrior", 250.5, true, false);
        // Whole card into the tax account.
        assert!(m.put_card(&mut hero, -1.0, false, None).unwrap());
        assert_eq!((hero.money(), m.account(CardType::Tax).unwrap().get(Kind::Money)), (0.0, 250.5));
        // The hero card has no CanPutToCard: it cannot receive.
        assert!(!m.get_to_card(&mut hero, -1.0).unwrap());
        // A taxer takes it all back out.
        let mut taxer = card(CardType::Tax, "citizen_taxer", 10.0, true, true);
        assert!(m.get_to_card(&mut taxer, -1.0).unwrap());
        assert_eq!((taxer.money(), m.account(CardType::Tax).unwrap().get(Kind::Money)), (260.5, 0.0));
        // Empty account: Get refuses.
        assert!(!m.get_to_card(&mut taxer, -1.0).unwrap());
        // A partial amount is capped by what there is.
        m.account_mut(CardType::Tax).unwrap().value[0] = 3.0;
        assert!(m.get(&mut taxer, 5.0).unwrap());
        assert_eq!(taxer.money(), 263.5);
        // NaN account: refused like 0.
        m.account_mut(CardType::Tax).unwrap().value[0] = f32::NAN;
        assert!(!m.get(&mut taxer, -1.0).unwrap());
        // A card without CanGetFromCard cannot pay.
        let mut guard = card(CardType::Tax, "hero_warrior", 5.0, false, false);
        assert!(!m.put_card(&mut guard, -1.0, false, None).unwrap());
        // A lord's hero skips the class check.
        let mut lordly = card(CardType::Tax, "nobody", 5.0, true, false);
        assert!(!m.put_card(&mut lordly, -1.0, false, None).unwrap());
        m.account_mut(CardType::Tax).unwrap().value[0] = 0.0;
        assert!(m.put_card(&mut lordly, -1.0, true, None).unwrap());
        assert_eq!(m.account(CardType::Tax).unwrap().get(Kind::Money), 5.0);
        // Personal cards land in the personal account.
        let mut p = card(CardType::Personal, "hero_warrior", 7.0, true, false);
        m.acceptable[1] = vec!["hero_warrior".into()];
        assert!(m.put_card(&mut p, -1.0, false, None).unwrap());
        assert_eq!(m.account(CardType::Personal).unwrap().get(Kind::Money), 7.0);
    }

    #[test]
    fn castle_feeds_treasury() {
        let mut m = CashMachine::castle();
        m.load(&node(r#"{CastleCashMachine {Base {AcceptableCards {Tax "citizen_taxer"}}} {accountid 7}}"#)).unwrap();
        assert!(m.is_castle());
        assert_eq!(m.accounts, Accounts::Treasury { account_id: 7 });
        let mut taxer = card(CardType::Tax, "citizen_taxer", 120.25, true, true);
        // No treasury keeper found: refused, nothing moves.
        assert!(!m.put_card(&mut taxer, -1.0, false, None).unwrap());
        assert_eq!(taxer.money(), 120.25);
        let mut treasury = Treasure::money(1000.0);
        assert!(m.put_card(&mut taxer, -1.0, false, Some(&mut treasury)).unwrap());
        assert_eq!((treasury.get(Kind::Money), taxer.money()), (1120.25, 0.0));
        // A castle never pays out.
        treasury.value[0] = 50.0;
        assert!(!m.get_to_card(&mut taxer, -1.0).unwrap());
        assert_eq!(m.account_money(CardType::Personal, Some(&treasury)), Some(50.0));
        m.set_owner(3);
        assert_eq!(m.accounts, Accounts::Treasury { account_id: 3 });
    }

    #[test]
    fn set_machine_keeps_old_lists() {
        let mut slot = None;
        load_building(&node(GUILD), &mut slot).unwrap();
        // A later block (map or save data) with accounts but other lists.
        let later = node(r#"{"Building" {CashMachine {Base {AcceptableCards {Tax "x"}}} {accounts {tax "money" 40} {Personal "money" 2}}}}"#);
        load_building(&later, &mut slot).unwrap();
        let m = slot.unwrap();
        assert_eq!(m.acceptable(CardType::Tax), ["citizen_taxer", "hero_warrior"]);
        assert_eq!(m.account(CardType::Tax).unwrap().get(Kind::Money), 40.0);
        assert_eq!(m.account(CardType::Personal).unwrap().get(Kind::Money), 2.0);
        // A castle machine replacing a default one keeps the lists too.
        let mut s2 = Some(CashMachine { acceptable: [vec!["a".into()], vec![]], ..CashMachine::default_machine() });
        set_cash_machine(&mut s2, CashMachine::castle());
        assert!(s2.as_ref().unwrap().is_castle());
        assert_eq!(s2.unwrap().acceptable[0], ["a"]);
    }

    #[test]
    fn put_partial_and_negative() {
        let mut m = CashMachine::default_machine();
        let mut c = card(CardType::Tax, "x", 10.0, true, true);
        assert!(m.put(&mut c, 4.0, None).unwrap());
        assert_eq!((c.money(), m.account(CardType::Tax).unwrap().get(Kind::Money)), (6.0, 4.0));
        assert!(m.put(&mut c, 100.0, None).unwrap());
        assert_eq!((c.money(), m.account(CardType::Tax).unwrap().get(Kind::Money)), (0.0, 10.0));
        // A negative card balance moves as is and the account reports it.
        c.treasure.value[0] = -2.0;
        assert_eq!(m.put(&mut c, -1.0, None), Ok(true));
        assert_eq!(m.account(CardType::Tax).unwrap().get(Kind::Money), 8.0);
    }

    /// Install test: every def with a Building cash machine.
    mod install {
        use super::super::*;
        use std::collections::BTreeMap;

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
        fn building_machines() {
            let Some(vfs) = vfs() else { return };
            let rep = m2_def::load_all(&vfs).unwrap();
            let mut machines = BTreeMap::new();
            let mut n_building = 0;
            for d in &rep.defs {
                if d.component("Building").is_some() {
                    n_building += 1;
                }
                if let Some(m) = from_def(d).unwrap() {
                    machines.insert(d.name.clone(), (m, d.classes.clone()));
                }
            }
            let n_castle = machines.values().filter(|(m, _)| m.is_castle()).count();
            eprintln!("defs with Building {} / with machine {} (castle machines {})", n_building, machines.len(), n_castle);
            let castles: Vec<_> = machines.iter().filter(|(_, (m, _))| m.is_castle()).map(|(k, (_, c))| (k.clone(), c.clone())).collect();
            eprintln!("castle machines: {castles:?}");
            let no_taxer: Vec<_> = machines
                .iter()
                .filter(|(_, (m, _))| !m.acceptable(CardType::Tax).iter().any(|c| c == "citizen_taxer" || c == "mks_taxer"))
                .map(|(k, _)| k.clone())
                .collect();
            eprintln!("machines no taxer can use: {no_taxer:?}");
            let with_money: Vec<_> = machines
                .iter()
                .filter(|(_, (m, _))| CardType::ALL.iter().any(|t| m.account(*t).map_or(false, |a| a.get(Kind::Money) != 0.0)))
                .map(|(k, _)| k.clone())
                .collect();
            eprintln!("machines with starting money: {with_money:?}");

            let (castle, _) = &machines["castle"];
            assert!(castle.is_castle());
            assert_eq!(castle.acceptable(CardType::Tax), ["citizen_guard", "citizen_taxer", "citizen_caravan"]);
            assert_eq!(castle.acceptable(CardType::Personal), ["citizen_guard", "citizen_taxer"]);
            let (tower, _) = &machines["tower_guard"];
            assert!(tower.is_castle());
            assert_eq!(tower.acceptable(CardType::Tax), ["citizen_guard", "citizen_taxer"]);
            let (guild, _) = &machines["guild_warrior"];
            assert!(!guild.is_castle());
            assert_eq!(guild.acceptable(CardType::Tax), ["citizen_taxer", "hero_warrior"]);
            assert_eq!(guild.acceptable(CardType::Personal), ["hero_warrior"]);
            let (market, _) = &machines["market"];
            assert_eq!(market.acceptable(CardType::Tax), ["citizen_taxer", "citizen_caravan"]);
            assert_eq!(market.acceptable(CardType::Personal).len(), 16);
            // Lairs and monster guilds ship a personal account (e.g. 200 in guild_minotaur).
            assert_eq!(with_money.len(), 25);
            let (mino, _) = &machines["guild_minotaur"];
            assert_eq!(mino.account(CardType::Personal).unwrap().get(Kind::Money), 200.0);
            assert_eq!(mino.account(CardType::Tax).unwrap().get(Kind::Money), 0.0);
            assert!(mino.acceptable(CardType::Tax).is_empty());
            assert_eq!((n_building, machines.len(), n_castle), EXPECT_COUNTS);
        }

        /// (defs with a Building block, with a cash machine, with a castle machine).
        const EXPECT_COUNTS: (usize, usize, usize) = (109, 91, 4);
    }
}
