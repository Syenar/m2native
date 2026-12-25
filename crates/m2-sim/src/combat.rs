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
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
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
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Rpg {
    pub base: Stats,
    pub rnd: Stats,
    pub cache: Stats,
    pub hero: bool,
    pub level: u32,
}

pub const MIN_DPS: f32 = 1.0; // m2MinDPS
/// `m2ManaAndHealthGrowLevelFactor` (f32 1.2 at 0xad0510).
pub const HEALTH_GROW: f32 = 1.2;
/// `m2DPSGrowLevelFactor` (f32 0.07 at 0xad0540).
pub const DPS_GROW: f32 = 0.07;

impl Rpg {
    pub fn new(base: Stats, hero: bool, level: u32) -> Self {
        let z = Stats { stat: [0.0; 4], ..Stats::ZERO_ADD };
        Rpg { base, rnd: z, cache: z, hero, level }
    }
    /// `(level + 2) * m2ManaAndHealthGrowLevelFactor` for heroes, stored to
    /// f32 (0x66ca67..0x66ca7d; the factor is the f32 at 0xad0510).
    fn lhp(&self) -> f64 {
        if self.hero { st((self.level as f64 + 2.0) * HEALTH_GROW as f64) as f64 } else { 1.0 }
    }
    /// `(level + 5) * m2DPSGrowLevelFactor` for heroes, stored to f32
    /// (0x66cbd0..0x66cbeb; the factor is the f32 at 0xad0540).
    fn ld(&self) -> f64 {
        if self.hero { st((self.level as f64 + 5.0) * DPS_GROW as f64) as f64 } else { 1.0 }
    }
    /// 0x66ca40: `((rnd.sta + base.sta) + base.maxHealth) * Lhp + cache`,
    /// where the cache part is the two cache getters' sum (the first stored
    /// to f32). The result stays in the register; callers store it.
    pub fn max_health(&self) -> f32 {
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        let cache = st(c.max_health as f64) as f64 + c.stat[3] as f64;
        st(((r.stat[3] as f64 + b.stat[3] as f64) + b.max_health as f64) * self.lhp() + cache)
    }
    /// 0x66cac0, the same shape over intellect and maxMana.
    pub fn max_mana(&self) -> f32 {
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        let cache = st(c.max_mana as f64) as f64 + c.stat[2] as f64;
        st(((r.stat[2] as f64 + b.stat[2] as f64) + b.max_mana as f64) * self.lhp() + cache)
    }
    /// 0x66cb40: `((base.dps + st(base.stat + rnd.stat)) * Ld + cache.dps) +
    /// st(cache.stat)`, stored to f32, at least `m2MinDPS` (NaN gives the
    /// minimum). The channel's stat is str/agi/int.
    pub fn dps(&self, ch: Channel) -> f32 {
        let i = ch as usize;
        let (b, r, c) = (&self.base, &self.rnd, &self.cache);
        let s = st(b.stat[i] as f64 + r.stat[i] as f64) as f64;
        let v = st(((b.dps[i] as f64 + s) * self.ld() + c.dps[i] as f64) + st(c.stat[i] as f64) as f64);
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

/// The f32 constant 0.1 (0x882d90) ComputeHit uses.
const TENTH: f64 = 0.1f32 as f64;

/// `m2LevelUpSpeed`: 1.0 in code; the shipped m2gameconst.con sets 6.
pub const LEVEL_UP_SPEED: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub dmg: f32,
    pub exp: f32,
    /// The raw value before defence (hit +0xbc).
    pub raw: f32,
}

/// `ComputeHit` (0x4d2730). `anim_duration` is the attacker's current clip
/// duration as `Duration(entry speed)` returns it in st(0) (0x4c8250 ->
/// animator vt+0x18), not rounded ([`clip_duration`]); 0 without a
/// work-state clip. In `Execute` the divisor is
/// `ff * weapon.timeDiff`, so pass `weapon_time_diff` (1 for every shipped
/// weapon).
pub fn compute_hit(att: &Rpg, tgt: &Rpg, ch: Channel, skill_mod: f32, weapon_time_diff: f32, anim_duration: f64, level_up_speed: f32) -> Hit {
    let ff = att.frequency_factor();
    let divisor = st(ff as f64 * weapon_time_diff as f64);
    // 0x4d2878..0x4d28a1: dps is stored to f32, ff stays in the register.
    let raw = st(ff as f64 * att.dps(ch) as f64 * skill_mod as f64 / divisor as f64);
    // 0x4d28a7..0x4d28c1: 50 and 0.1 are f32 constants (0x882b6c, 0x882d90).
    let dmg = st((55.0 / (tgt.defence(ch) as f64 + 50.0) - TENTH) * raw as f64);
    // 0x4d28d9..0x4d2921: max(1, (tl - al) * 0.1f + 1), then ((A + 1) * speed) * that.
    let d = (tgt.level as i64 - att.level as i64) as f64 * TENTH + 1.0;
    let lvl = if 1.0 < d { d } else { 1.0 };
    let exp = st((anim_duration + 1.0) * level_up_speed as f64 * lvl);
    Hit { dmg, exp, raw }
}

/// The clip duration ComputeHit reads: `frames / fps / entry_speed`, none
/// of it rounded to f32 (only fps is an f32). Matched bit for bit against
/// recorded experience for rats, ratmen and heroes (entry speeds 1 to 1.5).
pub fn clip_duration(last_frame: u32, fps: f32, entry_speed: f32) -> f64 {
    (last_frame as f64 + 1.0) / fps as f64 / entry_speed as f64
}

/// The hit test of type 2 (0x4a1c80, `fld [hit+0xbc]; fchs; fstp
/// [hit+0xb8]`) [O]: a heal ignores defence, `dmg = -raw`, with ComputeHit's
/// raw (`ff * dps * skill / (ff * timeDiff)`, stored to f32).
pub fn compute_heal(hit: &Hit) -> f32 {
    -hit.raw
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
    /// SetMax 0x56d5b0 for an owner without a Building extender: the ratio
    /// `f32(value / max)` is kept (`fdiv; fstp dword`, then `fmul` by the new
    /// maximum and `fstp dword`), clamped by 0x442f50.
    pub fn set_max(&mut self, max: f32) {
        let ratio = if self.max > 0.0 { self.value / self.max } else { 1.0 };
        self.max = max;
        self.value = st(ratio as f64 * max as f64).clamp(self.min, self.max);
    }
    /// SetMax 0x56d5b0 when the owner has a Building extender (index
    /// 0x4131a0; building upgrades 0x53b750 / 0x53be00 raise the maximum by
    /// the level's health): only the maximum changes, the value is clamped
    /// to it (0x442f50) and otherwise kept.
    pub fn set_max_building(&mut self, max: f32) {
        self.max = max;
        self.value = self.value.clamp(self.min, self.max);
    }
    pub fn alive(&self) -> bool {
        self.value > 0.0
    }
}

/// Experience thresholds (`SetMaxLevel` 0x56a890): `P[i] = 2(i+4)^2 + 50`.
pub fn level_threshold(i: u32) -> f32 {
    (2 * (i + 4) * (i + 4) + 50) as f32
}

/// `CheckLevelUp` (0x56a160) on bare values. Returns true when the level
/// changed. See [`Level::add_experience`].
pub fn check_level_up(level: &mut u32, exp: &mut f32, max_level: u32) -> bool {
    let mut l = Level { level: *level, max: max_level, exp: *exp, locked: false };
    let up = l.check_level_up();
    *level = l.level;
    *exp = l.exp;
    up
}

/// The `Level` extender (vt 0x89b05c): +0x18 max level, +0x1c level, +0x24
/// experience, +0x1c4 lock (set while knocked back).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub level: u32,
    pub max: u32,
    pub exp: f32,
    pub locked: bool,
}

