//! Timers, the infrequent-quant manager and the AI behaviour cadence.
//! See docs/simulation.md §1.12. Times are game milliseconds.

use crate::num::{trunc0, Lcg};

/// One-shot deadline (0x420760): `current + trunc(secs * 1000)`.
pub fn set(current: i64, secs: f32) -> i64 {
    current + trunc0(secs as f64 * 1000.0)
}

/// Random start (0x48f6d0): `current + trunc(r24 * p * 2^-24 * 1000)`,
/// one draw from the synced RNG.
pub fn random_start(current: i64, period: f32, rng: &mut Lcg) -> i64 {
    let r24 = (rng.next_raw() >> 8) as f64;
    current + trunc0(r24 * period as f64 * (1.0 / 16_777_216.0) * 1000.0)
}

/// Periodic timer (0x48f760). At most one fire per call, no catch-up.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Periodic {
    pub deadline: i64,
}

impl Periodic {
    /// Returns true when the timer fires this call.
    pub fn poll(&mut self, current: i64, period: f32, rng: &mut Lcg) -> bool {
        if self.deadline == 0 {
            self.deadline = random_start(current, period, rng);
            true
        } else if current >= self.deadline {
            self.deadline += trunc0(period as f64 * 1000.0);
            true
        } else {
            false
        }
    }
}

/// `Game::InfrequentQuantManager` sections: subscribers sharing an
/// interval, at most 15 per section.
#[derive(Debug, Clone)]
pub struct Section<S> {
    pub interval: f32,
    pub deadline: i64,
    pub subs: Vec<S>,
}

#[derive(Debug, Clone, Default)]
pub struct InfrequentQuants<S> {
    pub sections: Vec<Section<S>>,
}

impl<S: PartialEq + Clone> InfrequentQuants<S> {
    pub fn new() -> Self {
        InfrequentQuants { sections: Vec::new() }
    }

    /// `Subscribe` (0x48f450): reuse a section with `|interval - x| < 1e-6`
    /// and `0 < count < 16`, else append a new one.
    pub fn subscribe(&mut self, sub: S, interval: f32, current: i64) {
        if let Some(s) = self
            .sections
            .iter_mut()
            .find(|s| ((s.interval - interval) as f64).abs() < 1e-6 && !s.subs.is_empty() && s.subs.len() < 16)
        {
            s.subs.push(sub);
        } else {
            self.sections.push(Section { interval, deadline: current, subs: vec![sub] });
        }
    }

    pub fn unsubscribe(&mut self, sub: &S) {
        for s in &mut self.sections {
            s.subs.retain(|x| x != sub);
        }
    }

    /// Event 0x3305 (scene init): every deadline becomes `current`.
    pub fn reset(&mut self, current: i64) {
        for s in &mut self.sections {
            s.deadline = current;
        }
    }

    /// One tick: drop empty sections, then return the subscribers due now,
    /// each due section in reverse subscription order. A fired section's
    /// next deadline is `current + interval`. [I] the advance base.
    pub fn tick(&mut self, current: i64) -> Vec<S> {
        self.sections.retain(|s| !s.subs.is_empty());
        let mut out = Vec::new();
        for s in &mut self.sections {
            if current >= s.deadline {
                s.deadline = current + trunc0(s.interval as f64 * 1000.0);
                out.extend(s.subs.iter().rev().cloned());
            }
        }
        out
    }
}

/// Game-time subscriber periods.
pub const VISION_SENSOR_PERIOD: f32 = 0.5;
pub const KEEP_POPULATION_PERIOD: f32 = 1.5;
pub const UPGRADES_PERIOD: f32 = 0.5;

/// AI `Behaviour` update cadence (0x4b68a0).
#[derive(Debug, Clone, Default)]
pub struct BehaviourCadence {
    /// `+0x44` next-update deadline; 0 before the first quant.
    pub next: i64,
    pub started: bool,
    /// `+0x31`: run on the next quant regardless of the deadline.
    pub forced: bool,
    /// `+0x48` elixir timer, 10 s.
    pub elixir: Periodic,
}

pub const ELIXIR_PERIOD: f32 = 10.0;
pub const UPDATE_FREQUENCY: f64 = 1.0; // m2Behavoiur_UpdateFrequency
/// m2Behaviour_UpdatePeriod (0xabed1c), f32.
pub const UPDATE_PERIOD: f32 = 0.1;

/// First deadline after the first quant (Behaviour::OnNotify 0x4b6ab2..):
/// with `p = period * 4`, `((p - -p) * r24 * c - p * 0.9f) + p * 1.5`
/// evaluated in x87 order and stored as f32, where `c` is the f32
/// constant 5.3644179e-08 (0x88d7c8, 0.9 * 2^-24 rounded) and `0.9f` the
/// f32 0.9 (0x88ba54): about 0.24 + 0.72 * u seconds.
pub fn first_deadline_secs(period: f32, r24: u32) -> f32 {
    let p = period as f64 * 4.0;
    let c = 5.364_417_887_676_609e-8_f32 as f64;
    let k = 0.9_f32 as f64;
    (((p - -p) * r24 as f64 * c) + (-p * k) + p * 1.5) as f32
}
pub const HERO_ASK_PERIOD: f32 = 30.0;
pub const SAFETY_TIMER: f32 = 5.0;

/// m2AIFix1 (0xabee0c), on by default and not set by the shipped scripts:
/// the cadence then scales the update period by the scene's game speed.
pub const AI_FIX1_DEFAULT: bool = true;

