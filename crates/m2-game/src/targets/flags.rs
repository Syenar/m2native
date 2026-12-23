//! Bounty flags: attack and protect orders on an entity (`OrderFlag`), the
//! fear flag (`FearFlag`) and the explore flag (`ExploreFlag`).
//!
//! The player pays the reward up front: placing or raising an order takes
//! the money out of the kingdom treasury at once, and removing an order
//! never refunds it. Rewards are always whole: every prize goes through
//! `_ftol2` (truncation) before it is paid, compared or summed.
//!
//! How a hero values a bounty is [`super::allure::order_reward`] and the
//! flag terms of [`super::allure::HeroTargetManager::evaluate`].

use m2_sim::num::{st, trunc0};

use super::consts::Settings;

/// Flag type codes used by the user actions and kingdom
/// `defflagcosts[type]` (kingdom+0x4053c + 4*type).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlagKind {
    /// 0: attack order (target is an enemy of the kingdom).
    Attack = 0,
    /// 1: protect order (target is not an enemy).
    Protect = 1,
    /// 2: fear flag.
    Fear = 2,
    /// 3: explore flag.
    Explore = 3,
}

impl FlagKind {
    pub fn from_code(c: i32) -> Option<FlagKind> {
        match c {
            0 => Some(FlagKind::Attack),
            1 => Some(FlagKind::Protect),
            2 => Some(FlagKind::Fear),
            3 => Some(FlagKind::Explore),
            _ => None,
        }
    }
}

/// A kingdom treasury as seen by the flag code: amount via 0x4b1120(0),
/// change via the kingdom's vt+0x10 (negative = withdraw). The real one is
/// `crate::economy::kingdom::Kingdom`.
pub trait Treasury {
    fn amount(&self) -> f32;
    fn add(&mut self, delta: f32);
}

/// `Game::OrderInfo` (vt 0x886e94, ctor 0x450180, load 0x450350 / save
/// 0x4504a0): +4 days (default 0x7fffffff), +8 prize (default -1),
/// +0xc id (u16, default 0xffff), +0x10 the ordering kingdom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrderInfo<K> {
    pub days: i32,
    pub prize: f32,
    pub id: u16,
    pub kingdom: K,
}

impl<K> OrderInfo<K> {
    /// 0x4d0ab0: the info a Set/Change action builds. `prize =
    /// (f32)trunc(money)`; days: fear -> `m2FearFlag_ActivePeriod`, protect ->
    /// `m2ProtectFlag_ActivePeriod`, otherwise 0x7fffffff (no limit).
    pub fn new(kind: FlagKind, money: f32, id: u16, kingdom: K, s: &Settings) -> Self {
        let days = match kind {
            FlagKind::Fear => s.fear_flag_active_period,
            FlagKind::Protect => s.protect_flag_active_period,
            _ => i32::MAX,
        };
        OrderInfo { days, prize: trunc0(money as f64) as f32, id, kingdom }
    }

    /// `trunc(prize)`, the whole-gold value every rule uses.
    pub fn whole_prize(&self) -> i32 {
        trunc0(self.prize as f64) as i32
    }
}

/// `Game::Order` (vt 0x886edc, ctor 0x450890, size 0x38; load 0x450970
/// keys `info`, `heroes`): the info at +0x1c and the heroes that took the
/// quest at +0x10..+0x14. The hero list size is what
/// [`super::allure::OrderView::assigned`] counts.
#[derive(Debug, Clone, PartialEq)]
pub struct Order<K, H> {
    pub info: OrderInfo<K>,
    pub heroes: Vec<H>,
}

/// What an add (vt[7]) did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddOutcome {
    /// A new order: the whole prize was withdrawn.
    Added,
    /// The kingdom's order existed and the prize was raised by the
    /// difference (withdrawn); the info (days too) is replaced.
    Raised,
    /// Not enough gold, or the new prize is lower than the old one.
    Refused,
}

/// Placement check for attack/protect orders, 0x4d0db0: the treasury must
/// hold at least the kingdom's default cost for the type, an attack order
/// needs an enemy target, a protect order a non-enemy, and the kingdom must
/// not have an order on this entity yet.
pub fn can_place_order(kind: FlagKind, treasury: f32, def_cost: f32, target_is_enemy: bool, kingdom_has_order: bool) -> bool {
    let rel_ok = match kind {
        FlagKind::Attack => target_is_enemy,
        FlagKind::Protect => !target_is_enemy,
        _ => false,
    };
    rel_ok && !kingdom_has_order && !(treasury < def_cost)
}

