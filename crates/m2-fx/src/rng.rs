//! The GEM random generator and random parameters.
//!
//! Every DLL steps the same linear congruential generator,
//! `s = s * 0x7FF8A3ED + 0x2AA01D31`, and keeps a draw counter beside the
//! state (pf.dll streams 0x100230fc / 0x10023104 / 0x1002310c, render.dll and
//! scene.dll `randomizer`). Draws use the top 24 bits of the new state.

/// One generator stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lcg {
    pub state: u32,
    /// Draws since seeding, as the game counts them.
    pub draws: u32,
}

impl Lcg {
    pub fn new(seed: u32) -> Self {
        Lcg { state: seed, draws: 0 }
    }

    /// Advance and return the whole new state.
    pub fn next_u32(&mut self) -> u32 {
        self.draws = self.draws.wrapping_add(1);
        self.state = self.state.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        self.state
    }

    /// Unit draw in [0, 1): `(s >> 8) * 2^-24`.
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Signed draw in (-1, 1): `((s >> 8) - 2^23 + 0.5) * 2^-23`.
    pub fn signed(&mut self) -> f32 {
        Self::signed_of(self.next_u32()) as f32
    }

    /// `(s >> 8) % n`, as `split` picks a branch (pf.dll 0x1000af80).
    pub fn below(&mut self, n: u32) -> u32 {
        let v = self.next_u32() >> 8;
        if n == 0 {
            0
        } else {
            v % n
        }
    }

    /// The signed draw of a state, kept in f64 as the x87 code keeps it.
    fn signed_of(s: u32) -> f64 {
        ((s >> 8) as f64 - 8_388_608.0 + 0.5) / 8_388_608.0
    }
}

/// gembase `eRandomParameter` (Load 0x1000c720, FromString 0x1000c630): a
/// base value and a spread, sampled as `base + spread * signed()`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rp {
    pub base: f32,
    pub spread: f32,
}

impl Rp {
    pub const fn k(v: f32) -> Rp {
        Rp { base: v, spread: 0.0 }
    }

    /// A quoted `"a b"` range: uniform over [a, b].
    pub fn range(a: f32, b: f32) -> Rp {
        Rp { base: (a + b) * 0.5, spread: (b - a) * 0.5 }
    }

    /// One sample. A zero spread consumes no draw (seen in pf.dll animate
    /// 0x10011450 and the entry evaluation 0x10007f10), which keeps the
    /// per-particle streams aligned.
    pub fn sample(&self, rng: &mut Lcg) -> f32 {
        if self.spread == 0.0 {
            self.base
        } else {
            (Lcg::signed_of(rng.next_u32()) * self.spread as f64 + self.base as f64) as f32
        }
    }

    /// MinValue (gembase 0x10002420).
    pub fn min(&self) -> f32 {
        self.base - self.spread.abs()
    }

    /// MaxValue (gembase 0x10002410).
    pub fn max(&self) -> f32 {
        self.base + self.spread.abs()
    }

    pub fn scaled(self, k: f32) -> Rp {
        Rp { base: self.base * k, spread: self.spread * k }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcg_sequence() {
        let mut r = Lcg::new(1);
        // 1 * 0x7FF8A3ED + 0x2AA01D31, then again, wrapping in u32.
        assert_eq!(r.next_u32(), 0xAA98_C11E);
        let second = 0xAA98_C11Eu32.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        assert_eq!(r.next_u32(), second);
        assert_eq!(r.draws, 2);
        let mut z = Lcg::new(0);
        assert_eq!(z.next_u32(), 0x2AA0_1D31);
        // unit and signed use the top 24 bits of the new state.
        let mut a = Lcg::new(0);
        assert_eq!(a.unit(), (0x2AA0_1D31u32 >> 8) as f32 / 16_777_216.0);
        let mut b = Lcg::new(0);
        let want = ((0x2AA0_1D31u32 >> 8) as f64 - 8_388_608.0 + 0.5) / 8_388_608.0;
        assert_eq!(b.signed(), want as f32);
    }

    #[test]
    fn draw_ranges() {
        let mut r = Lcg::new(0x1234_5678);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            let s = r.signed();
            assert!(s > -1.0 && s < 1.0);
            assert!(r.below(7) < 7);
        }
    }

    #[test]
    fn random_parameter() {
        let mut r = Lcg::new(5);
        assert_eq!(Rp::k(3.0).sample(&mut r), 3.0);
        assert_eq!(r.draws, 0, "a constant consumes no draw");
        let p = Rp { base: 2.0, spread: 0.5 };
        for _ in 0..1000 {
            let v = p.sample(&mut r);
            assert!((1.5..=2.5).contains(&v));
        }
        assert_eq!(r.draws, 1000);
        let q = Rp::range(1.0, 3.0);
        assert_eq!((q.base, q.spread), (2.0, 1.0));
        assert_eq!((q.min(), q.max()), (1.0, 3.0));
        let neg = Rp { base: 0.0, spread: -180.0 };
        assert_eq!((neg.min(), neg.max()), (-180.0, 180.0));
    }
}