impl Level {
    /// From the def's `Level` block (`MaxLevel`, `CurrentLevel`,
    /// `CurrentExperiens`); units without one have level 1 of 1.
    pub fn new(level: u32, max: u32, exp: f32) -> Self {
        Level { level, max, exp, locked: false }
    }

    /// `AddExperience` (0x56a460): nothing while locked or at the maximum;
    /// else `exp = st(exp + e)` and [`Level::check_level_up`]. Returns the
    /// new level when notify 0x35 (level up) was sent.
    pub fn add_experience(&mut self, e: f32) -> Option<u32> {
        if self.locked || self.level == self.max {
            return None;
        }
        self.exp = st(self.exp as f64 + e as f64);
        self.check_level_up().then_some(self.level)
    }

    /// `CheckLevelUp` (0x56a160): while the next threshold `P[level+1]` is
    /// at most the experience, go up a level. Reaching the maximum zeroes
    /// the experience; otherwise the threshold is subtracted (stored to
    /// f32). Notify 0x35 and event 0x6ad125 are sent once, when the loop
    /// stops after a level up; intermediate levels are silent.
    pub fn check_level_up(&mut self) -> bool {
        if self.locked {
            return false;
        }
        let mut up = false;
        loop {
            let t = level_threshold(self.level + 1);
            if !(t <= self.exp) {
                return up;
            }
            self.level += 1;
            up = true;
            if self.level == self.max {
                self.exp = 0.0;
                return true;
            }
            self.exp = st(self.exp as f64 - t as f64);
            if self.exp < level_threshold(self.level + 1) {
                return true;
            }
        }
    }
}

