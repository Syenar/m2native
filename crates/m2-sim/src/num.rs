//! Numeric helpers that reproduce the original's x87 behaviour: evaluate in
//! f64, round to f32 where the engine stores, and truncate toward zero.

/// `_ftol2`: truncate toward zero.
pub fn trunc0(x: f64) -> i64 {
    x.trunc() as i64
}

/// Store to an f32 slot (`fstp dword`).
pub fn st(x: f64) -> f32 {
    x as f32
}

/// The game's linear congruential generator (gembase 0x100023b0) with a
/// draw counter, used for the multiplayer desync check.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lcg {
    pub state: u32,
    pub counter: u32,
}

impl Lcg {
    pub fn new(seed: u32) -> Self {
        Lcg { state: seed, counter: 0 }
    }
    /// Advance and return the raw 32-bit state.
    pub fn next_raw(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        self.counter = self.counter.wrapping_add(1);
        self.state
    }
    /// 24-bit fraction in [0, 1): `(x >> 8) * 2^-24`.
    pub fn unit(&mut self) -> f64 {
        (self.next_raw() >> 8) as f64 / 16_777_216.0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lcg_step() {
        let mut r = super::Lcg::new(1);
        assert_eq!(r.next_raw(), 0x7FF8_A3EDu32.wrapping_add(0x2AA0_1D31));
        assert_eq!(r.counter, 1);
    }
}
