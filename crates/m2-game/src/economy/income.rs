//! Income: `Game::TreasuresGenerator` (per-day gold of a building),
//! `Game::DaysCounter` (the game day) and the caravan money
//! (`set/caravans.set`, money side of `Game::AI::CaravanBehaviour`).
//!
//! Timing rule of the day [O]: the counter arms itself on the first quant
//! in game mode (deadline = now + trunc(m2LongDay * 1000)); the quant that
//! finds `now >= deadline` clears the deadline, counts the day and sends
//! event 0x6ad085 `{day}`; the next quant arms it again. A day therefore
//! lasts `trunc(L*1000)` plus the overshoot of the firing quant plus one
//! quant.

use m2_sdl::Node;
use m2_sim::num::{st, trunc0};

use super::rewards::{give_money, UnitCards};
use super::sdl;
use super::treasure::{Keeper, Kind, NegativeValue};

/// New-day event `{day count}` sent by the days counter.
pub const EV_NEW_DAY: u32 = 0x6ad085;
/// `m2LongDay` default (value 0xad08f8, reader 0x677940); the shipped
/// `m2gameconst.con` sets 45.
pub const DEFAULT_LONG_DAY: f32 = 20.0;
/// `m2TradepostsObserver_SpawnTime` / `_SpawnDelay` defaults (0xad060c /
/// 0xad063c, reader 0x670430).
pub const DEFAULT_TRADEPOST_SPAWN_TIME: f32 = 5.0;
pub const DEFAULT_TRADEPOST_SPAWN_DELAY: f32 = 10.0;
/// `m2TemplesObserver_SpawnTime` / `_SpawnDelay` defaults (0xad06a4 / 0xad06d4,
/// reader 0x670830).
pub const DEFAULT_TEMPLE_SPAWN_TIME: f32 = 5.0;
pub const DEFAULT_TEMPLE_SPAWN_DELAY: f32 = 10.0;
/// The caravan table file (loader 0x4e8bb0, singleton 0xac4f10).
pub const CARAVANS_SET: &str = "set/caravans.set";

/// `Game::TreasuresGenerator` (object 0x28; extender vtable 0x8bfce0,
/// name "treasuresgenerator"): gold per day, f32 per kind at +0x20/+0x24.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct TreasuresGenerator {
    pub per_day: [f32; 2],
}

impl TreasuresGenerator {
    /// .def / instance reader 0x7249d0: token `perday` (any case), then
    /// `name int` pairs to the end of the block; each value is read as an
    /// int and stored as `(float)int`. Both `{PerDay "money" 50}` (.def) and
    /// `{perday "money" 20 "wood" 0}` (.mi instance state) have this shape.
    /// An unknown kind name would index past the object in the game; it is
    /// skipped here (none is shipped).
    pub fn load(&mut self, ext: &Node) {
        for c in sdl::children(ext, "perday") {
            let toks = sdl::tokens(c);
            for pair in toks.chunks(2) {
                if let [sdl::Token::Word(name), sdl::Token::Num(v)] = pair {
                    if let Some(k) = Kind::from_name(name) {
                        self.per_day[k.index()] = trunc0(*v) as i32 as f32;
                    }
                }
            }
        }
    }

    /// DDA 0x724e20 (sublevel "Per day", float params "money"/"wood"): a
    /// negative value is refused with the warning "Invalid treasures..." and
    /// the old value is kept.
    pub fn set_dda(&mut self, k: Kind, v: f32) -> bool {
        if v < 0.0 {
            return false;
        }
        self.per_day[k.index()] = v;
        true
    }

    /// Save 0x7248a0: block `perday` with every kind whose value is not
    /// negative (`(0 < v) != (v == 0)`), in kind order.
    pub fn stored(&self) -> Vec<(Kind, f32)> {
        Kind::ALL.iter().filter(|k| self.per_day[k.index()] >= 0.0).map(|k| (*k, self.per_day[k.index()])).collect()
    }
}

/// 0x724ab0: money per day with the owner kingdom's income bonus,
/// `v + b*v*f32(0.01)` evaluated unrounded (the caller rounds at the store).
pub fn income_with_bonus(v: f32, bonus_percent: f32) -> f64 {
    (bonus_percent as f64 * v as f64) * (0.01f32 as f64) + v as f64
}

