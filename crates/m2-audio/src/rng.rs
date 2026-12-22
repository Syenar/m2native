//! The two random generators the sound code draws from.

/// The engine-wide generator exported by std.dll (`std_exref`): a 32-bit LCG
/// with a call counter. audio.dll picks folder files with it (0x1000df3b),
/// the game picks ask variants (Majesty2.exe 0x67d6c0) and random ranges
/// (0x494aa0) with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdRandom {
    pub seed: u32,
    pub calls: u32,
}

impl StdRandom {
    pub fn new(seed: u32) -> Self {
        StdRandom { seed, calls: 0 }
    }

    /// Advance and return the new state.
    pub fn next_state(&mut self) -> u32 {
        self.calls = self.calls.wrapping_add(1);
        self.seed = self.seed.wrapping_mul(0x7ff8_a3ed).wrapping_add(0x2aa0_1d31);
        self.seed
    }

    /// `(state >> 8) % n`, the integer draw. `n` must not be zero.
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_state() >> 8) % n
    }

    /// `lo + (state >> 8) * (hi - lo) * 2^-24` (exe 0x494aa0), rounded to f32
    /// where the caller stores it.
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        let u = (self.next_state() >> 8) as f64;
        (u * (hi as f64 - lo as f64) * 5.960_464_477_539_063e-8 + lo as f64) as f32
    }
}

/// The MSVC CRT `rand()`. The game picks a playlist template entry with
/// `rand() % count` (exe 0x496430).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrtRand {
    pub seed: u32,
}

impl CrtRand {
    /// The CRT starts at seed 1 unless `srand` is called.
    pub fn new(seed: u32) -> Self {
        CrtRand { seed }
    }

    pub fn next(&mut self) -> i32 {
        self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.seed >> 16) & 0x7fff) as i32
    }
}

impl Default for CrtRand {
    fn default() -> Self {
        CrtRand::new(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn std_lcg_steps() {
        let mut r = StdRandom::new(0);
        assert_eq!(r.next_state(), 0x2aa0_1d31);
        assert_eq!(r.next_state(), 0x2aa0_1d31u32.wrapping_mul(0x7ff8_a3ed).wrapping_add(0x2aa0_1d31));
        assert_eq!(r.calls, 2);
        let mut r = StdRandom::new(0);
        assert_eq!(r.below(7), (0x2aa0_1d31u32 >> 8) % 7);
        let mut r = StdRandom::new(0);
        let v = r.range(35.0, 50.0);
        assert!((35.0..50.0).contains(&v));
    }

    #[test]
    fn crt_rand_sequence() {
        // The first values of MSVC rand() with the default seed.
        let mut r = CrtRand::default();
        let v: Vec<i32> = (0..5).map(|_| r.next()).collect();
        assert_eq!(v, [41, 18467, 6334, 26500, 19169]);
    }
}
