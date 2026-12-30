//! Game::Building runtime: construction and repair steps, building state,
//! health-percent tracking, attackability, SOS and the brownie mood.
//!
//! Layout of the Building extender (ctor 0x546c90, loader 0x548100, store 0x543280):
//! +0x24 building_value, +0x28 Brownie, +0x4c magic-construction stop flag,
//! +0x50 visual state (starts at 5), +0x74 in_build (starts at 1), +0x75 can_attack,
//! +0xc0 last health percent, +0xc4 one-piece price (starts at -1.0), +0xf8 sos (starts at 24.0),
//! +0xfc sos hit counter, +0x13c has_static.
//!
//! All health math follows the x87 code: work in f64, round to f32 where the
//! game stores to a dword (`m2_sim::num::st`).

use super::consts::BuildingSettings;
use m2_sim::num::{st, Lcg};

/// Utility::ValueBounds<float>: value +4, min +8, max +0xc, has_min +0x10, has_max +0x11.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueBounds {
    /// Current value.
    pub value: f32,
    /// Lower bound, used when `has_min`.
    pub min: f32,
    /// Upper bound, used when `has_max`.
    pub max: f32,
    /// The lower bound applies.
    pub has_min: bool,
    /// The upper bound applies.
    pub has_max: bool,
}

impl ValueBounds {
    /// A value clamped to `[min, max]` (both bounds active).
    pub fn bounded(value: f32, min: f32, max: f32) -> Self {
        let mut v = ValueBounds { value: min, min, max, has_min: true, has_max: true };
        v.set(value);
        v
    }

    /// Clamped store (0x442f50): below the active minimum stores the minimum;
    /// otherwise stores `v` when `v <= hi`, else `hi` (so NaN stores the maximum).
    pub fn set(&mut self, v: f32) {
        let lo = if self.has_min { self.min } else { v };
        let hi = if self.has_max { self.max } else { v };
        if v < lo {
            self.value = lo;
            return;
        }
        self.value = if v <= hi { v } else { hi };
    }

    /// `value + amount` rounded to f32, then the clamped store (0x443010 then 0x442f50).
    pub fn add(&mut self, amount: f32) {
        self.set(st(self.value as f64 + amount as f64));
    }

    /// Health percent as the x87 code computes it: `value / max * 100` in f64, not rounded.
    pub fn percent(&self) -> f64 {
        self.value as f64 / self.max as f64 * 100.0
    }
}

/// Health added per quant by one repairing peasant: `f32(delta * m2Repair_Speed)` (RepairBuildingTask 0x51bdea).
pub fn repair_amount(delta: f32, s: &BuildingSettings) -> f32 {
    st(delta as f64 * s.repair_speed as f64)
}

/// One repair step of one peasant (RepairBuildingTask 0x51bb70): returns `true`
/// (task done) when `max <= value`, otherwise adds [`repair_amount`].
pub fn repair_step(health: &mut ValueBounds, delta: f32, s: &BuildingSettings) -> bool {
    if health.max <= health.value {
        return true;
    }
    health.add(repair_amount(delta, s));
    false
}

/// Health a `magic_construction` building gives itself per quant: `f32(delta * m2MagicRepair_Speed)` (0x549af5).
pub fn magic_construction_amount(delta: f32, s: &BuildingSettings) -> f32 {
    st(delta as f64 * s.magic_repair_speed as f64)
}

/// Building state code returned by 0x5448e0 and sent with notify 0x5d {old, new}.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum BuildingState {
    /// Built and health >= 95 % (0x542f10).
    Ready = 0,
    /// First construction (in_build and upgrade level 0, 0x544290).
    Constructing = 1,
    /// Built, 5 % <= health < 95 % (0x5442b0).
    Damaged = 2,
    /// Built, health < 5 % (0x544380).
    Ruined = 3,
    /// Upgrade in progress (in_build and upgrade level > 0, 0x544400).
    Upgrading = 4,
    /// None of the above (health NaN); also the value +0x50 starts with.
    Other = 5,
}