/// Knockback force from the synced RNG: [300, 800).
pub fn knockback_force(rng: &mut Lcg) -> f32 {
    st(300.0 + (rng.next_raw() >> 8) as f64 * 2.9802322e-05)
}

/// The random stat block a hero rolls at spawn (0x66c840(dst, base), called
/// from RPGModule notify 7 through 0x66d5a0 while the module's +0x1a4 flag is
/// set and the owner passes the class test 0x572060; a load that reads the
/// `unitclassrandomization` token clears the flag, 0x66cc40). Four synced
/// draws in the order agility, strength, stamina, intellect; each is
/// `r = (state >> 8) % 11 - 5` and the stat becomes `max(r, ftol(1 - base))`
/// (`fld1; fsub dword base; call _ftol2`, truncating), so `base + rnd >= 1`
/// whenever the base allows it. Returns `[str, agi, int, sta]`.
pub fn roll_random_stats(base: [f32; 4], rng: &mut Lcg) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for i in [1usize, 0, 3, 2] {
        let r = ((rng.next_raw() >> 8) % 11) as i32 - 5;
        let floor = trunc0(1.0 - base[i] as f64) as i32;
        out[i] = r.max(floor) as f32;
    }
    out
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

    /// A hero_warrior roll recorded from the game (tools/oracle/record_combat.js
    /// `roll`): base str/agi/int/sta 14, 6, 5, 15.
    #[test]
    fn random_stat_roll_matches_recording() {
        let mut g = Lcg { state: 2703599445, counter: 330779 };
        let r = roll_random_stats([14.0, 6.0, 5.0, 15.0], &mut g);
        assert_eq!(r, [-5.0, 0.0, 1.0, 4.0]);
        assert_eq!((g.state, g.counter), (1009762929, 330783));
        // The floor: base + rnd stays at least 1.
        let mut g = Lcg::new(0);
        for _ in 0..1000 {
            let r = roll_random_stats([1.0, 2.0, 3.0, 0.0], &mut g);
            assert!(r[0] >= 0.0 && r[1] >= -1.0 && r[2] >= -2.0 && r[3] >= 1.0 && r.iter().all(|v| *v <= 5.0));
        }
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
        let g = guard();
        let h = compute_hit(&g, &g, Channel::Melee, 2.0, 1.0, 0.0, 1.0);
        assert_eq!(compute_heal(&h), -16.0);
    }

    /// Heal amounts recorded from the game: run 43508 (three hero_cleric,
    /// cleric_heal, skill 6, base magic dps 5, base int 13) and run 44092
    /// (two hero_priest at the logged levels 27 and 21, priest_mass_heal,
    /// skill 6.5, base magic dps 20). The random int rolls (-3, +3, +1, +5)
    /// were not recorded; each recorded value fits one roll in -5..=5.
    #[test]
    fn heals_match_recorded_casters() {
        let caster = |dps: f32, rnd_int: f32, level: u32| {
            let mut b = Stats::ZERO_ADD;
            b.stat = [7.0, 9.0, 13.0, 11.0];
            b.dps = [0.0, 0.0, dps];
            let mut r = Rpg::new(b, true, level);
            r.rnd.stat[2] = rnd_int;
            r
        };
        let heal = |r: &Rpg, skill: f32| compute_heal(&compute_hit(r, r, Channel::Magic, skill, 1.0, 0.0, 1.0));
        let near = |a: f32, b: f32| (a - b).abs() < 0.005;
        assert!(near(heal(&caster(5.0, -3.0, 1), 6.0), -37.8));
        assert!(near(heal(&caster(5.0, 3.0, 1), 6.0), -52.92));
        assert!(near(heal(&caster(5.0, 3.0, 2), 6.0), -61.74));
        assert!(near(heal(&caster(20.0, 1.0, 27), 6.5), -495.04));
        assert!(near(heal(&caster(20.0, 5.0, 21), 6.5), -449.54));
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
