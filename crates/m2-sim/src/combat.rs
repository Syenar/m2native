//! Combat rules: RPG stats, hit computation, health, levels, missiles and
//! knockback. Traced from Majesty2.exe; see docs/simulation.md §4.

use crate::num::{st, trunc0, Lcg};

/// Damage channels: 0 melee, 1 missile, 2 magic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Melee = 0,
    Missile = 1,
    Magic = 2,
}

impl Channel {
    /// `used_skill` in unit_actions.xml. "melee" and "ranged" sit in the
    /// UnitAction loader's string pool (0x88c0c7, 0x88c14f); "magic" is
    /// inferred. Any unknown skill string maps to melee.
    pub fn from_skill(s: &str) -> Self {
        match s {
            "ranged" => Channel::Missile,
            "magic" => Channel::Magic,
            _ => Channel::Melee,
        }
    }
}

/// One RPG stat block (`RPGParams`, 0x68 bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// str, agi, int, sta
    pub stat: [f32; 4],
    pub max_health: f32,
    pub max_mana: f32,
    pub movement: f32,
    pub dps: [f32; 3],
    pub defence: [f32; 3],
    pub frequency_factor: f32,
}

impl Stats {
    pub const ZERO_ADD: Stats = Stats { stat: [0.0; 4], max_health: 0.0, max_mana: 0.0, movement: 1.0, dps: [0.0; 3], defence: [0.0; 3], frequency_factor: 1.0 };
}

/// The base, random and cached (buff) blocks plus level.
#[derive(Debug, Clone)]
pub struct Rpg {
    pub base: Stats,
    pub rnd: Stats,
    pub cache: Stats,
    pub hero: bool,
    pub level: u32,
}

pub const MIN_DPS: f32 = 1.0; // m2MinDPS

impl Rpg {
    pub fn new(base: Stats, hero: bool, level: u32) -> Self {
        let z = Stats { stat: [0.0; 4], ..Stats::ZERO_ADD };
        Rpg { base, rnd: z, cache: z, hero, level }
    }
    fn lhp(&self) -> f64 {
        if self.hero { (self.level as f64 + 2.0) * 1.2 } else { 1.0 }
    }
    fn ld(&self) -> f64 {
        if self.hero { (self.level as f64 + 5.0) * 0.07 } else { 1.0 }
    }
    /// 0x66ca40
    pub fn max_health(&self) -> f32 {
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        st((b.max_health as f64 + b.stat[3] as f64 + r.stat[3] as f64) * self.lhp() + (c.max_health as f64 + c.stat[3] as f64))
    }
    /// 0x66cac0
    pub fn max_mana(&self) -> f32 {
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        st((b.max_mana as f64 + b.stat[2] as f64 + r.stat[2] as f64) * self.lhp() + (c.max_mana as f64 + c.stat[2] as f64))
    }
    /// 0x66cb40: the channel's stat is str/agi/int.
    pub fn dps(&self, ch: Channel) -> f32 {
        let i = ch as usize;
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        let v = st((b.dps[i] as f64 + b.stat[i] as f64 + r.stat[i] as f64) * self.ld() + c.dps[i] as f64 + c.stat[i] as f64);
        if MIN_DPS > v || v.is_nan() { MIN_DPS } else { v }
    }
    /// Negative and NaN defence count as 0.
    pub fn defence(&self, ch: Channel) -> f32 {
        let v = self.base.defence[ch as usize] + self.cache.defence[ch as usize];
        if v >= 0.0 { v } else { 0.0 }
    }
    pub fn frequency_factor(&self) -> f32 {
        st(self.cache.frequency_factor as f64 * self.base.frequency_factor as f64)
    }
}

/// `m2LevelUpSpeed`: 1.0 in code; the shipped m2gameconst.con sets 6.
pub const LEVEL_UP_SPEED: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub dmg: f32,
    pub exp: f32,
}

/// `ComputeHit` (0x4d2730). `anim_duration` is the attacker's current clip
/// duration (0 without a work-state clip). In `Execute` the divisor is
/// `ff * weapon.timeDiff`, so pass `weapon_time_diff` (1 for every shipped
/// weapon).
pub fn compute_hit(att: &Rpg, tgt: &Rpg, ch: Channel, skill_mod: f32, weapon_time_diff: f32, anim_duration: f32, level_up_speed: f32) -> Hit {
    let ff = att.frequency_factor();
    let divisor = st(ff as f64 * weapon_time_diff as f64);
    let raw = st(ff as f64 * att.dps(ch) as f64 * skill_mod as f64 / divisor as f64);
    let dmg = st((55.0 / (tgt.defence(ch) as f64 + 50.0) - 0.1) * raw as f64);
    let lvl = (1.0 + 0.1 * (tgt.level as f64 - att.level as f64)).max(1.0);
    let exp = st((anim_duration as f64 + 1.0) * level_up_speed as f64 * lvl);
    Hit { dmg, exp }
}

/// A heal ignores defence: `dmg = -raw`.
pub fn compute_heal(att: &Rpg, ch: Channel, skill_mod: f32) -> f32 {
    -st(att.dps(ch) as f64 * skill_mod as f64)
}