/// State test of 0x5448e0, in that order. `upgrade` is Upgrades+0x208 (0 when the entity has no Upgrades).
pub fn building_state(in_build: bool, upgrade: i32, hp_percent: f64) -> BuildingState {
    if in_build && upgrade > 0 {
        return BuildingState::Upgrading;
    }
    if !in_build && hp_percent >= 95.0 {
        return BuildingState::Ready;
    }
    if in_build && upgrade == 0 {
        return BuildingState::Constructing;
    }
    // 0x5442b0 / 0x544380 only count a building that is built or upgrading, so an in_build
    // building with a negative level falls through to 5.
    if in_build {
        return BuildingState::Other;
    }
    if (5.0..95.0).contains(&hp_percent) {
        return BuildingState::Damaged;
    }
    if hp_percent < 5.0 {
        return BuildingState::Ruined;
    }
    BuildingState::Other
}

/// Notify 9 (quant) on the building, before the quant body (0x54b0f4): `can_attack`
/// becomes true once health percent is strictly above m2Building_CanBeAttacked; it never goes back.
pub fn update_can_attack(can_attack: &mut bool, hp_percent: f64, s: &BuildingSettings) {
    if hp_percent > s.can_be_attacked as f64 {
        *can_attack = true;
    }
}

/// Hit counter of the SOS (notify 0x47 with an attacker, 0x54b139).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SosCounter {
    /// Building +0xfc; counts hits that had an attacker.
    pub hits: i32,
}

impl SosCounter {
    /// Counts one hit and returns `true` when the SOS fires: every n-th hit
    /// (`hits % m2BuildingSOSCounter == 0`, C remainder) while health percent is
    /// below m2BuildingSOS (or NaN). The game divides by zero when the counter setting is 0; this returns `false`.
    pub fn on_hit(&mut self, hp_percent: f64, s: &BuildingSettings) -> bool {
        self.hits = self.hits.wrapping_add(1);
        if s.sos_counter == 0 {
            return false;
        }
        self.hits.wrapping_rem(s.sos_counter) == 0 && !(hp_percent >= s.sos as f64)
    }
}

/// Arguments of the ProtectEntityTask an SOS gives to a unit inside (0x54b4db..0x54b504),
/// in call order: two constants and m2BuildingSOSTime. Meaning of the first two is not traced.
pub fn sos_protect_task_args(s: &BuildingSettings) -> [f32; 3] {
    [f32::from_bits(0x4123_3334), 12.0, s.sos_time]
}

/// What a health-percent change does (end of 0x549820 and of the hit handler 0x548fc0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HpChange {
    /// Change below 1e-6 percent points: nothing runs.
    None,
    /// Health percent <= 0 (or NaN): 0x547eb0 runs (pieces fall off, death); `last` is not updated.
    Destroyed,
    /// Health percent >= last: 0x547a30 runs (pieces appear; construction completes at 100 %).
    Rising,
    /// Health percent < last: 0x5485c0 runs (pieces break off).
    Falling,
}

/// Result of one health-percent update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HpUpdate {
    /// Which handler ran.
    pub change: HpChange,
    /// Health percent as stored (f32).
    pub percent: f32,
    /// The stored percent before this update (+0xc0). The rising and falling
    /// handlers (0x547a30, 0x5485c0) run before +0xc0 is written and read
    /// this value (the piece price +0xc4 = (P - last) / pieces, minimum 1e-7).
    pub prev: f32,
    /// Health percent fell below 95 % from at or above 95 % (extra block 0x549d49, which needs has_static).
    pub crossed_below_95: bool,
    /// Construction finished in this update (0x544420): only for `Rising` with in_build and percent >= 100.
    pub completed: bool,
    /// Direction handed to the piece handlers (normalised, before the cosmetic scaling).
    pub impulse: [f32; 3],
}

/// Building +0xc0 `lastupdatedhealthpercent` and the logic around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HpTracker {
    /// Last stored health percent.
    pub last: f32,
}

