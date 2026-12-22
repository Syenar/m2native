//! `Game::AI::SleepTask` (ctor 0x51e750; vtable 0x894a5c): a monster stands
//! for `m2SleepTask_StandTime`, lies down, sleeps `m2SleepTask_SleepTime`
//! (shipped 220 s) and gets up. Driven by animation events (notify 0x37)
//! with the tags "SLEEP" (0x...6b0), "SLEEP_UP" (0x6b4), "SLEEP_DOWN" (0x6b8).
//!
//! Fields: +0x3c animation state, +0x40 sleep deadline, +0x44 stand
//! deadline, +0x48 waking, +0x49 finished.

use super::framework::{Reaction, Status};
use m2_sim::timers;

/// +0x3c values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepAnim {
    /// 0: SLEEP_UP begun.
    GettingUp = 0,
    /// 1: SLEEP_DOWN begun.
    LyingDown = 1,
    /// 2: standing (OnStart, and after SLEEP_UP ends).
    Standing = 2,
    /// 3: asleep (SLEEP).
    Asleep = 3,
    /// 4: after reset (vt17).
    Reset = 4,
}

/// Animation event tags of notify 0x37.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepEvent {
    Sleep,
    SleepUp,
    SleepDown,
}

/// What the task asks the animation system / effects to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepEffect {
    None,
    /// Notify 0x36 with tag "sleep" (lie down and sleep).
    PlaySleep,
    /// Notify 0x36 with tag "idle" (get up).
    PlayIdle,
    /// zzz effect on (0x66dfc0, tag at 0xac9a74).
    ZzzOn,
    /// zzz effect off.
    ZzzOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepTask {
    pub anim: SleepAnim,
    pub sleep_deadline: i64,
    pub stand_deadline: i64,
    pub waking: bool,
    pub finished: bool,
}

impl Default for SleepTask {
    fn default() -> Self {
        SleepTask { anim: SleepAnim::Reset, sleep_deadline: 0, stand_deadline: 0, waking: false, finished: false }
    }
}

impl SleepTask {
    /// OnStart 0x51e700.
    pub fn on_start(&mut self, now: i64, stand_time: f32) {
        self.anim = SleepAnim::Standing;
        self.stand_deadline = timers::set(now, stand_time);
    }

    /// Process 0x51e240. Returns the status and at most one effect per
    /// deadline (stand first, then sleep).
    pub fn process(&mut self, now: i64) -> (Status, [SleepEffect; 2]) {
        if self.finished {
            return (Status::Done, [SleepEffect::None; 2]);
        }
        let mut fx = [SleepEffect::None; 2];
        if self.stand_deadline != 0 && now >= self.stand_deadline {
            self.stand_deadline = 0;
            fx[0] = SleepEffect::PlaySleep;
        }
        if !self.waking && self.sleep_deadline != 0 && now >= self.sleep_deadline {
            self.sleep_deadline = 0;
            fx[1] = SleepEffect::PlayIdle;
        }
        (Status::Working, fx)
    }

    /// Notify 0x37 (animation event; `end` is the event's 0/1 argument).
    pub fn on_anim_event(&mut self, ev: SleepEvent, end: bool, now: i64, sleep_time: f32) -> SleepEffect {
        match (ev, end) {
            (SleepEvent::Sleep, false) => {
                self.anim = SleepAnim::Asleep;
                self.sleep_deadline = timers::set(now, sleep_time);
                SleepEffect::ZzzOn
            }
            (SleepEvent::SleepUp, false) => {
                self.anim = SleepAnim::GettingUp;
                SleepEffect::ZzzOff
            }
            (SleepEvent::SleepUp, true) => {
                self.anim = SleepAnim::Standing;
                self.finished = true;
                SleepEffect::None
            }
            (SleepEvent::SleepDown, false) => {
                self.anim = SleepAnim::LyingDown;
                SleepEffect::None
            }
            _ => SleepEffect::None,
        }
    }

    /// vt19 0x51e630, called directly by ReactTo (SleepTask ignores
    /// CanInterrupt here): while still standing (stand deadline pending) the
    /// behaviour reacts; if asleep and not yet waking, start waking (play
    /// "idle") and keep the task. Returns the reaction and whether "idle"
    /// must be played.
    pub fn react(&mut self) -> (Reaction, bool) {
        if self.stand_deadline != 0 {
            return (Reaction::PassOn, false);
        }
        if !self.waking && self.anim == SleepAnim::Asleep {
            self.waking = true;
            return (Reaction::Handled, true);
        }
        (Reaction::Handled, false)
    }

    /// CanInterrupt: only while standing or reset.
    pub fn can_interrupt(&self) -> bool {
        matches!(self.anim, SleepAnim::Reset | SleepAnim::Standing)
    }

    /// Succeeded (slot 14 0x51e190): false when woken by a reaction; the
    /// behaviour then reacts to the entity that woke it (its +0x68 link).
    pub fn succeeded(&self) -> bool {
        !self.waking
    }

    /// vt17: state 4, sleep deadline, waking and finished cleared; the
    /// stand deadline is kept.
    pub fn reset(&mut self) {
        self.anim = SleepAnim::Reset;
        self.sleep_deadline = 0;
        self.waking = false;
        self.finished = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_cycle() {
        let mut s = SleepTask::default();
        s.on_start(1000, 2.0);
        assert_eq!(s.stand_deadline, 3000);
        assert!(s.can_interrupt());
        assert_eq!(s.react(), (Reaction::PassOn, false));
        assert_eq!(s.process(2999).1, [SleepEffect::None; 2]);
        assert_eq!(s.process(3000).1[0], SleepEffect::PlaySleep);
        assert_eq!(s.on_anim_event(SleepEvent::SleepDown, false, 3100, 220.0), SleepEffect::None);
        assert_eq!(s.on_anim_event(SleepEvent::Sleep, false, 4000, 220.0), SleepEffect::ZzzOn);
        assert_eq!(s.sleep_deadline, 224_000);
        assert!(!s.can_interrupt());
        assert_eq!(s.process(224_000), (Status::Working, [SleepEffect::None, SleepEffect::PlayIdle]));
        s.on_anim_event(SleepEvent::SleepUp, false, 224_100, 220.0);
        s.on_anim_event(SleepEvent::SleepUp, true, 225_000, 220.0);
        assert_eq!(s.process(225_001).0, Status::Done);
        assert!(s.succeeded());
    }

    #[test]
    fn woken() {
        let mut s = SleepTask::default();
        s.on_start(0, 2.0);
        s.process(2000);
        s.on_anim_event(SleepEvent::Sleep, false, 2500, 10.0);
        assert_eq!(s.react(), (Reaction::Handled, true));
        assert_eq!(s.react(), (Reaction::Handled, false));
        // waking: the sleep deadline no longer plays idle
        assert_eq!(s.process(12_500).1, [SleepEffect::None; 2]);
        assert!(!s.succeeded());
        s.reset();
        assert_eq!(s.anim, SleepAnim::Reset);
    }
}
