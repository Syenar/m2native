//! A small, platform-independent state hash for desync checks.
//!
//! Every player's simulation hashes its state after a tick and the lockstep session
//! compares the hashes ([`crate::lockstep::Session::report_hash`]). The hash must be
//! computed the same way on every machine: FNV-1a over explicitly little-endian
//! values, with floats hashed by their bit patterns (the simulation is bit-exact, so
//! equal states have equal bits).

#[derive(Clone, Copy, Debug)]
pub struct StateHasher(u64);

impl Default for StateHasher {
    fn default() -> Self {
        StateHasher::new()
    }
}

impl StateHasher {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    pub fn new() -> StateHasher {
        StateHasher(Self::OFFSET)
    }

    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        for &x in b {
            self.0 ^= x as u64;
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
        self
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// By bit pattern: `0.0` and `-0.0` differ, as they would in the simulation.
    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }

    pub fn f64(&mut self, v: f64) -> &mut Self {
        self.u64(v.to_bits())
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_reference_values() {
        // Published FNV-1a 64 test vectors.
        assert_eq!(StateHasher::new().finish(), 0xcbf29ce484222325);
        assert_eq!(StateHasher::new().bytes(b"a").finish(), 0xaf63dc4c8601ec8c);
        assert_eq!(StateHasher::new().bytes(b"foobar").finish(), 0x85944171f73967e8);
        let mut h = StateHasher::new();
        h.u32(1).f32(-0.0);
        assert_ne!(h.finish(), StateHasher::new().u32(1).f32(0.0).finish());
    }
}
