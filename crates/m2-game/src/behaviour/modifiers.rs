//! `Game::AI::MotivationModifierExtender` (vt 0x8918a8, 0x2c bytes, ctor
//! 0x4f0140, OnNotify 0x4effe0) and its modifiers.
//!
//! In the shipped game only two modifiers exist in data: `HealthReflex`
//! (enter safety mode when hurt) and `SafetyReflex` (enter safety mode when
//! the safety field is negative). Both act through global events, not the
//! quant. The `SafetyMotivationModifier_*` classes load but do nothing,
//! and their leave check always says no.

use super::data::{ModifierDef, MotivationModifierDef};
use super::ids::notify;
use super::settings::HEALTH_REFLEX_LEAVE_PERCENT;

/// What a reflex reads about its owner. The parent implements it over the
/// entity's extenders; `is_safe` is the safety query (`crate::targets::safety`).
pub trait ReflexQuery {
    /// Health percent `cur / max · 100` (see [`super::num::percent`]).
    fn health_percent(&self) -> f64;
    /// SafetyReflex 0x4ee060: true unless the owner has a fatherland
    /// (Nationality +0x2c) and `field + own < 0` (or NaN), where `own` is
    /// the owner's SafetyEmitter strength (0x5022d0) plus its level for
    /// heroes, and `field` is the kingdom's safety field at the owner's
    /// position (SafetyField 0x5000d0).
    fn is_safe(&self) -> bool;
}

/// The owner facts both reflexes gate on before entering safety mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReflexGate {
    /// Scene in game mode (`eScene +0x504`).
    pub game_mode: bool,
    /// Behaviour `+0x34` is_safety_mode.
    pub in_safety_mode: bool,
    /// Death extender alive flag (0x461850).
    pub alive: bool,
    /// Unit `+0x20` in_building.
    pub in_building: bool,
    /// Behaviour vt+0x30 party id is -1.
    pub no_party: bool,
}

impl ReflexGate {
    fn open(&self) -> bool {
        self.game_mode && !self.in_safety_mode && self.alive && !self.in_building && self.no_party
    }
}

/// The extender's state: the modifier list and the death flag.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct ModifierExtender {
    /// +0x18 isentitydie: set by death notifies, cleared by revive.
    pub is_entity_die: bool,
    /// +0x20 vector of modifiers, in load order.
    pub modifiers: Vec<ModifierDef>,
}

impl ModifierExtender {
    /// Instance from a def. Unknown classes make the exe throw; they are
    /// dropped here (the caller can check `MotivationModifierDef::unknown_classes`).
    pub fn from_def(d: &MotivationModifierDef) -> Self {
        ModifierExtender { is_entity_die: d.is_entity_die.unwrap_or(false), modifiers: d.modifiers.clone() }
    }

    /// OnNotify 0x4effe0 for the death and revive ids (quant updates are
    /// no-ops for every shipped modifier: HealthReflex, SafetyReflex and
    /// SMM_Health have empty vt+0xc; SMM_SafetyField 0x4eeca0 computes the
    /// field value and drops it).
    pub fn on_notify(&mut self, id: u32) {
        match id {
            notify::DEATH | notify::DEATH2 => self.is_entity_die = true,
            notify::REVIVE => self.is_entity_die = false,
            _ => {}
        }
    }

    /// 0x4eff80: may the owner leave safety mode? True when every
    /// modifier's vt+8 says yes (so also for an empty list).
    pub fn leave_ok(&self, q: &impl ReflexQuery) -> bool {
        self.modifiers.iter().all(|m| leave_ok(m, q))
    }

    /// Event 0x6ad122 (health changed) for this owner: true when a
    /// `HealthReflex` puts it into safety mode (0x4ef9e0 then 0x4b6290).
    /// `event_is_owner` is the event's entity == the owner.
    pub fn on_health_event(&self, event_is_owner: bool, q: &impl ReflexQuery, gate: ReflexGate) -> bool {
        if !event_is_owner {
            return false;
        }
        self.modifiers.iter().any(|m| match m {
            ModifierDef::HealthReflex { health_percent } => {
                // fcomp [threshold]; test ah,0x41; jp: pass when hp% <= threshold.
                let t = health_percent.unwrap_or(f32::NAN) as f64;
                gate.game_mode && q.health_percent() <= t && gate.open()
            }
            _ => false,
        })
    }