/// Placement check for fear/explore flags, 0x4d09a0: the treasury must hold
/// the default cost; a fear flag additionally needs an explored fog cell
/// when the kingdom's fog flag (kingdom+0x40524) is set.
pub fn can_place_flag(kind: FlagKind, treasury: f32, def_cost: f32, fog_on: bool, cell_explored: bool) -> bool {
    let fog_ok = kind != FlagKind::Fear || !fog_on || cell_explored;
    matches!(kind, FlagKind::Fear | FlagKind::Explore) && fog_ok && !(treasury < def_cost)
}

/// The shared add rule of OrderFlag vt[7] 0x598160 and FearFlag 0x599a20,
/// for one slot (`existing` = the kingdom's current order info, if any).
/// New: `trunc(prize)` must not exceed the treasury; it is withdrawn.
/// Existing: `delta = trunc(new) - trunc(old)` must be `0..=treasury`;
/// `delta` is withdrawn and the info replaced.
pub fn add_rule<K>(existing: Option<&OrderInfo<K>>, new: &OrderInfo<K>, treasury: &mut dyn Treasury) -> AddOutcome {
    let have = treasury.amount();
    match existing {
        None => {
            let cost = new.whole_prize();
            if have < cost as f32 {
                return AddOutcome::Refused;
            }
            treasury.add(st(-(cost as f64)));
            AddOutcome::Added
        }
        Some(old) => {
            let delta = new.whole_prize() - old.whole_prize();
            if delta < 0 || have < delta as f32 {
                return AddOutcome::Refused;
            }
            treasury.add(st(-(delta as f64)));
            AddOutcome::Raised
        }
    }
}

/// `Game::OrderFlag` extender (index getter 0x429370): the attack orders
/// (vector at obj+0x24, items +0x28..+0x2c, stride 0x38) and the protect
/// orders (obj+0x34, +0x38..+0x3c) placed on one entity, one per kingdom.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderFlag<K, H> {
    pub attack: Vec<Order<K, H>>,
    pub protect: Vec<Order<K, H>>,
}

impl<K, H> Default for OrderFlag<K, H> {
    fn default() -> Self {
        OrderFlag { attack: Vec::new(), protect: Vec::new() }
    }
}

impl<K: Copy + PartialEq, H> OrderFlag<K, H> {
    pub fn is_empty(&self) -> bool {
        self.attack.is_empty() && self.protect.is_empty()
    }

    /// The kingdom's order, if any (attack list first).
    pub fn order_of(&self, k: K) -> Option<&Order<K, H>> {
        self.attack.iter().chain(self.protect.iter()).find(|o| o.info.kingdom == k)
    }

    /// vt[7] 0x598160. `enemy` is OrderFlag vt[3] 0x596cc0: the ordering
    /// kingdom is an enemy of the flagged entity (-> attack list), else
    /// protect list. The engine fires 0x6ad154 when the flag had no orders.
    pub fn add_order(&mut self, info: OrderInfo<K>, enemy: bool, treasury: &mut dyn Treasury) -> AddOutcome {
        let list = if enemy { &mut self.attack } else { &mut self.protect };
        let pos = list.iter().position(|o| o.info.kingdom == info.kingdom);
        let out = add_rule(pos.map(|i| &list[i].info), &info, treasury);
        match (out, pos) {
            (AddOutcome::Added, _) => list.push(Order { info, heroes: Vec::new() }),
            (AddOutcome::Raised, Some(i)) => list[i].info = info,
            _ => {}
        }
        out
    }

    /// vt[8] 0x597af0: drop the kingdom's order. No refund. Events 0x6ad15b,
    /// and 0x6ad155 when the flag is left without orders.
    pub fn remove_order(&mut self, k: K) -> Option<Order<K, H>> {
        for list in [&mut self.attack, &mut self.protect] {
            if let Some(i) = list.iter().position(|o| o.info.kingdom == k) {
                return Some(list.remove(i));
            }
        }
        None
    }