/// The engine side of a building that earns gold.
pub trait IncomeSite {
    /// Owner entity flag `entity+0xb4` bit 8 (0x100): when set the new-day
    /// event is ignored (0x724dd0) [U meaning].
    fn skip_flag(&self) -> bool {
        false
    }
    /// Death extender (index 0x43a5d0) byte +0x18 ("alive"); the game reads
    /// it without a null check.
    fn alive(&self) -> bool;
    /// `None`: no Building extender (warning "TreasuresGenerator: can't find
    /// building"). `Some(true)`: `Building::IsBuilding()` 0x544290 (the
    /// "not built" flag +0x74 is set and extender 0x413300's +0x208 is 0),
    /// i.e. still under construction.
    fn under_construction(&self) -> Option<bool>;
    /// `GetIncomeBonus()` of the owner kingdom (EntityNationality index
    /// 0x40fcf0 with fatherland +0x2c, tag +0x24 not the empty tag, Kingdoms
    /// lookup 0x654b60, then 0x656820); 0 when any step fails. Called once a day.
    fn income_bonus_percent(&mut self) -> f32;
    /// The receiving purse: Building+0x7c (the cash machine) virtual slot 6
    /// (+0x18) with index 0. `CastleCashMachine` 0x431610 resolves its
    /// `accountid` (+0x24) to the kingdom's treasury keeper, so castle income
    /// goes straight into the kingdom (Kingdom::Add); `DefaultCashMachine`
    /// 0x431220 returns its own keeper at +0x24 (later collected by tax
    /// collectors, taxes part). `None` when the building has no cash machine.
    fn income_keeper(&mut self) -> Option<&mut dyn Keeper>;
}

/// What one new-day event did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DayIncome {
    Skipped,
    Dead,
    NoBuilding,
    UnderConstruction,
    NoKeeper,
    /// Amounts passed to the keeper's Add (money with bonus, wood).
    Paid([f32; 2]),
}

/// New-day handler 0x724dd0 + Pay 0x724c00: for money then wood,
/// `keeper.Add(kind, f32(amount))` through the keeper's virtual Add, even
/// when the amount is 0 (a kingdom then logs a 0 event).
pub fn on_new_day(g: &TreasuresGenerator, site: &mut dyn IncomeSite) -> Result<DayIncome, NegativeValue> {
    if site.skip_flag() {
        return Ok(DayIncome::Skipped);
    }
    if !site.alive() {
        return Ok(DayIncome::Dead);
    }
    match site.under_construction() {
        None => return Ok(DayIncome::NoBuilding),
        Some(true) => return Ok(DayIncome::UnderConstruction),
        Some(false) => {}
    }
    if site.income_keeper().is_none() {
        return Ok(DayIncome::NoKeeper);
    }
    let money = st(income_with_bonus(g.per_day[0], site.income_bonus_percent()));
    let wood = g.per_day[1];
    let keeper = site.income_keeper().expect("checked above");
    keeper.add(Kind::Money, money)?;
    keeper.add(Kind::Wood, wood)?;
    Ok(DayIncome::Paid([money, wood]))
}

/// `Game::DaysCounter` (scene extender vtable 0x8b155c, static info 0xad08fc):
/// +0x10 day count, +0x14 deadline (eQuantTimer, game ms, 0 = not armed).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct DaysCounter {
    pub day: i32,
    pub deadline: i64,
}

impl DaysCounter {
    /// Start 0x677940: `deadline = now - trunc(f32(L) * f32(-1000))` (fistp, chop).
    pub fn start(&mut self, now: i64, long_day: f32) {
        self.deadline = now - trunc0(long_day as f64 * -1000.0);
    }

    /// Quant 0x677a90. Only in game mode (scene+0x504). Returns the new day
    /// count when event 0x6ad085 is sent.
    pub fn quant(&mut self, now: i64, game_mode: bool, long_day: f32) -> Option<i32> {
        if !game_mode {
            return None;
        }
        if self.deadline == 0 {
            self.start(now, long_day);
        }
        if self.deadline != 0 && now >= self.deadline {
            self.deadline = 0;
            self.day += 1;
            return Some(self.day);
        }
        None
    }

    /// Load 0x677990: `days_count` (int) and `timer` (eQuantTimer). The
    /// timer is the seconds left as a float (gembase `operator>>(eReader&,
    /// eQuantTimer&)` 0x1000fbc0: a negative value leaves it unarmed, else
    /// `deadline = now - round(t * -1000)`; the writer 0x1000fb80 stores
    /// `(deadline - now) * 0.001`, or -1 unarmed). Missions store
    /// `{timer -1}`; saves the seconds left in the day (`{timer 25.625}`).
    pub fn load(&mut self, n: &Node, now: i64) {
        if let Some(d) = sdl::i64_of(n, "days_count") {
            self.day = d as i32;
        }
        if let Some(t) = sdl::f32_of(n, "timer") {
            self.deadline = if t < 0.0 || t.is_nan() { 0 } else { now - (t as f64 * -1000.0).round_ties_even() as i64 };
        }
    }
}

