//! The behaviour code's float formulas, in the exe's operation order.
//!
//! The x87 runs at 53-bit precision during quants (docs/simulation.md,
//! [I] strong), so every intermediate rounds to f64 exactly as Rust's f64
//! does; values round to f32 only where the exe stores (`fstp dword`).
//! Float to int conversions truncate (`fistp` under RC=chop).

use m2_sim::num::{st, Lcg};

/// 2^-24 as the f32 constant at 0x88cdb8.
pub const TWO_POW_M24: f64 = 1.0 / 16_777_216.0;
/// 2^-25 as the f32 constant at 0x88d784.
pub const TWO_POW_M25: f64 = 1.0 / 33_554_432.0;
/// f32 0.9 at 0x88ba54 (bits 0x3f666666).
pub const NINE_TENTHS: f32 = f32::from_bits(0x3f66_6666);
/// f32 0.9·2^-24 at 0x88d7c8 (bits 0x33666666).
pub const NINE_TENTHS_M24: f32 = f32::from_bits(0x3366_6666);

/// One draw from the synced generator: `state >> 8` (always below 2^24).
pub fn draw24(rng: &mut Lcg) -> u32 {
    rng.next_raw() >> 8
}

/// `fild r24; fmul 2^-24`: the draw as a fraction in [0, 1).
pub fn unit_of(r24: u32) -> f64 {
    r24 as f64 * TWO_POW_M24
}

/// First update delay in seconds, drawn on the first quant (0x4b6aac..0x4b6b10).
/// With `A = period·4`: `f32((r24·(A-(-A))·(0.9·2^-24) + (-A)·0.9) + A·1.5)`,
/// so 0.24..0.96 s at the default period (both ends included after the f32 store). One synced draw (taken by the caller).
pub fn first_update_secs(period: f32, r24: u32) -> f32 {
    let a = period as f64 * 4.0;
    let neg = -a;
    let two_a = a - neg;
    let spread = (r24 as f64 * two_a) * NINE_TENTHS_M24 as f64;
    let base = neg * NINE_TENTHS as f64;
    let sum = spread + base;
    st(sum + a * 1.5)
}

/// Delay to the next update in ms (0x4b6914..0x4b696c): the exe computes
/// `trunc(k·period·-1000)` and subtracts it from the current time, where
/// `k` is the scene's game speed when `m2AIFix1` is on, else 1.
pub fn update_delay_ms(period: f32, speed: Option<f32>) -> i64 {
    let k = speed.map_or(1.0, |s| s as f64);
    let x = (k * period as f64) * -1000.0;
    -(x.trunc() as i64)
}

/// Hero ask period in seconds, drawn on every everyday update
/// (0x4b63fe..0x4b6444): `f32((r24·2^-25 + 1)·period)`, 30..45 s by default (45 itself reachable after the f32 store).
pub fn ask_period(period: f32, r24: u32) -> f32 {
    st((r24 as f64 * TWO_POW_M25 + 1.0) * period as f64)
}

/// Health or mana percent as the exe computes it: `cur / max · 100.0f`
/// (`fld; fdiv; fmul 0x880a30`), kept unrounded for the compare.
pub fn percent(cur: f32, max: f32) -> f64 {
    (cur as f64 / max as f64) * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_update_bits() {
        // Hand-checked against the x87 sequence at 53-bit precision.
        assert_eq!(first_update_secs(0.1, 0).to_bits(), 0x3e75_c290); // 0.24000001
        assert_eq!(first_update_secs(0.1, 1).to_bits(), 0x3e75_c293);
        assert_eq!(first_update_secs(0.1, 0x80_0000).to_bits(), 0x3f19_999a); // 0.6
        assert_eq!(first_update_secs(0.1, 0xff_ffff).to_bits(), 0x3f75_c28f); // 0.96
        // The naive (0.24 + 0.72u) as f32 differs already at r = 0.
        assert_eq!(((0.24 + 0.72 * unit_of(0)) as f32).to_bits(), 0x3e75_c28f);
        // ... which moves the first deadline by 1 ms: 240 in the exe, 239 naive.
        assert_eq!(m2_sim::timers::set(0, first_update_secs(0.1, 0)), 240);
        assert_eq!(m2_sim::timers::set(0, (0.24 + 0.72 * unit_of(0)) as f32), 239);
    }

    #[test]
    fn update_delay() {
        assert_eq!(update_delay_ms(0.1, None), 100);
        assert_eq!(update_delay_ms(0.1, Some(1.0)), 100);
        assert_eq!(update_delay_ms(0.1, Some(2.0)), 200);
        assert_eq!(update_delay_ms(0.1, Some(0.5)), 50);
        // 0.1f is slightly above 0.1: at speed 0.11f the exe waits 11 ms
        // where an f64 0.1 would give 10.
        assert_eq!(update_delay_ms(0.1, Some(0.11)), 11);
        assert_eq!(((0.11f32 as f64) * 0.1 * 1000.0).trunc() as i64, 10);
    }

    #[test]
    fn ask_period_range() {
        assert_eq!(ask_period(30.0, 0), 30.0);
        assert_eq!(ask_period(30.0, 0x80_0000), 37.5);
        // The f32 store rounds the top draw up to exactly 45.
        assert_eq!(ask_period(30.0, 0xff_ffff), 45.0);
    }

    #[test]
    fn percent_compare() {
        assert_eq!(percent(30.0, 50.0), 60.0);
        assert!(percent(1.0, 3.0) < 33.333_34);
        assert!(percent(0.0, 0.0).is_nan());
    }
}