impl HpTracker {
    /// Runs the health-percent check of 0x549820 (per quant, `hit` = zero) or of the hit handler
    /// 0x548fc0 (`hit` = hit direction). On a real change the fire thresholds run first
    /// (0x547320 with the stored and the new percent, 0x549c98 / 0x5490ff): crossing 25, 50 or
    /// 75 % in either direction starts effects that make one synced draw per effect node with
    /// variants (0x71bc50 -> 0x71bfb0 -> 0x71bcc0); the caller does that in `fire(last, pct, rng)`.
    /// Then 0x542f80 always runs: with a zero `hit` it makes three synced draws (see
    /// [`piece_direction`]). `reloaded`: Building +0x80 is set, so 0x546400 ran first and the
    /// percent is re-read from its f32 store (0x549c43 / 0x5490ae) before the change test.
    pub fn update(
        &mut self,
        health: &ValueBounds,
        in_build: bool,
        hit: [f32; 3],
        reloaded: bool,
        fire: &mut dyn FnMut(f32, f32, &mut Lcg),
        rng: &mut Lcg,
    ) -> HpUpdate {
        let p = health.percent();
        let pct = st(p);
        let p = if reloaded { pct as f64 } else { p };
        let prev = self.last;
        let mut out = HpUpdate { change: HpChange::None, percent: pct, prev, crossed_below_95: false, completed: false, impulse: hit };
        let d = (self.last as f64 - p).abs();
        if d < 1e-6f32 as f64 {
            return out;
        }
        fire(self.last, pct, rng);
        out.crossed_below_95 = (pct as f64) < 95.0 && self.last as f64 >= 95.0;
        out.impulse = piece_direction(hit, rng);
        if !(pct > 0.0) {
            out.change = HpChange::Destroyed;
            return out;
        }
        if pct < self.last {
            out.change = HpChange::Falling;
        } else {
            out.change = HpChange::Rising;
            out.completed = in_build && health.percent() >= 100.0;
        }
        self.last = pct;
        out
    }
}

/// Health percents at which fire effects start and stop (0x547320).
pub const FIRE_THRESHOLDS: [u8; 3] = [25, 50, 75];

/// Name prefix of the fire effects of one threshold ("fire_25_" ...); the
/// FXAttachment effects whose tag name starts with it belong to it.
pub fn fire_prefix(threshold: u8) -> String {
    format!("fire_{threshold}_")
}

/// What the fire-threshold handler 0x547320(last, pct) does to a building's
/// fire effects (FXAttachment extender, created when missing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireChange {
    /// Nothing (in_build at upgrade level 0, i.e. the first construction,
    /// or no threshold crossed).
    None,
    /// Health fell: start the effects of these thresholds (0x547100 with
    /// [`fire_prefix`]; each start makes one synced draw per effect node
    /// with variants).
    Start(Vec<u8>),
    /// Health rose: stop every effect named with these thresholds' prefixes
    /// (0x71bc50).
    Stop(Vec<u8>),
    /// Stop every effect named fire_25_, fire_50_ or fire_75_ (an upgrade is
    /// being built, or health is at or below 0.001 %).
    ClearAll,
}

/// The decision of 0x547320(last, pct) [O]. `in_build` is Building +0x74 and
/// `upgrade_level` the Upgrades level 0x543a40 (+0x208). Health counts as
/// present when `pct > 0.001` (NaN too). Falling (`pct <= last`): threshold
/// `t` starts when `last >= t && pct < t`. Rising: it stops when
/// `last < t && pct >= t`.
pub fn fire_change(last: f32, pct: f32, in_build: bool, upgrade_level: i32) -> FireChange {
    if in_build {
        if upgrade_level == 0 {
            return FireChange::None;
        }
        if upgrade_level > 0 {
            return FireChange::ClearAll;
        }
    }
    if !(pct > 0.001 || pct.is_nan()) {
        return FireChange::ClearAll;
    }
    let ts = FIRE_THRESHOLDS.iter().copied();
    let list: Vec<u8> = if pct <= last {
        ts.filter(|&t| last >= t as f32 && pct < t as f32).collect()
    } else {
        ts.filter(|&t| last < t as f32 && pct >= t as f32).collect()
    };
    match (list.is_empty(), pct <= last) {
        (true, _) => FireChange::None,
        (false, true) => FireChange::Start(list),
        (false, false) => FireChange::Stop(list),
    }
}

