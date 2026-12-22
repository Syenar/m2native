//! Console settings and compiled-in constants read by the behaviour code.
//!
//! The parent crate keeps every `m2*` console setting in one module; this
//! file holds only the ones the behaviour code reads, with the address of
//! the value slot, the exe default (consts.json) and the value the shipped
//! `m2gameconst.con` sets.

/// Console settings read by `Game::AI::Behaviour` and its subclasses.
/// `Default` gives the exe defaults; [`Settings::shipped`] applies the
/// shipped `m2gameconst.con`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `m2Behaviour_UpdatePeriod` (value 0xabed1c; default 0.1 s; not in the .con).
    pub update_period: f32,
    /// `m2Behavoiur_UpdateFrequency` [sic] (0xabed4c; default 1.0; not in the .con):
    /// an update that is due runs only if a synced draw `u <= frequency`.
    pub update_frequency: f32,
    /// `m2Behaviour_UseElixirPeriod` (0xabed7c; default 10.0 s; not in the .con).
    pub use_elixir_period: f32,
    /// `m2Behaviour_HeroAskPeriod` (0xabedac; default 30.0 s; not in the .con).
    pub hero_ask_period: f32,
    /// `Behaviour_SafetyTimer` (0xabeddc; default 5.0 s; not in the .con).
    pub safety_timer: f32,
    /// `m2AIFix1` (byte 0xabee0c; default 1; not in the .con): scale the
    /// update period by the scene's game speed.
    pub ai_fix1: bool,
    /// `m2Health_MinPercent` (0xacb6e4; default 30; .con 33.333): a hero
    /// drinks a health potion below this.
    pub health_min_percent: f32,
    /// `m2Mana_MinPercent` (0xacb658; default 30; .con 33.333).
    pub mana_min_percent: f32,
    /// `m2GoSafetyBuilding_OnDamage_Health` (0xac7b04; default 50; .con 50):
    /// read by `GoSafetyBuildingTask` vt+0x3c (0x512b70), see [`go_safety_blocks_react`].
    pub go_safety_on_damage_health: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            update_period: 0.1,
            update_frequency: 1.0,
            use_elixir_period: 10.0,
            hero_ask_period: 30.0,
            safety_timer: 5.0,
            ai_fix1: true,
            health_min_percent: 30.0,
            mana_min_percent: 30.0,
            go_safety_on_damage_health: 50.0,
        }
    }
}

impl Settings {
    /// The values after the shipped `m2gameconst.con` has run.
    pub fn shipped() -> Self {
        Settings { health_min_percent: 33.333, mana_min_percent: 33.333, ..Settings::default() }
    }
}

/// Hit reaction: a non-healer hero at or below this health percent asks
/// for help when it has no health potion (f32 0x8817dc).
pub const HIT_ASK_HEALTH_PERCENT: f32 = 60.0;
/// `HealthReflex` lets a unit leave safety mode at or above this health
/// percent (f32 0x8917a0).
pub const HEALTH_REFLEX_LEAVE_PERCENT: f32 = 95.0;
/// Period of the safety-mode exit check (f32 0x88d780).
pub const SAFETY_EXIT_CHECK_PERIOD: f32 = 0.8;
/// Hero `crazy_factor` default when the def has none (ctor 0x4e6da0): never crazy.
pub const CRAZY_FACTOR_DEFAULT: f32 = -1.0;
/// Weight given to the reaction `AttackEntityTask` (0x4b91c0 argument 0x42c80000).
pub const REACT_ATTACK_WEIGHT: f32 = 100.0;
/// `SleepInGuild` time when the property block has no `time` (Create 0x514c10).
pub const SLEEP_IN_GUILD_DEFAULT: f32 = 1.0;
/// Time a hero sleeps in its guild when the def has no `.sleep_in_guild`
/// (GoSafetyBuildingMovement slot 5, 0x514340; tasks scope).
pub const SLEEP_WITHOUT_PROPERTY: f32 = 10.0;

/// `GoSafetyBuildingTask` vt+0x3c (0x512b70): true when the task swallows a
/// reaction to `attacker`, so the behaviour does not turn to fight. It does
/// when the task's own flag (+0x3c) is set, when there is no attacker, or
/// while the unit's health percent is below the setting. Tasks scope; kept
/// here because it decides whether a fleeing unit reacts.
pub fn go_safety_blocks_react(task_flag: bool, attacker: bool, health_percent: f64, threshold: f32) -> bool {
    task_flag || !attacker || health_percent < threshold as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_con() {
        let d = Settings::default();
        assert_eq!(d.update_period.to_bits(), 0x3dcc_cccd);
        assert_eq!(Settings::shipped().health_min_percent, 33.333);
        assert_eq!(Settings::shipped().safety_timer, 5.0);
    }

    #[test]
    fn go_safety_react_gate() {
        assert!(go_safety_blocks_react(false, true, 49.9, 50.0));
        assert!(!go_safety_blocks_react(false, true, 50.0, 50.0));
        assert!(go_safety_blocks_react(false, false, 100.0, 50.0));
        assert!(go_safety_blocks_react(true, true, 100.0, 50.0));
        // NaN health percent: the fcomp/jp path treats it as "not below".
        assert!(!go_safety_blocks_react(false, true, f64::NAN, 50.0));
    }
}
