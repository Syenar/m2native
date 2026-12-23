//! `Game::AI::Motivator` (vt 0x891990, 100 bytes, ctor 0x4f1040): which
//! motive (work or relaxation) drives the everyday strategy, and the
//! per-motive progress that flips it.
//!
//! Each motive has a `ValueBounds<float>` (0..100 by default). A finished
//! task of the current motive adds `100 / max_tasks · factor` (0x4f1320);
//! when the value reaches its upper bound the counter and value reset and
//! the other motive takes over (0x4f1220, also run every quant).

use super::data::MotivatorDef;
use super::ids::Motive;
use m2_sim::num::st;

/// `ValueBounds<float>` (vt 0x8859f8, 0x14 bytes): value with optional bounds.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct ValueBounds {
    /// +4.
    pub value: f32,
    /// +8.
    pub min: f32,
    /// +0xc.
    pub max: f32,
    /// +0x10.
    pub use_min: bool,
    /// +0x11.
    pub use_max: bool,
}

impl Default for ValueBounds {
    fn default() -> Self {
        ValueBounds { value: 0.0, min: 0.0, max: 100.0, use_min: true, use_max: true }
    }
}

impl ValueBounds {
    /// Set (0x442f50): below the lower bound gives the bound, above the
    /// upper bound gives the bound, a disabled bound is the value itself.
    pub fn set(&mut self, v: f32) {
        let lo = if self.use_min { self.min } else { v };
        let hi = if self.use_max { self.max } else { v };
        self.value = if v < lo {
            lo
        } else if v <= hi {
            v
        } else {
            hi
        };
    }
}

/// Motivator state.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Motivator {
    /// +0x18 current motive (ctor: work).
    pub current: Motive,
    /// +0x1c previous motive (ctor: 2, none). Saved only when set.
    pub previous: Option<Motive>,
    /// +0x20 tasks per motive before it flips (ctor 0; `<= 0` never counts).
    pub max_tasks: [i32; 2],
    /// +0x28 finished-task counters.
    pub counters: [i32; 2],
    /// +0x30 motive values.
    pub values: [ValueBounds; 2],
    /// +0x58 refresh flags: set both by the everyday strategy (0x4b5870
    /// writes u16 0x101), cleared both by golem.
    pub refresh: [bool; 2],
    /// +0x5c change factors (ctor 1.0; the debug editor rejects negatives).
    pub factors: [f32; 2],
}

impl Default for Motivator {
    fn default() -> Self {
        Motivator {
            current: Motive::Work,
            previous: None,
            max_tasks: [0, 0],
            counters: [0, 0],
            values: [ValueBounds::default(); 2],
            refresh: [true, true],
            factors: [1.0, 1.0],
        }
    }
}

impl Motivator {
    /// Instance from a def (reader 0x4f0a60 applied over the ctor defaults).
    pub fn from_def(d: &MotivatorDef) -> Self {
        let mut m = Motivator::default();
        if let Some(c) = d.current {
            m.current = c;
        }
        m.previous = d.previous.or(m.previous);
        for i in 0..2 {
            if let Some(v) = d.max_tasks[i] {
                m.max_tasks[i] = v as i32;
            }
            if let Some(v) = d.task_counters[i] {
                m.counters[i] = v as i32;
            }
            if let Some(f) = d.change_factors[i] {
                m.factors[i] = f;
            }
            if let Some(s) = d.source[i] {
                let vb = &mut m.values[i];
                vb.value = s.value.unwrap_or(vb.value);
                vb.min = s.min.unwrap_or(vb.min);
                vb.max = s.max.unwrap_or(vb.max);
                vb.use_min = s.use_min.unwrap_or(vb.use_min);
                vb.use_max = s.use_max.unwrap_or(vb.use_max);
            }
        }
        if let Some(u) = d.update {
            for i in 0..2 {
                if u[i] {
                    m.refresh[i] = true;
                }
            }
        }
        m
    }

    /// 0x4f1220, run on every quant while alive in game mode (OnNotify
    /// 0x4f13d0) and after each count: a refreshing motive whose value
    /// reached its upper bound (`max <= value`) resets its counter and
    /// value and hands over to the other motive. Work is checked first.
    pub fn check(&mut self) {
        for i in 0..2 {
            if !self.refresh[i] {
                continue;
            }
            let vb = self.values[i];
            if vb.max <= vb.value {
                self.counters[i] = 0;
                self.values[i].set(0.0);
                self.current = Motive::from_index(1 - i).unwrap_or(Motive::Work);
            }
        }
    }