/// One `set/caravans.set` row (`Game::AI::DistInfo`: +8 distance, +4 money).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaravanRow {
    pub distance: i32,
    pub money: i32,
}

/// The distance-to-money table (singleton 0xac4f10, loaded once by 0x4e8bb0).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CaravanTable {
    pub rows: Vec<CaravanRow>,
}

impl CaravanTable {
    /// The file is one block of integers read in pairs `distance money`
    /// (0x4e87e0 reads the first int into +8, the second into +4) until the
    /// block ends. The SDL parser turns the first number into the block head,
    /// so it is put back in front.
    pub fn parse(data: &[u8]) -> Result<CaravanTable, m2_sdl::ParseError> {
        let nodes = sdl::parse(data)?;
        let mut nums: Vec<i64> = Vec::new();
        if let Some(n) = nodes.first() {
            if let Ok(h) = n.name.parse::<i64>() {
                nums.push(h);
            }
            nums.extend(sdl::tokens(n).iter().filter_map(|t| t.num()).map(|v| trunc0(v)));
        }
        let rows = nums.chunks_exact(2).map(|p| CaravanRow { distance: p[0] as i32, money: p[1] as i32 }).collect();
        Ok(CaravanTable { rows })
    }

    /// 0x4e8e9e: the first row in file order whose `(float)distance` is
    /// strictly greater than `d` gives `(float)money`; no such row gives 0.
    /// No interpolation: with the shipped table d < 25 pays 200, 25 <= d < 50
    /// pays 300, ..., 475 <= d < 500 pays 2100 and d >= 500 pays nothing.
    pub fn money_for(&self, d: f32) -> f32 {
        for r in &self.rows {
            if d < r.distance as f32 {
                return r.money as f32;
            }
        }
        0.0
    }
}

/// 0x4e8e70: `f32(sqrt((tx-cx)^2 + (ty-cy)^2))`, 2D (z ignored), one store.
pub fn caravan_distance(target: (f32, f32), caravan: (f32, f32)) -> f32 {
    let dx = target.0 as f64 - caravan.0 as f64;
    let dy = target.1 as f64 - caravan.1 as f64;
    st((dy * dy + dx * dx).sqrt())
}

/// A building in the scene's building list (static info 0xacad98, vector
/// +0x38..+0x3c, scene order) as the caravan sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaravanCandidate {
    /// Diplomacy relation of the caravan's kingdom to the building's is 3
    /// (same kingdom; both need a fatherland), 0x5575d0.
    pub same_kingdom: bool,
    /// Building with class tag "market" (0x5723a0).
    pub market: bool,
    /// Building with class tag "castle" (0x5721c0).
    pub castle: bool,
    /// Entity position x, y (+0x54, +0x58).
    pub pos: (f32, f32),
}

/// Target choice of 0x4e8d70: the first own market in list order (not the
/// nearest); without one the first own castle.
pub fn caravan_target(list: &[CaravanCandidate]) -> Option<(f32, f32)> {
    list.iter()
        .find(|c| c.same_kingdom && c.market)
        .or_else(|| list.iter().find(|c| c.same_kingdom && c.castle))
        .map(|c| c.pos)
}

/// `CaravanBehaviour` slot 21 (0x4e8d70), run when the caravan receives
/// notify 0x4b, which `Game::EntitySpawner` (0x68ca70 → 0x68e340) sends to
/// every entity it has just spawned and given its own nationality. In game
/// mode only. The money (0 without a target) goes to the caravan through
/// `Unit::GiveMoney` 0x718280: caravans have only a tax card
/// (`{treasurekeeper "money" 100}` in their unit data), so the card gains the
/// full amount on top of what it holds. The game then sends message 17 to the
/// caravan (0x679e30) [U].
pub fn caravan_spawned(
    caravan: &mut dyn UnitCards,
    caravan_pos: (f32, f32),
    list: &[CaravanCandidate],
    table: &CaravanTable,
) -> Result<f32, NegativeValue> {
    let money = match caravan_target(list) {
        Some(t) => table.money_for(caravan_distance(t, caravan_pos)),
        None => 0.0,
    };
    give_money(caravan, money)?;
    Ok(money)
}