/// geometry.dll `Vec3::K`, the unit z vector, used when a direction is too short to normalise.
pub const VEC3_K: [f32; 3] = [0.0, 0.0, 1.0];

/// Direction for flying pieces (0x542f80). A `hit` with `len² > 0` is normalised. Otherwise
/// (zero or NaN, `test ah,5; jp` at 0x542ff6) three synced draws r1, r2, r3 (in that order) give
/// `x = 5 - (r3>>8)%10`, `y = 5 - (r2>>8)%10`, `z = -5 - ((r1>>8)%10)%5`, normalised. A vector
/// with `len² <= 1e-10` (f32 at 0x9b92c4; tests 0x542ff8, 0x54314d) is not normalised: the result
/// is [`VEC3_K`] (0x54317d).
pub fn piece_direction(hit: [f32; 3], rng: &mut Lcg) -> [f32; 3] {
    let len2 = hit[0] as f64 * hit[0] as f64 + hit[1] as f64 * hit[1] as f64 + hit[2] as f64 * hit[2] as f64;
    let v = if !(len2 > 0.0) {
        let r1 = rng.next_raw();
        let r2 = rng.next_raw();
        let r3 = rng.next_raw();
        [
            st(5.0 - ((r3 >> 8) % 10) as f64),
            st(5.0 - ((r2 >> 8) % 10) as f64),
            st(-5.0 - (((r1 >> 8) % 10) % 5) as f64),
        ]
    } else {
        hit
    };
    let l2 = v[0] as f64 * v[0] as f64 + v[1] as f64 * v[1] as f64 + v[2] as f64 * v[2] as f64;
    if !(l2 > 1e-10f32 as f64) {
        return VEC3_K;
    }
    let inv = 1.0 / l2.sqrt();
    [st(v[0] as f64 * inv), st(v[1] as f64 * inv), st(v[2] as f64 * inv)]
}

/// The impulse a breaking piece gets (0x542f80 after [`piece_direction`], 0x543194): the unit
/// direction times 256, or, when the percent fell by `d = last - pct` (an f32 store), times
/// `(d^0.33 + 1) * 256` (`_CIpow` 0x7f39d0 with the double at 0x897588, 1.0 at 0x87ff80, 256 at
/// 0x8974d0), in x87 precision, each component stored as f32 [O]. [R av2i-45456] the ogre's
/// 500 damage on a 700 hp peasant_house1 (d = 71.43) gives |J| 1303.17, the collapse after it
/// (d = 28.57) 1029.92.
pub fn piece_impulse(dir: [f32; 3], last: f32, pct: f32) -> [f32; 3] {
    let d = st(last as f64 - pct as f64);
    let k = if d > 0.0 { (libm::pow(d as f64, 0.33f32 as f64) + 1.0) * 256.0 } else { 256.0 };
    dir.map(|x| st(x as f64 * k))
}

/// One grass cell in the margin ring around a new building's construct box (0x545cc4):
/// one synced draw, percent = trunc(0.5 * ((r >> 8) % 200)), cleared when below
/// m2GrassRemoveProb. The 0.5 factor is inferred from the x87 stack. Returns `true` when cleared.
pub fn grass_margin_cleared(rng: &mut Lcg, s: &BuildingSettings) -> bool {
    let k = (rng.next_raw() >> 8) % 200;
    let percent = m2_sim::num::trunc0(0.5 * k as f64);
    (percent as f64) < s.grass_remove_prob as f64
}