/// `Health` (0x56d260).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub locked: bool,
}

impl Health {
    pub fn new(max: f32) -> Self {
        Health { value: max, min: 0.0, max, locked: false }
    }
    /// Returns the applied change, if any.
    pub fn set_value(&mut self, v: f32, force: bool) -> Option<f32> {
        if self.locked && !force || v == self.value {
            return None;
        }
        let old = self.value;
        self.value = v.clamp(self.min, self.max);
        Some(self.value - old)
    }
    pub fn add(&mut self, d: f32) -> Option<f32> {
        let v = st(self.value as f64 + d as f64).clamp(self.min, self.max);
        self.set_value(v, false)
    }
    /// On level-up the ratio is kept.
    pub fn set_max(&mut self, max: f32) {
        let ratio = if self.max > 0.0 { self.value / self.max } else { 1.0 };
        self.max = max;
        self.value = st(ratio as f64 * max as f64);
    }
    pub fn alive(&self) -> bool {
        self.value > 0.0
    }
}

/// Experience thresholds (`SetMaxLevel` 0x56a890): `P[i] = 2(i+4)^2 + 50`.
pub fn level_threshold(i: u32) -> f32 {
    (2 * (i + 4) * (i + 4) + 50) as f32
}

/// `CheckLevelUp` (0x56a160). Returns true when the level changed.
pub fn check_level_up(level: &mut u32, exp: &mut f32, max_level: u32) -> bool {
    let start = *level;
    while *level < max_level && *exp >= level_threshold(*level + 1) {
        *exp -= level_threshold(*level + 1);
        *level += 1;
        if *level == max_level {
            *exp = 0.0;
        }
    }
    *level != start
}

/// Knockback force from the synced RNG: [300, 800).
pub fn knockback_force(rng: &mut Lcg) -> f32 {
    st(300.0 + (rng.next_raw() >> 8) as f64 * 2.9802322e-05)
}

/// Cooldown end in game ms (`Execute`).
pub fn cooldown_end(now_ms: u32, cd_s: f32) -> u32 {
    now_ms.wrapping_add(trunc0(cd_s as f64 * 1000.0) as u32)
}

/// Missile ballistic arc (0x723420): height at planar distance `s` from the start.
pub fn missile_z(start_z: f32, aim_dz: f32, d2: f32, s: f32) -> f32 {
    let k = 0.01 * (d2 as f64).powf(0.04);
    let slope = (k * d2 as f64 + aim_dz as f64) / (d2 as f64).sqrt();
    st(start_z as f64 + slope * s as f64 - k * (s as f64) * (s as f64))
}

pub const MISSILE_VELOCITY: f32 = 13.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Rpg {
        let mut b = Stats::ZERO_ADD;
        b.stat = [0.0; 4];
        b.max_health = 100.0;
        b.dps = [8.0, 0.0, 0.0];
        Rpg::new(b, false, 1)
    }

    #[test]
    fn defence_curve() {
        let a = guard();
        let mut t = guard();
        let h = compute_hit(&a, &t, Channel::Melee, 1.0, 1.0, 0.0, 1.0);
        assert!((h.dmg - 8.0).abs() < 1e-5); // m(0) = 1
        t.base.defence[0] = 200.0;
        let h = compute_hit(&a, &t, Channel::Melee, 1.0, 1.0, 0.0, 1.0);
        assert!((h.dmg - 0.96).abs() < 1e-5); // m(200) = 0.12
        assert_eq!(h.exp, 1.0);
    }

    #[test]
    fn min_dps_and_heal() {
        let mut a = guard();
        a.base.dps = [0.2, 0.0, 0.0];
        assert_eq!(a.dps(Channel::Melee), 1.0);
        assert_eq!(compute_heal(&guard(), Channel::Melee, 2.0), -16.0);
    }

    #[test]
    fn hero_growth() {
        let mut b = Stats::ZERO_ADD;
        b.stat = [5.0, 0.0, 0.0, 10.0];
        b.max_health = 50.0;
        b.dps = [10.0, 0.0, 0.0];
        let r = Rpg::new(b, true, 3);
        assert_eq!(r.max_health(), 60.0 * 6.0);
        assert!((r.dps(Channel::Melee) - 15.0 * 8.0 * 0.07).abs() < 1e-4);
    }

    #[test]
    fn levels() {
        assert_eq!(level_threshold(2), 122.0);
        let (mut l, mut e) = (1u32, 122.0 + 148.0 + 5.0);
        assert!(check_level_up(&mut l, &mut e, 10));
        assert_eq!((l, e), (3, 5.0));
    }

    #[test]
    fn health_locks_and_clamps() {
        let mut h = Health::new(100.0);
        assert_eq!(h.add(-150.0), Some(-100.0));
        assert!(!h.alive());
        h.locked = true;
        assert_eq!(h.add(10.0), None);
    }

    #[test]
    fn knockback_range() {
        let mut r = Lcg::new(12345);
        for _ in 0..1000 {
            let f = knockback_force(&mut r);
            assert!((300.0..800.0).contains(&f));
        }
    }
}