/// `SmartSpawn` timing set by the tradepost and temple observers (0x567080):
/// SmartSpawn +0x18 = spawn time, +0x1c = spawn delay, +0x28 deadline =
/// `now - trunc(delay * f32(-1000))` (chop). The tradepost observer
/// (0x670430) runs on event 0x32e7 (entity deleted) for a building tagged
/// "tradepost": it spawns "place_tradepost" at the old position and calls
/// this with `m2TradepostsObserver_SpawnTime/SpawnDelay`; the temple
/// observer (0x670830) does the same for temples in game mode. No gold
/// moves here.
pub fn smart_spawn_deadline(now: i64, spawn_delay: f32) -> i64 {
    now - trunc0(spawn_delay as f64 * -1000.0)
}

#[cfg(test)]
mod tests {
    use super::super::rewards::Card;
    use super::super::sdl::parse;
    use super::super::treasure::Treasure;
    use super::*;

    struct Site {
        alive: bool,
        building: Option<bool>,
        bonus: f32,
        keeper: Option<super::super::kingdom::Kingdom>,
    }
    impl IncomeSite for Site {
        fn alive(&self) -> bool {
            self.alive
        }
        fn under_construction(&self) -> Option<bool> {
            self.building
        }
        fn income_bonus_percent(&mut self) -> f32 {
            self.bonus
        }
        fn income_keeper(&mut self) -> Option<&mut dyn Keeper> {
            self.keeper.as_mut().map(|k| k as &mut dyn Keeper)
        }
    }