/// Game::Utils::Brownie at Building +0x28 (ctor 0x4c8f00): the building's mood.
/// Mood starts at 80 with a lower bound of 0 and no upper bound; `max` (100) is only a scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brownie {
    /// Mood (ValueBounds at +0x2c of the Building).
    pub mood: ValueBounds,
    /// Repair factor at Brownie +0x18 (starts at 1.0).
    pub factor: f32,
}

impl Default for Brownie {
    fn default() -> Self {
        Brownie { mood: ValueBounds { value: 80.0, min: 0.0, max: 100.0, has_min: true, has_max: false }, factor: 1.0 }
    }
}

impl Brownie {
    /// Per building quant (0x4c9150, called from 0x549820), skipped while the visual state is 5:
    /// at full health (`|1 - hp| <= 1e-5`) the mood is set to 100; otherwise it falls by
    /// `max / m2Brownie_UnhappyTime * factor * delta * (1 - hp)` with `hp = value / max` of the health.
    pub fn quant(&mut self, health: &ValueBounds, delta: f32, visual_state: u32, s: &BuildingSettings) {
        if visual_state == 5 {
            return;
        }
        let f = 1.0 - health.value as f64 / health.max as f64;
        if f.abs() <= 1e-5f32 as f64 {
            self.mood.set(100.0);
            return;
        }
        let a = self.mood.max as f64 / s.brownie_unhappy_time as f64 * self.factor as f64 * delta as f64;
        self.mood.set(st(self.mood.value as f64 - a * f));
    }

    /// Mood boost of a repair step (0x543c70, RepairBuildingTask): mood += m2Repair_DeltaMood,
    /// then `factor *= k` and `factor` snaps back to 1.0 when within 0.01 of it (0x4c8df0).
    pub fn on_repair(&mut self, k: f32, s: &BuildingSettings) {
        self.cheer(s);
        self.factor = st(k as f64 * self.factor as f64);
        if (self.factor as f64 - 1.0).abs() <= 0.01f32 as f64 {
            self.factor = 1.0;
        }
    }

    /// RepairBuildingTask OnStop 0x51bac0: `factor *= 2` through 0x4c8df0.
    pub fn on_repair_stop(&mut self) {
        self.factor = st(2.0 * self.factor as f64);
        if (self.factor as f64 - 1.0).abs() <= 0.01f32 as f64 {
            self.factor = 1.0;
        }
    }

    /// Mood boost without the factor (0x543c40, called from 0x4e4cf0).
    pub fn cheer(&mut self, s: &BuildingSettings) {
        self.mood.set(st(self.mood.value as f64 + s.repair_delta_mood as f64));
    }
}