    /// The attack pool of 0x5984e0: the sum of `trunc(prize)` over every
    /// kingdom's attack order, accumulated in the x87 register and stored once.
    pub fn attack_total(&self) -> f32 {
        let mut sum = 0.0f64;
        for o in &self.attack {
            sum += o.info.whole_prize() as f64;
        }
        st(sum)
    }
}

/// 0x597000 (units) / 0x5970f0 (buildings): the gold taken from a dead
/// target's two money containers (unit purse +0x44/+0x48 at +0x20; building
/// treasury vt+0x18(0/1)). Each container gives `(a * (100 - pct)) * 0.01f`
/// and is debited by it; the result is `st(st(t0) + t1)`.
/// `pct` (0x4e30b0) is `m2Economics_PercentTreasuresForDie` for a dying
/// unit whose death record names a grave (UnitDeath+0x50 non-empty), else 0
/// (buildings always 0).
pub fn gold_taken(containers: [Option<f32>; 2], pct: f32) -> (f32, [f32; 2]) {
    const HUNDRED: f64 = 100.0; // f32 @0x880a30
    let cent = 0.01f32 as f64; // f32 @0x881a90
    let mut total = 0.0f32;
    let mut debit = [0.0f32; 2];
    for (i, c) in containers.iter().enumerate() {
        if let Some(a) = c {
            let t = (*a as f64 * (HUNDRED - pct as f64)) * cent;
            total = if i == 0 { st(t) } else { st(total as f64 + t) };
            debit[i] = st(-t);
        }
    }
    (total, debit)
}

/// The share of a payout split by 0x597280: nothing when `amount <= 0`
/// (NaN passes), else `st(amount / n)` for each of the `n` recipients
/// (`n` counts every slot of the recipient vector).
pub fn split(amount: f32, n: usize) -> Option<f32> {
    if amount < 0.0 || amount == 0.0 || n == 0 {
        return None;
    }
    Some(st(amount as f64 / n as f64))
}

/// Death of a flagged entity, 0x5984e0 (OrderFlag OnNotify 0x598620 on
/// notify 0x50 / 0x4d). Recipients come from 0x5975e0(target, rel 1): heroes
/// within `m2Radius_PresentPrize` that are enemies of the target, alive and
/// outside buildings. With recipients, the pool is the attack total, plus,
/// unless the target is a `tower_guard` building (0x572280), the target's
/// own gold: `st(bldg + st(unit + total))` where `unit`/`bldg` are
/// [`gold_taken`] for the target's unit purse / building treasury (taken
/// from the target). Each recipient gets [`split`]. Afterwards every attack
/// and protect order on the flag is dropped (0x598480), paid or not.
pub fn attack_payout(total: f32, recipients: usize, tower_guard: bool, unit_taken: impl FnOnce() -> f32, bldg_taken: impl FnOnce() -> f32) -> Option<f32> {
    if recipients == 0 {
        return None;
    }
    let pool = if tower_guard {
        total
    } else {
        let a = st(unit_taken() as f64 + total as f64);
        st(bldg_taken() as f64 + a as f64)
    };
    split(pool, recipients)
}

/// What a protect order's day tick did (vt[12] 0x597d10, run by the Flag's
/// OnEvent 0x4d08a0 on the new-day event 0x6ad085).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayTick {
    /// Each recipient's share, when anyone was paid.
    pub share: Option<f32>,
    /// The order ran out of days and was removed (event 0x6ad15e); the
    /// unpaid rest of the prize is lost.
    pub expired: bool,
}

/// One day of a protect order: `per = trunc(prize) / days` (int); when
/// heroes guard the entity (0x597730: 0x5975e0 with the ordering kingdom's
/// relation to the target) they split `per` and the prize drops to
/// `trunc(prize) - per`; days always count down (event 0x6ad15d).
pub fn protect_day_tick<K>(info: &mut OrderInfo<K>, recipients: usize) -> DayTick {
    let whole = info.whole_prize();
    let per = if info.days != 0 { whole / info.days } else { 0 };
    let mut share = None;
    if recipients > 0 {
        share = split(per as f32, recipients);
        info.prize = (whole - per) as f32;
    }
    info.days -= 1;
    DayTick { share, expired: info.days == 0 }
}