    /// 0x4f1320 (reached by the tail jump at 0x4f14a9 in 0x4f1470): a task of the current motive
    /// finished. Nothing happens when `max_tasks <= 0`.
    pub fn task_done(&mut self) {
        let i = self.current.index();
        let max = self.max_tasks[i];
        if max <= 0 {
            return;
        }
        self.counters[i] = self.counters[i].wrapping_add(1);
        if self.refresh[i] {
            // fild max; fdivr 100.0f; fmul factor; fadd value; fstp.
            let add = (100.0 / max as f64) * self.factors[i] as f64;
            let v = st(add + self.values[i].value as f64);
            self.values[i].set(v);
        }
        self.check();
    }

    /// 0x4f1380 (from task code 0x514450): finish a motive at once.
    pub fn force(&mut self, m: Motive) {
        let i = m.index();
        let max = self.max_tasks[i];
        if max <= 0 {
            return;
        }
        self.counters[i] = max;
        if self.refresh[i] {
            // fld factor; fmul 100.0f; fadd value; fstp.
            let v = st(self.factors[i] as f64 * 100.0 + self.values[i].value as f64);
            self.values[i].set(v);
        }
        self.check();
    }

    /// 0x4b5870: the everyday strategy sets both refresh flags, golem clears them.
    pub fn set_refresh(&mut self, on: bool) {
        self.refresh = [on, on];
    }
}

/// 0x4f0ff0: the motive of an entity, work when it has no Motivator.
pub fn motive_of(m: Option<&Motivator>) -> Motive {
    m.map_or(Motive::Work, |m| m.current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_max(work: i32, relax: i32) -> Motivator {
        Motivator { max_tasks: [work, relax], ..Motivator::default() }
    }

    #[test]
    fn bounds_set() {
        let mut v = ValueBounds::default();
        v.set(-3.0);
        assert_eq!(v.value, 0.0);
        v.set(150.0);
        assert_eq!(v.value, 100.0);
        v.use_max = false;
        v.set(150.0);
        assert_eq!(v.value, 150.0);
    }

    #[test]
    fn work_flips_after_max_tasks() {
        // max 8: 12.5 per task, exact; the 8th task flips to relaxation.
        let mut m = with_max(8, 3);
        for k in 1..8 {
            m.task_done();
            assert_eq!(m.current, Motive::Work);
            assert_eq!(m.counters[0], k);
            assert_eq!(m.values[0].value, 12.5 * k as f32);
        }
        m.task_done();
        assert_eq!(m.current, Motive::Relaxation);
        assert_eq!((m.counters[0], m.values[0].value), (0, 0.0));
        // 3 relaxation tasks: 33.333332, 66.666664, then 100 (clamped) flips back.
        m.task_done();
        assert_eq!(m.values[1].value.to_bits(), 33.333_332f32.to_bits());
        m.task_done();
        m.task_done();
        assert_eq!(m.current, Motive::Work);
    }

    #[test]
    fn f32_rounding_needs_extra_task_at_15() {
        // 100/15 rounds so that 15 additions stay below 100 in f32: the
        // 16th task flips. 12 reaches 100.00001 and is clamped to 100.
        let mut m = with_max(15, 3);
        let mut n = 0;
        while m.current == Motive::Work {
            m.task_done();
            n += 1;
        }
        assert_eq!(n, 16);
        let mut m = with_max(12, 3);
        let mut n = 0;
        while m.current == Motive::Work {
            m.task_done();
            n += 1;
        }
        assert_eq!(n, 12);
    }

    #[test]
    fn no_count_without_max_or_refresh() {
        let mut m = with_max(-1, -1);
        m.task_done();
        assert_eq!(m.counters, [0, 0]);
        let mut m = with_max(2, 2);
        m.set_refresh(false);
        m.task_done();
        m.task_done();
        assert_eq!((m.counters[0], m.current), (2, Motive::Work));
    }

    #[test]
    fn force_flips() {
        let mut m = with_max(10, 4);
        m.force(Motive::Work);
        assert_eq!(m.current, Motive::Relaxation);
        assert_eq!(m.counters[0], 0);
    }
}