/// What one behaviour quant asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CadenceStep {
    /// The elixir timer (+0x48) fired; the caller uses an elixir when the
    /// unit's motive is work.
    pub elixir: bool,
    /// Run the behaviour update (0x4b6780) now.
    pub update: bool,
}

impl BehaviourCadence {
    /// One quant of `Behaviour::OnNotify` (NC 9, 0x4b69e6), after the
    /// alive, game-mode and lock gates (the caller's), in the engine's
    /// order: on the first quant the first-deadline draw; then the elixir
    /// timer (its first poll draws); then the cadence 0x4b68a0 (one draw
    /// when due or forced), all in the same quant. `speed` is the scene's
    /// game speed (`eQuantControl::Speed`), used only with `ai_fix1`. The
    /// whole quant, with the strategy start, is in m2-game
    /// (`behaviour::Behaviour::on_quant`).
    pub fn quant(&mut self, current: i64, rng: &mut Lcg, ai_fix1: bool, speed: f32) -> CadenceStep {
        if !self.started {
            self.started = true;
            let r24 = rng.next_raw() >> 8;
            self.next = set(current, first_deadline_secs(UPDATE_PERIOD, r24));
        }
        let elixir = self.elixir.poll(current, ELIXIR_PERIOD, rng);
        let update = self.cadence(current, rng, ai_fix1, speed);
        CadenceStep { elixir, update }
    }

    /// 0x4b68a0: when due (or forced) one synced draw against
    /// m2Behavoiur_UpdateFrequency, then the next deadline.
    fn cadence(&mut self, current: i64, rng: &mut Lcg, ai_fix1: bool, speed: f32) -> bool {
        if !(self.forced || (self.next != 0 && current >= self.next)) {
            return false;
        }
        // One synced draw always, even though the default gate always passes.
        let u = (rng.next_raw() >> 8) as f64 * (1.0 / 16_777_216.0);
        if u > UPDATE_FREQUENCY {
            return false;
        }
        self.forced = false;
        // fldcw with RC = truncate around the fistp (0x4b6944..0x4b696f).
        let k = if ai_fix1 { speed as f64 } else { 1.0 };
        self.next = current - trunc0(k * UPDATE_PERIOD as f64 * -1000.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_shot_and_periodic() {
        assert_eq!(set(1000, 0.25), 1250);
        let mut rng = Lcg::new(7);
        let mut t = Periodic::default();
        assert!(t.poll(100, 2.0, &mut rng));
        let d = t.deadline;
        assert!(d >= 100 && d < 2100);
        assert!(!t.poll(d - 1, 2.0, &mut rng));
        // Late poll fires once and advances from the old deadline.
        assert!(t.poll(d + 5000, 2.0, &mut rng));
        assert_eq!(t.deadline, d + 2000);
    }

    #[test]
    fn sections_share_and_fire_in_reverse() {
        let mut m = InfrequentQuants::new();
        m.subscribe(1, 0.5, 0);
        m.subscribe(2, 0.5, 0);
        m.subscribe(3, 1.5, 0);
        assert_eq!(m.sections.len(), 2);
        assert_eq!(m.tick(0), vec![2, 1, 3]);
        assert!(m.tick(499).is_empty());
        assert_eq!(m.tick(500), vec![2, 1]);
        m.unsubscribe(&3);
        m.tick(600);
        assert_eq!(m.sections.len(), 1);
        for i in 0..20 {
            m.subscribe(10 + i, 0.5, 0);
        }
        assert!(m.sections.iter().all(|s| s.subs.len() <= 16));
    }

    #[test]
    fn behaviour_cadence() {
        let mut rng = Lcg::new(1);
        let mut b = BehaviourCadence::default();
        // First quant: the first-deadline draw, then the elixir timer's
        // first poll (a draw, and it fires), and no update yet.
        let mut two = Lcg::new(1);
        two.next_raw();
        two.next_raw();
        assert_eq!(b.quant(0, &mut rng, false, 1.0), CadenceStep { elixir: true, update: false });
        assert_eq!(rng.next_raw(), two.clone().next_raw());
        let mut rng = two;
        assert!(b.next >= 240 && b.next <= 960);
        let c0 = rng.clone();
        assert!(!b.quant(b.next - 1, &mut rng, false, 1.0).update);
        assert_eq!(rng.next_raw(), c0.clone().next_raw()); // no draw before the deadline
        let mut rng2 = c0.clone();
        let t = b.next;
        assert!(b.quant(t, &mut rng2, false, 1.0).update);
        assert_eq!(b.next, t + 100);
        // Forced before the first quant: the update runs on the first quant.
        let mut f = BehaviourCadence { forced: true, ..Default::default() };
        assert!(f.quant(0, &mut Lcg::new(1), AI_FIX1_DEFAULT, 1.0).update);
        assert_eq!(f.next, 100);
    }

    #[test]
    fn first_deadline_exact() {
        // The x87 sequence differs from f32(0.24 + 0.72 u) for 3.8M of the
        // 2^24 draws, and by a whole millisecond for 149 of them.
        let ms = |r24| set(0, first_deadline_secs(UPDATE_PERIOD, r24));
        assert_eq!(first_deadline_secs(UPDATE_PERIOD, 0), 0.240_000_01_f32);
        assert_eq!(ms(0), 240);
        assert_eq!(ms(139_810), 246);
        assert_eq!(ms(279_620), 252);
        assert_eq!(ms(302_922), 253);
        assert_eq!(ms(0xff_ffff), 959);
    }
}