/// `Game::FearFlag` (order at obj+0x24, info obj+0x40: days +0x44, prize
/// +0x48, kingdom tag +0x54): one order. Add 0x599a20 uses [`add_rule`].
#[derive(Debug, Clone, PartialEq)]
pub struct FearFlag<K> {
    pub info: OrderInfo<K>,
    pub pos: [f32; 2],
}

impl<K> FearFlag<K> {
    /// Day tick 0x599e40: `days -= 1`, removed when `days < 1` (0x599c80).
    /// Returns true when the flag expired.
    pub fn day_tick(&mut self) -> bool {
        self.info.days -= 1;
        self.info.days < 1
    }

    /// Emission 0x599e90 on the safety-field emit event (0x6ad095): into the
    /// owner kingdom's grid only, `power = st(trunc(prize) * EmissionPower *
    /// -1)`, radius `m2FearFlag_EmissionRadius`. Returns (power, radius).
    pub fn emission(&self, s: &Settings) -> (f32, f32) {
        let p = st(self.info.whole_prize() as f64 * s.fear_flag_emission_power as f64 * -1.0);
        (p, s.fear_flag_emission_radius)
    }
}

/// `Game::ExploreFlag` (index getter 0x4c4d80): prize obj+0x48, heroes
/// obj+0x34..+0x38, completed flag +0x5c. Completion 0x59a670(hero) pays the
/// hero `st(trunc(prize))` and spawns a fog visor of `m2ExploreFlag_FogRadius`;
/// the next quant (0x59a780 -> 0x59a540) fires 0x6ad15b, 0x6ad158 and deletes
/// the flag. ExploreQuest (0x504520) completes when the hero is within
/// `2 * m2ExploreFlag_ActivationRadius` or after more than 2 retries.
#[derive(Debug, Clone, PartialEq)]
pub struct ExploreFlag<K> {
    pub info: OrderInfo<K>,
    pub pos: [f32; 2],
    pub completed: bool,
}

impl<K> ExploreFlag<K> {
    /// 0x59a670: the reward paid to the hero, once.
    pub fn complete(&mut self) -> Option<f32> {
        if self.completed {
            return None;
        }
        self.completed = true;
        Some(self.info.whole_prize() as f32)
    }

    /// The completion radius ExploreQuest checks (in the register).
    pub fn completion_radius(s: &Settings) -> f64 {
        2.0 * s.explore_flag_activation_radius as f64
    }
}

/// Guard radius of a protect quest, 0x502a90: `m2ProtectFlag_GuardRadius`,
/// times 1.5 for a building. The quest moves into the ring
/// `[0.85 r, r]` around the target (0x429710).
pub fn guard_radius(target_is_building: bool, s: &Settings) -> f64 {
    let r = s.protect_flag_guard_radius as f64;
    if target_is_building {
        r * 1.5
    } else {
        r
    }
}

/// `Game::FlagsObserver` scene extender ("FlagsObserver" @0xacc3e4, vt
/// 0x89e5a4, handler 0x596a00): the flags in placement order. Fear flags
/// (obj+0x20) on 0x6ad151 add / 0x6ad152 remove; order flags (obj+0x38) on
/// 0x6ad154 / 0x6ad155; explore flags (obj+0x50) on 0x6ad157 / 0x6ad158.
#[derive(Debug, Clone, PartialEq)]
pub struct FlagsObserver<E> {
    pub fear: Vec<E>,
    pub orders: Vec<E>,
    pub explore: Vec<E>,
}

impl<E> Default for FlagsObserver<E> {
    fn default() -> Self {
        FlagsObserver { fear: Vec::new(), orders: Vec::new(), explore: Vec::new() }
    }
}

