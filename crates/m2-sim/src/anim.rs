//! Animation timing (scene.dll `eStateAnimator`, Majesty2.exe AnimationsFSM
//! work states). The simulation needs frame, duration and events only; pose
//! output belongs to the renderer. See docs/simulation.md §5.

use crate::num::{st, Lcg};

/// Frames per second of a clip with speed `s` (`fps = 50 * S`).
pub fn clip_fps(speed: f32) -> f32 {
    st(50.0 * speed as f64)
}

/// `Duration(mul)` (0x100206d0): `(L + 1) / (fps * mul)`, with `L` the last
/// frame index.
pub fn duration(last_frame: u32, fps: f32, mul: f32) -> f32 {
    st((last_frame as f64 + 1.0) / (fps as f64 * mul as f64))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Finished this quant (not looped).
    Ended = 0,
    Running = 1,
    /// Looped clip restarted this quant.
    Restarted = 2,
    /// Speed is zero.
    Idle = 3,
}

/// `eStateAnimator` playback state.
#[derive(Debug, Clone)]
pub struct StateAnimator {
    pub frame: f32,
    pub last: u32,
    pub fps: f32,
    pub speed: f32,
    pub looped: bool,
    pub reverse: bool,
    stopped: bool,
}

impl StateAnimator {
    /// START (0x1001f920). Returns `None` when `|speed| < 1e-5`, in which case
    /// the original warns and sends `NotifyEnd` at once. START runs the first
    /// quant immediately.
    pub fn start(last: u32, fps: f32, speed: f32, looped: bool, reverse: bool, delta: f32) -> Option<(Self, Status)> {
        if speed.abs() < 1e-5 {
            return None;
        }
        let mut a = StateAnimator { frame: if reverse { last as f32 } else { 0.0 }, last, fps, speed, looped, reverse, stopped: false };
        let s = a.quant(delta);
        Some((a, s))
    }

    /// `Quant` (0x1001f190). The end test uses the frame before advancing.
    pub fn quant(&mut self, delta: f32) -> Status {
        if self.speed == 0.0 {
            return Status::Idle;
        }
        if self.frame < 0.0 || self.frame > self.last as f32 {
            self.stopped = true;
        } else {
            let step = self.fps as f64 * delta as f64 * self.speed as f64;
            self.frame = st(self.frame as f64 + if self.reverse { -step } else { step });
        }
        if self.stopped {
            if self.looped {
                self.stopped = false;
                self.frame = if self.reverse { self.last as f32 } else { 0.0 };
                return Status::Restarted;
            }
            return Status::Ended;
        }
        Status::Running
    }

    /// SET_SPEED applies only while running.
    pub fn set_speed(&mut self, s: f32) {
        if !self.stopped {
            self.speed = s;
        }
    }
}

/// One `AnimName` entry of a work state.
#[derive(Debug, Clone)]
pub struct AnimEntry {
    pub tag: String,
    pub speed: f32,
    /// Weight for random picks (`count`).
    pub count: f32,
    /// `(frame, tag)`; frame -1 fires at the end.
    pub events: Vec<(i32, String)>,
}

/// Weighted pick (0x4c87b0): `r = ((s >> 8) % 100) * 0.01`, first entry
/// with `r <= cumulative` wins; none past the last cumulative weight (0x4c87b0
/// returns 0 and StartAnim 0x4c8930 starts nothing) [O]. Without `{random}`
/// (set +0x11) the first entry is used and no draw is made.
pub fn pick<'a>(entries: &'a [AnimEntry], random: bool, rng: &mut Lcg) -> Option<&'a AnimEntry> {
    if !random {
        return entries.first();
    }
    let r = ((rng.next_raw() >> 8) % 100) as f64 * 0.01;
    let total: f64 = entries.iter().map(|e| e.count as f64).sum();
    let mut cum = 0.0;
    for e in entries {
        cum += e.count as f64 / if total > 0.0 { total } else { 1.0 };
        if r <= cum {
            return Some(e);
        }
    }
    None
}

/// `round_half_away`, used for frame events.
pub fn round_half_away(x: f32) -> i32 {
    (x as f64).round() as i32
}

/// Frame events due this quant: those not yet fired with
/// `round_half_away(frame) >= event.frame`.
pub fn due_events(entry: &AnimEntry, frame: f32, fired: &mut Vec<bool>) -> Vec<String> {
    fired.resize(entry.events.len(), false);
    let f = round_half_away(frame);
    let mut out = Vec::new();
    for (i, (ef, tag)) in entry.events.iter().enumerate() {
        if !fired[i] && *ef >= 0 && f >= *ef {
            fired[i] = true;
            out.push(tag.clone());
        }
    }
    out
}

/// `m2Animation_MoveFactor`.
pub const MOVE_FACTOR: f32 = 0.75;

/// Walk animation speed under a speed buff: with a moving speed property and
/// `|factor - 1| > 1e-5`, `entry.speed * factor * 0.75`; otherwise unchanged.
pub fn walk_speed(entry_speed: f32, factor: Option<f32>, moving: bool) -> f32 {
    match factor {
        Some(f) if moving && (f - 1.0).abs() > 1e-5 => st(entry_speed as f64 * f as f64 * MOVE_FACTOR as f64),
        _ => entry_speed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_durations() {
        // 0.6f * 50 rounds to 30.000002 in f32, as in the original.
        assert_eq!(clip_fps(0.6), 30.000002);
        assert!((duration(29, 30.0, 1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn end_on_floor_l_over_s_plus_one() {
        // 30 fps, 16 ms quants: s = 0.48 frames, L = 10 -> ends on tick 21
        // after START (START itself counts as tick 1).
        let (mut a, s0) = StateAnimator::start(10, 30.0, 1.0, false, false, 0.016).unwrap();
        assert_eq!(s0, Status::Running);
        let mut ticks = 1;
        loop {
            ticks += 1;
            if a.quant(0.016) == Status::Ended {
                break;
            }
        }
        assert_eq!(ticks, (10.0f64 / 0.48).floor() as i32 + 2);
    }

    #[test]
    fn looped_restart_drops_overshoot() {
        let (mut a, _) = StateAnimator::start(1, 50.0, 1.0, true, false, 0.03).unwrap();
        let mut seen = false;
        for _ in 0..5 {
            if a.quant(0.03) == Status::Restarted {
                assert_eq!(a.frame, 0.0);
                seen = true;
                break;
            }
        }
        assert!(seen);
    }

    #[test]
    fn zero_speed_start_fails() {
        assert!(StateAnimator::start(10, 30.0, 0.0, false, false, 0.016).is_none());
    }

    #[test]
    fn guard_walk_39_fps() {
        // guard walk: 50 * 0.6 * 1.3 = 39 fps
        assert!((clip_fps(0.6) * 1.3 - 39.0).abs() < 1e-4);
        assert_eq!(walk_speed(1.0, Some(1.0), true), 1.0);
        assert_eq!(walk_speed(1.0, Some(2.0), true), 1.5);
    }

    #[test]
    fn events_fire_once() {
        let e = AnimEntry { tag: "attack".into(), speed: 1.0, count: 1.0, events: vec![(5, "ATTACK".into())] };
        let mut fired = Vec::new();
        assert!(due_events(&e, 4.4, &mut fired).is_empty());
        assert_eq!(due_events(&e, 4.5, &mut fired), vec!["ATTACK".to_string()]);
        assert!(due_events(&e, 6.0, &mut fired).is_empty());
    }
}
