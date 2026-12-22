//! Shared formulas: random points, distances, health percent.
//!
//! All arithmetic follows the x87 code under 53-bit precision, so it is done
//! in f64 and rounded to f32 exactly where the exe stores a float.

use m2_sim::num::{st, Lcg};

/// 2-D point / vector as the engine stores it (f32 x, y = entity +0x54/+0x58).
pub type P2 = (f32, f32);

/// Angle step of the second draw in 0x411dd0: f32 0x34c90fdb (2π / 2^24).
pub const ANGLE_STEP: f32 = 3.745_070_4e-7;

/// `Vec2::I` from geometry.dll, used by [`ring_point`] when the random point
/// falls on the centre. Value not read (import) — assumed (1, 0). [U]
pub const VEC2_I: P2 = (1.0, 0.0);

/// Random point in a disc (0x411dd0, two synced draws):
/// 1. `u = r24 · 2^-24`, `r = f32((1 − u²) · R)`.
/// 2. `a = f32(r24 · ANGLE_STEP)`, `c = f32(cos a)`, `s = f32(sin a)`
///    (fsincos on the f32 angle).
///
/// Result `(f32(c·r + cx), f32(s·r + cy))`. Note the radius favours the
/// rim: `1 − u²` is not a uniform-area draw.
pub fn disc_point(rng: &mut Lcg, center: P2, radius: f32) -> P2 {
    let u = (rng.next_raw() >> 8) as f64 * (1.0 / 16_777_216.0);
    let r = st((1.0 - u * u) * radius as f64);
    let a = st((rng.next_raw() >> 8) as f64 * ANGLE_STEP as f64);
    let c = st((a as f64).cos());
    let s = st((a as f64).sin());
    (st(c as f64 * r as f64 + center.0 as f64), st(s as f64 * r as f64 + center.1 as f64))
}

/// Walk target used by RandomWalk (0x5076b0), Hunting (0x515710) and
/// SearchAdventure (0x51da00): a [`disc_point`] of radius `max` gives only a
/// direction; the result is `centre + n·min + n·(max − min)`, i.e. a point
/// at distance `max` (up to rounding) in that direction. `n = d · (1/√L²)`
/// with `L² = dy² + dx²`; if `L² <= 1e-5` (f32 constant at 0x893168) or NaN,
/// `n = Vec2::I`. Two synced draws.
pub fn ring_point(rng: &mut Lcg, center: P2, min: f32, max: f32) -> P2 {
    let p = disc_point(rng, center, max);
    let dx = p.0 as f64 - center.0 as f64;
    let dy = p.1 as f64 - center.1 as f64;
    let l2 = dy * dy + dx * dx;
    let eps = 1e-5f32 as f64;
    let (nx, ny) = if eps < l2 {
        let inv = 1.0 / l2.sqrt();
        (dx * inv, dy * inv)
    } else {
        (VEC2_I.0 as f64, VEC2_I.1 as f64)
    };
    let w = max as f64 - min as f64;
    let x = nx * w + nx * min as f64;
    let y = ny * w + ny * min as f64;
    (st(x + center.0 as f64), st(y + center.1 as f64))
}

/// 2-D distance between f32 points, in f64 (x87 `fsqrt` of `dy² + dx²`).
pub fn dist2d(a: P2, b: P2) -> f64 {
    let dx = a.0 as f64 - b.0 as f64;
    let dy = a.1 as f64 - b.1 as f64;
    (dy * dy + dx * dx).sqrt()
}

/// Health percent as the tasks compute it: `cur / max · 100` (Health
/// extender +0x1c / +0x24), f64.
pub fn health_percent(cur: f32, max: f32) -> f64 {
    cur as f64 / max as f64 * 100.0
}

/// The "full health" test used by Heal/Repair/Undergo (`max <= cur`,
/// false if either is NaN).
pub fn is_full(cur: f32, max: f32) -> bool {
    max <= cur
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disc_point_hand_values() {
        // seed 0: raw1 = 0x2AA01D31, r24 = 0x2AA01D = 2793501
        let mut rng = Lcg::new(0);
        let raw1 = 0x2AA0_1D31u32;
        let raw2 = raw1.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        let u = (raw1 >> 8) as f64 / 16_777_216.0;
        let r = ((1.0 - u * u) * 10.0) as f32;
        let a = ((raw2 >> 8) as f64 * ANGLE_STEP as f64) as f32;
        let want = (
            ((a as f64).cos() as f32 as f64 * r as f64 + 100.0) as f32,
            ((a as f64).sin() as f32 as f64 * r as f64 + 50.0) as f32,
        );
        let got = disc_point(&mut rng, (100.0, 50.0), 10.0);
        assert_eq!(got, want);
        assert_eq!(rng.counter, 2);
        // r = (1 - u^2) * 10 with u = 0.16650...: inside the disc
        assert!(dist2d(got, (100.0, 50.0)) <= 10.0);
        assert!((u - 0.166_505).abs() < 1e-6);
    }

    #[test]
    fn ring_point_is_on_max_circle() {
        let mut rng = Lcg::new(1234);
        for _ in 0..100 {
            let p = ring_point(&mut rng, (10.0, -5.0), 10.0, 15.0);
            let d = dist2d(p, (10.0, -5.0));
            assert!((d - 15.0).abs() < 1e-4, "{d}");
        }
        assert_eq!(rng.counter, 200);
    }

    #[test]
    fn health() {
        assert_eq!(health_percent(45.0, 90.0), 50.0);
        assert!(is_full(10.0, 10.0));
        assert!(!is_full(f32::NAN, 10.0));
    }
}