/// Seconds a construction needs with `peasants` repairing from `start` to `max` health and
/// quant length `delta` (each quant adds `f32(delta*speed)` per peasant and rounds to f32).
/// Returns the number of quants; `None` when no progress is possible.
pub fn quants_to_complete(start: f32, max: f32, peasants: u32, delta: f32, s: &BuildingSettings) -> Option<u32> {
    let step = repair_amount(delta, s);
    if !(step > 0.0) || peasants == 0 {
        return None;
    }
    let mut h = ValueBounds::bounded(start, 0.0, max);
    let mut n = 0u32;
    while h.value < h.max {
        for _ in 0..peasants {
            if repair_step(&mut h, delta, s) {
                break;
            }
        }
        n += 1;
        if n > 10_000_000 {
            return None;
        }
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    #[test]
    fn piece_impulses_grow_with_the_fall() {
        // [R av2i-45456] the ogre's two blows on peasant_house1.
        let dir = piece_direction([1004.78, -829.86, 0.0], &mut Lcg::new(1));
        let len = |v: [f32; 3]| (v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>()).sqrt();
        let pct = st(100.0 - 500.0 / 7.0);
        assert!((len(piece_impulse(dir, 100.0, pct)) - 1303.171).abs() < 0.01);
        assert!((len(piece_impulse(dir, pct, 0.0)) - 1029.923).abs() < 0.01);
        assert_eq!(piece_impulse([0.0, 0.0, 1.0], 50.0, 60.0), [0.0, 0.0, 256.0]);
    }

    #[test]
    fn fire_thresholds() {
        assert_eq!(fire_change(80.0, 40.0, false, 0), FireChange::Start(vec![50, 75]));
        assert_eq!(fire_change(25.0, 24.9, false, 0), FireChange::Start(vec![25]));
        assert_eq!(fire_change(40.0, 75.0, false, 0), FireChange::Stop(vec![50, 75]));
        assert_eq!(fire_change(30.0, 31.0, false, 0), FireChange::None);
        assert_eq!(fire_change(30.0, 0.0, false, 0), FireChange::ClearAll);
        assert_eq!(fire_change(30.0, 10.0, true, 0), FireChange::None);
        assert_eq!(fire_change(30.0, 10.0, true, 2), FireChange::ClearAll);
    }

    use super::*;

    #[test]
    fn clamp_matches_0x442f50() {
        let mut v = ValueBounds::bounded(50.0, 0.0, 100.0);
        v.add(60.0);
        assert_eq!(v.value, 100.0);
        v.add(-250.0);
        assert_eq!(v.value, 0.0);
        v.set(f32::NAN);
        assert_eq!(v.value, 100.0);
        let mut open = ValueBounds { value: 1.0, min: 0.0, max: 100.0, has_min: true, has_max: false };
        open.add(500.0);
        assert_eq!(open.value, 501.0);
    }

    #[test]
    fn repair_rounds_to_f32() {
        let s = BuildingSettings::default();
        assert_eq!(repair_amount(0.1, &s), st(0.1f32 as f64 * 45.0));
        assert_eq!(magic_construction_amount(0.1, &s), st(0.1f32 as f64 * 15.0));
        let mut h = ValueBounds::bounded(10.0, 0.0, 12.0);
        assert!(!repair_step(&mut h, 0.1, &s));
        assert_eq!(h.value, 12.0);
        assert!(repair_step(&mut h, 0.1, &s));
        // 1000 HP from 0 by 2 peasants at 45/s with 0.1 s quants: 9 per quant -> 112 quants.
        assert_eq!(quants_to_complete(0.0, 1000.0, 2, 0.1, &s), Some(112));
    }

    #[test]
    fn states() {
        use BuildingState::*;
        assert_eq!(building_state(true, 0, 50.0), Constructing);
        assert_eq!(building_state(true, 1, 99.0), Upgrading);
        assert_eq!(building_state(false, 0, 95.0), Ready);
        assert_eq!(building_state(false, 2, 94.9), Damaged);
        assert_eq!(building_state(false, 0, 5.0), Damaged);
        assert_eq!(building_state(false, 0, 4.99), Ruined);
        assert_eq!(building_state(false, 0, f64::NAN), Other);
        // 0x544290 tests level == 0, not <= 0 (REA exe-decomp 0x5448e0.c).
        assert_eq!(building_state(true, -1, 50.0), Other);
        assert_eq!(building_state(true, -1, 1.0), Other);
    }

    #[test]
    fn can_attack_and_sos() {
        let s = BuildingSettings::default();
        let mut ca = false;
        update_can_attack(&mut ca, 12.0, &s);
        assert!(!ca);
        update_can_attack(&mut ca, 12.01, &s);
        assert!(ca);
        update_can_attack(&mut ca, 1.0, &s);
        assert!(ca);
        let mut c = SosCounter::default();
        assert!(!c.on_hit(10.0, &s));
        assert!(c.on_hit(10.0, &s));
        assert!(!c.on_hit(10.0, &s));
        assert!(!c.on_hit(50.0, &s));
        assert_eq!(c.hits, 4);
        assert_eq!(sos_protect_task_args(&s)[0].to_bits(), 0x4123_3334);
    }

    #[test]
    fn piece_draws_use_three_values() {
        let mut a = Lcg::new(12345);
        let mut b = Lcg::new(12345);
        let d = piece_direction([0.0; 3], &mut a);
        let r1 = b.next_raw();
        let r2 = b.next_raw();
        let r3 = b.next_raw();
        assert_eq!(a, b);
        let x = 5.0 - ((r3 >> 8) % 10) as f64;
        let y = 5.0 - ((r2 >> 8) % 10) as f64;
        let z = -5.0 - (((r1 >> 8) % 10) % 5) as f64;
        let l = (x * x + y * y + z * z).sqrt();
        assert_eq!(d, [st(x * (1.0 / l)), st(y * (1.0 / l)), st(z * (1.0 / l))]);
        assert!(d[2] < 0.0);
        let mut c = Lcg::new(1);
        let _ = piece_direction([3.0, 0.0, 4.0], &mut c);
        assert_eq!(c, Lcg::new(1));
        // too short to normalise: the unit z vector, no draw; NaN draws
        assert_eq!(piece_direction([1e-6, 0.0, 0.0], &mut c), VEC3_K);
        assert_eq!(c, Lcg::new(1));
        let _ = piece_direction([f32::NAN, 0.0, 0.0], &mut c);
        assert_eq!(c.counter, Lcg::new(1).counter + 3);
    }

    #[test]
    fn hp_tracker() {
        let mut rng = Lcg::new(7);
        let mut t = HpTracker { last: 50.0 };
        let mut h = ValueBounds::bounded(500.0, 0.0, 1000.0);
        let mut fired = Vec::new();
        let mut fire = |last: f32, pct: f32, _: &mut Lcg| fired.push((last, pct));
        let u = t.update(&h, true, [0.0; 3], false, &mut fire, &mut rng);
        assert_eq!(u.change, HpChange::None);
        assert_eq!(rng, Lcg::new(7));
        h.value = 1000.0;
        let u = t.update(&h, true, [0.0; 3], false, &mut fire, &mut rng);
        assert_eq!(u.change, HpChange::Rising);
        assert_eq!(u.prev, 50.0);
        assert!(u.completed);
        assert_eq!(rng.counter, Lcg::new(7).counter + 3);
        h.value = 900.0;
        let u = t.update(&h, false, [1.0, 0.0, 0.0], false, &mut fire, &mut rng);
        assert_eq!(u.change, HpChange::Falling);
        assert_eq!(u.prev, 100.0);
        assert!(u.crossed_below_95);
        h.value = 0.0;
        let u = t.update(&h, false, [1.0, 0.0, 0.0], false, &mut fire, &mut rng);
        assert_eq!(u.change, HpChange::Destroyed);
        assert_eq!(t.last, 90.0);
        drop(fire);
        assert_eq!(fired, vec![(50.0, 100.0), (100.0, 90.0), (90.0, 0.0)]);
    }

    #[test]
    fn grass_draw() {
        let s = BuildingSettings::default();
        let mut a = Lcg::new(99);
        let mut b = Lcg::new(99);
        let cleared = grass_margin_cleared(&mut a, &s);
        let k = (b.next_raw() >> 8) % 200;
        assert_eq!(cleared, (k / 2) < 30);
        assert_eq!(a, b);
    }

    #[test]
    fn brownie() {
        let s = BuildingSettings::default();
        let mut b = Brownie::default();
        let full = ValueBounds::bounded(1000.0, 0.0, 1000.0);
        b.quant(&full, 0.1, 0, &s);
        assert_eq!(b.mood.value, 100.0);
        let half = ValueBounds::bounded(500.0, 0.0, 1000.0);
        b.quant(&half, 0.1, 0, &s);
        assert_eq!(b.mood.value, st(100.0 - 100.0 / 60.0 * 1.0 * 0.1f32 as f64 * 0.5));
        b.quant(&half, 0.1, 5, &s);
        b.on_repair(1.005, &s);
        assert_eq!(b.factor, 1.0);
        b.on_repair(2.0, &s);
        assert_eq!(b.factor, 2.0);
        assert!(b.mood.value > 100.0);
    }
}
