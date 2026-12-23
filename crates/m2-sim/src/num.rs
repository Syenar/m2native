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
    #[track_caller]
    pub fn next_raw(&mut self) -> u32 {
        if draw_sites::on() {
            draw_sites::note(std::panic::Location::caller());
        }
        self.state = self.state.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        self.counter = self.counter.wrapping_add(1);
        self.state
    }
    /// 24-bit fraction in [0, 1): `(x >> 8) * 2^-24`.
    #[track_caller]
    pub fn unit(&mut self) -> f64 {
        (self.next_raw() >> 8) as f64 / 16_777_216.0
    }
}

/// Debug tally of draws by calling source line (any `Lcg`, this thread),
/// for comparing the port's draw order with the game's draw sites
/// (tools/oracle/record_rng.js). Off unless `enable` was called.
pub mod draw_sites {
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::panic::Location;
    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static MAP: RefCell<BTreeMap<(&'static str, u32), u64>> = const { RefCell::new(BTreeMap::new()) };
    }
    pub fn enable(on: bool) {
        ON.with(|c| c.set(on));
    }
    #[inline]
    pub fn on() -> bool {
        ON.with(|c| c.get())
    }
    pub fn note(l: &'static Location<'static>) {
        MAP.with(|m| *m.borrow_mut().entry((l.file(), l.line())).or_default() += 1);
    }
    /// The tally since the last call, as `file:line` and count.
    pub fn take() -> Vec<(String, u64)> {
        MAP.with(|m| std::mem::take(&mut *m.borrow_mut()).into_iter().map(|((f, l), n)| (format!("{f}:{l}"), n)).collect())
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