    #[test]
    fn loaders() {
        let n = &parse(br#"{"TreasuresGenerator" {PerDay "money" 50}}"#).unwrap()[0];
        let mut g = TreasuresGenerator::default();
        g.load(n);
        assert_eq!(g.per_day, [50.0, 0.0]);
        let n = &parse(br#"{"treasuresgenerator" {perday "money" 20 "wood" 3}}"#).unwrap()[0];
        g.load(n);
        assert_eq!(g.per_day, [20.0, 3.0]);
        assert!(!g.set_dda(Kind::Money, -1.0));
        assert!(g.set_dda(Kind::Wood, 0.0));
        assert_eq!(g.per_day, [20.0, 0.0]);
        g.per_day[1] = -2.0;
        assert_eq!(g.stored(), vec![(Kind::Money, 20.0)]);
    }

    #[test]
    fn bonus_formula() {
        assert_eq!(st(income_with_bonus(50.0, 0.0)), 50.0);
        // 50 + 25*50*0.0099999998 = 62.49999972 -> 62.5
        assert_eq!(st(income_with_bonus(50.0, 25.0)), 62.5);
        // 200 + 100*200*0.0099999998 = 399.99999553 -> 400
        assert_eq!(st(income_with_bonus(200.0, 100.0)), 400.0);
        // The f32 constant shows below the f32 grid of small amounts:
        // 1 + 50*1*0.0099999998 = 1.49999998882 -> 1.5 (nearest f32).
        assert_eq!(st(income_with_bonus(1.0, 50.0)), 1.5);
    }

    #[test]
    fn day_pays_the_kingdom() {
        let g = TreasuresGenerator { per_day: [50.0, 0.0] };
        let mut s = Site { alive: true, building: Some(false), bonus: 25.0, keeper: Some(super::super::kingdom::Kingdom::new("p", true)) };
        assert_eq!(on_new_day(&g, &mut s), Ok(DayIncome::Paid([62.5, 0.0])));
        let k = s.keeper.as_ref().unwrap();
        assert_eq!((k.money(), k.reservable, k.events.len()), (62.5, 62.5, 2));
        s.building = Some(true);
        assert_eq!(on_new_day(&g, &mut s), Ok(DayIncome::UnderConstruction));
        s.building = None;
        assert_eq!(on_new_day(&g, &mut s), Ok(DayIncome::NoBuilding));
        s.building = Some(false);
        s.alive = false;
        assert_eq!(on_new_day(&g, &mut s), Ok(DayIncome::Dead));
        s.alive = true;
        s.keeper = None;
        assert_eq!(on_new_day(&g, &mut s), Ok(DayIncome::NoKeeper));
    }

    #[test]
    fn days_counter() {
        let mut d = DaysCounter { day: 1, deadline: 0 };
        assert_eq!(d.quant(1000, false, 45.0), None);
        assert_eq!(d.deadline, 0);
        assert_eq!(d.quant(1000, true, 45.0), None);
        assert_eq!(d.deadline, 46_000);
        assert_eq!(d.quant(45_999, true, 45.0), None);
        assert_eq!(d.quant(46_010, true, 45.0), Some(2));
        assert_eq!(d.deadline, 0);
        // Re-armed by the next quant.
        assert_eq!(d.quant(46_043, true, 45.0), None);
        assert_eq!(d.deadline, 91_043);
        // f32(33.3) * -1000 = -33299.99923...: truncated.
        d.start(0, 33.3);
        assert_eq!(d.deadline, 33_299);
        let n = &parse(b"{\"days_counter\" {timer -1} {days_count 7}}").unwrap()[0];
        d.load(n, 5000);
        assert_eq!((d.day, d.deadline), (7, 0));
    }

    #[test]
    fn caravan_table_and_money() {
        let t = CaravanTable::parse(b"{\n 25 200\n 50 300\n}").unwrap();
        assert_eq!(t.rows, vec![CaravanRow { distance: 25, money: 200 }, CaravanRow { distance: 50, money: 300 }]);
        assert_eq!(t.money_for(0.0), 200.0);
        assert_eq!(t.money_for(24.99), 200.0);
        assert_eq!(t.money_for(25.0), 300.0);
        assert_eq!(t.money_for(49.9), 300.0);
        assert_eq!(t.money_for(50.0), 0.0);
        assert_eq!(caravan_distance((10.0, 0.0), (13.0, 4.0)), 5.0);
        let list = [
            CaravanCandidate { same_kingdom: true, market: false, castle: true, pos: (0.0, 0.0) },
            CaravanCandidate { same_kingdom: false, market: true, castle: false, pos: (5.0, 5.0) },
            CaravanCandidate { same_kingdom: true, market: true, castle: false, pos: (30.0, 0.0) },
            CaravanCandidate { same_kingdom: true, market: true, castle: false, pos: (1.0, 0.0) },
        ];
        assert_eq!(caravan_target(&list), Some((30.0, 0.0)));
        assert_eq!(caravan_target(&list[..2]), Some((0.0, 0.0)));
        assert_eq!(caravan_target(&list[1..2]), None);
        let mut card = Cards { tax: Some(Treasure::money(100.0)), personal: None };
        assert_eq!(caravan_spawned(&mut card, (0.0, 0.0), &list, &t), Ok(300.0));
        assert_eq!(card.tax.unwrap().get(Kind::Money), 400.0);
        assert_eq!(caravan_spawned(&mut card, (0.0, 0.0), &[], &t), Ok(0.0));
        assert_eq!(smart_spawn_deadline(100, 10.0), 10_100);
    }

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

    /// Every .def TreasuresGenerator and every map instance; caravans.set.
    #[test]
    fn install_income_data() {
        let Some(dir) = game_dir() else {
            eprintln!("install not found, skipped (set M2_GAME)");
            return;
        };
        let vfs = m2_vfs::Vfs::mount_install(&dir, m2_vfs::Edition::Expansion(3)).unwrap();
        let mut defs = Vec::new();
        let mut instances = 0;
        for name in vfs.names() {
            let is_def = name.ends_with(".def");
            if !is_def && !name.ends_with(".mi") {
                continue;
            }
            let data = vfs.read(name).unwrap();
            let Ok(root) = sdl::parse_root(&data) else { continue };
            let mut found = Vec::new();
            find(&root, "treasuresgenerator", &mut found);
            for n in found {
                let mut g = TreasuresGenerator::default();
                g.load(n);
                assert!(g.per_day[0] >= 0.0 && g.per_day[1] >= 0.0, "{name}");
                if is_def {
                    defs.push((name.to_string(), g.per_day[0]));
                } else {
                    instances += 1;
                }
            }
        }
        let get = |s: &str| defs.iter().find(|(n, _)| n.rsplit('/').next() == Some(s)).map(|d| d.1);
        eprintln!("TreasuresGenerator: {} defs {:?}, {} map instances", defs.len(), defs, instances);
        assert_eq!(defs.len(), 16);
        assert_eq!(get("castle.def"), Some(50.0));
        assert_eq!(get("market.def"), Some(250.0));
        assert_eq!(get("mks_market.def"), Some(250.0));
        assert_eq!(get("magic_bazaar.def"), Some(200.0));
        assert_eq!(get("statue_1.def"), Some(0.0));
        assert_eq!(get("peasant_house1.def"), Some(50.0));
        assert!(instances > 0);
        let t = CaravanTable::parse(&vfs.read(CARAVANS_SET).unwrap()).unwrap();
        assert_eq!(t.rows.len(), 20);
        assert_eq!(t.rows[0], CaravanRow { distance: 25, money: 200 });
        assert_eq!(t.rows[19], CaravanRow { distance: 500, money: 2100 });
        assert!(t.rows.windows(2).all(|w| w[0].distance < w[1].distance));
        assert_eq!(t.money_for(499.9), 2100.0);
        assert_eq!(t.money_for(500.0), 0.0);
    }
}