impl<E: PartialEq> FlagsObserver<E> {
    /// Apply one event code; returns false for codes it does not handle.
    pub fn on_event(&mut self, code: u32, e: E) -> bool {
        let (list, add) = match code {
            0x6ad151 => (&mut self.fear, true),
            0x6ad152 => (&mut self.fear, false),
            0x6ad154 => (&mut self.orders, true),
            0x6ad155 => (&mut self.orders, false),
            0x6ad157 => (&mut self.explore, true),
            0x6ad158 => (&mut self.explore, false),
            _ => return false,
        };
        if add {
            if !list.contains(&e) {
                list.push(e);
            }
        } else if let Some(i) = list.iter().position(|x| *x == e) {
            list.remove(i);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Purse(f32);
    impl Treasury for Purse {
        fn amount(&self) -> f32 {
            self.0
        }
        fn add(&mut self, d: f32) {
            self.0 += d;
        }
    }

    #[test]
    fn orders_cost_and_raise() {
        let s = Settings::SHIPPED;
        let mut t = Purse(500.0);
        let mut f: OrderFlag<u8, u32> = OrderFlag::default();
        let i = OrderInfo::new(FlagKind::Attack, 300.7, 1, 7u8, &s);
        assert_eq!(i.prize, 300.0);
        assert_eq!(i.days, i32::MAX);
        assert_eq!(f.add_order(i, true, &mut t), AddOutcome::Added);
        assert_eq!(t.0, 200.0);
        // Lowering is refused, raising costs the difference.
        assert_eq!(f.add_order(OrderInfo::new(FlagKind::Attack, 100.0, 1, 7, &s), true, &mut t), AddOutcome::Refused);
        assert_eq!(f.add_order(OrderInfo::new(FlagKind::Attack, 450.0, 1, 7, &s), true, &mut t), AddOutcome::Raised);
        assert_eq!(t.0, 50.0);
        assert_eq!(f.attack_total(), 450.0);
        // Removal does not refund.
        assert!(f.remove_order(7).is_some());
        assert_eq!(t.0, 50.0);
        assert!(f.is_empty());
    }

    #[test]
    fn protect_ticks_pay_per_day() {
        let s = Settings::SHIPPED; // 5 days
        let mut i = OrderInfo::new(FlagKind::Protect, 103.0, 1, 0u8, &s);
        let t = protect_day_tick(&mut i, 2);
        // per = 103 / 5 = 20, two heroes get 10 each, 83 left.
        assert_eq!(t.share, Some(10.0));
        assert_eq!(i.prize, 83.0);
        assert_eq!(i.days, 4);
        let t = protect_day_tick(&mut i, 0);
        assert_eq!(t.share, None);
        assert_eq!(i.prize, 83.0);
        for _ in 0..2 {
            protect_day_tick(&mut i, 0);
        }
        assert!(protect_day_tick(&mut i, 0).expired);
    }

    #[test]
    fn payout_adds_target_gold() {
        // Unit with 50 + 10 gold, 20% stays in the grave: 40 + 8 = 48.
        let (u, debit) = gold_taken([Some(50.0), Some(10.0)], 20.0);
        assert_eq!(u, st((st((50.0 * 80.0) * (0.01f32 as f64)) as f64) + (10.0 * 80.0) * (0.01f32 as f64)));
        assert_eq!(debit[0], -st((50.0 * 80.0) * (0.01f32 as f64)));
        let share = attack_payout(300.0, 3, false, || u, || 0.0).unwrap();
        assert_eq!(share, st(st(u as f64 + 300.0) as f64 / 3.0));
        assert_eq!(attack_payout(300.0, 3, true, || 1e9, || 1e9), Some(100.0));
        assert_eq!(attack_payout(300.0, 0, false, || 0.0, || 0.0), None);
        assert_eq!(split(0.0, 2), None);
    }

    #[test]
    fn fear_emission_and_ticks() {
        let s = Settings::SHIPPED;
        let mut f = FearFlag { info: OrderInfo::new(FlagKind::Fear, 250.0, 1, 0u8, &s), pos: [0.0, 0.0] };
        assert_eq!(f.emission(&s), (st(250.0 * 0.1f32 as f64 * -1.0), 20.0));
        for _ in 0..9 {
            assert!(!f.day_tick());
        }
        assert!(f.day_tick());
    }

    #[test]
    fn observer_lists() {
        let mut o = FlagsObserver::default();
        assert!(o.on_event(0x6ad154, 3u32));
        assert!(o.on_event(0x6ad154, 5));
        assert!(o.on_event(0x6ad155, 3));
        assert_eq!(o.orders, vec![5]);
        assert!(!o.on_event(0x6ad15d, 5));
    }
}