    /// Event 0x6ad096 (safety field updated): true when a `SafetyReflex`
    /// puts the owner into safety mode (0x4ee120 then 0x4b6290).
    pub fn on_safety_event(&self, q: &impl ReflexQuery, gate: ReflexGate) -> bool {
        self.modifiers.iter().any(|m| matches!(m, ModifierDef::SafetyReflex) && gate.game_mode && !q.is_safe() && gate.open())
    }
}

/// A modifier's leave check (vt+8): HealthReflex 0x4ef9b0 (health percent
/// at least 95), SafetyReflex 0x4ee110 (is safe), SMM_* 0x40a770 (never).
pub fn leave_ok(m: &ModifierDef, q: &impl ReflexQuery) -> bool {
    match m {
        ModifierDef::HealthReflex { .. } => q.health_percent() >= HEALTH_REFLEX_LEAVE_PERCENT as f64,
        ModifierDef::SafetyReflex => q.is_safe(),
        ModifierDef::SafetyHealth { .. } | ModifierDef::SafetyField { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Q(f64, bool);
    impl ReflexQuery for Q {
        fn health_percent(&self) -> f64 {
            self.0
        }
        fn is_safe(&self) -> bool {
            self.1
        }
    }
    const OPEN: ReflexGate = ReflexGate { game_mode: true, in_safety_mode: false, alive: true, in_building: false, no_party: true };

    fn ext(hp: f32, safety: bool) -> ModifierExtender {
        let mut modifiers = vec![ModifierDef::HealthReflex { health_percent: Some(hp) }];
        if safety {
            modifiers.push(ModifierDef::SafetyReflex);
        }
        ModifierExtender { is_entity_die: false, modifiers }
    }

    #[test]
    fn health_reflex() {
        let e = ext(20.0, true);
        assert!(e.on_health_event(true, &Q(20.0, true), OPEN));
        assert!(!e.on_health_event(true, &Q(20.000001, true), OPEN));
        assert!(!e.on_health_event(false, &Q(1.0, true), OPEN));
        assert!(!e.on_health_event(true, &Q(1.0, true), ReflexGate { in_building: true, ..OPEN }));
        assert!(!e.on_health_event(true, &Q(1.0, true), ReflexGate { no_party: false, ..OPEN }));
        // health_percent 0: only a unit at exactly 0 % (gnomes never flee).
        assert!(!ext(0.0, false).on_health_event(true, &Q(0.5, true), OPEN));
    }

    #[test]
    fn safety_reflex_and_leave() {
        let e = ext(20.0, true);
        assert!(e.on_safety_event(&Q(100.0, false), OPEN));
        assert!(!e.on_safety_event(&Q(100.0, true), OPEN));
        assert!(!ext(20.0, false).on_safety_event(&Q(100.0, false), OPEN));
        assert!(e.leave_ok(&Q(95.0, true)));
        assert!(!e.leave_ok(&Q(94.9, true)));
        assert!(!e.leave_ok(&Q(100.0, false)));
        assert!(!e.leave_ok(&Q(f64::NAN, true)));
        assert!(ModifierExtender::default().leave_ok(&Q(0.0, false)));
        let smm = ModifierExtender { is_entity_die: false, modifiers: vec![ModifierDef::SafetyHealth { fall_down: 0.8, rise: 1.0 }] };
        assert!(!smm.leave_ok(&Q(100.0, true)));
    }

    #[test]
    fn death_flag() {
        let mut e = ext(20.0, false);
        e.on_notify(notify::DEATH2);
        assert!(e.is_entity_die);
        e.on_notify(notify::REVIVE);
        assert!(!e.is_entity_die);
    }
}
