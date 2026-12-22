//! The Theora inverse DCT, bit for bit as rk_theora.dll computes it.
//!
//! rk_theora carries the plain C iDCT of libtheora 1.0 (full transform at
//! 0x10037700, the reduced "first 10 coefficients" one at 0x10037780, both
//! built from the 1-D kernel at 0x100372c0). All intermediate values wrap at
//! 16 bits and every multiply is `(C * x) >> 16`; the reduced variants give the
//! same result as the full transform for the inputs they are used with, so
//! only the full one is implemented here.

const C1S7: i32 = 64277;
const C2S6: i32 = 60547;
const C3S5: i32 = 54491;
const C4S4: i32 = 46341;
const C5S3: i32 = 36410;
const C6S2: i32 = 25080;
const C7S1: i32 = 12785;

#[inline(always)]
fn m(c: i32, x: i16) -> i16 {
    ((c * x as i32) >> 16) as i16
}

/// One 1-D pass over eight values.
#[inline(always)]
fn idct8(x: [i16; 8]) -> [i16; 8] {
    let t2 = m(C6S2, x[2]).wrapping_sub(m(C2S6, x[6]));
    let t3 = m(C2S6, x[2]).wrapping_add(m(C6S2, x[6]));
    let t4 = m(C7S1, x[1]).wrapping_sub(m(C1S7, x[7]));
    let t5 = m(C3S5, x[5]).wrapping_sub(m(C5S3, x[3]));
    let t6 = m(C5S3, x[5]).wrapping_add(m(C3S5, x[3]));
    let t7 = m(C7S1, x[7]).wrapping_add(m(C1S7, x[1]));
    let t0 = m(C4S4, x[0].wrapping_add(x[4]));
    let t1 = m(C4S4, x[0].wrapping_sub(x[4]));
    // Stage 2.
    let s4 = t4.wrapping_add(t5);
    let s5 = m(C4S4, t4.wrapping_sub(t5));
    let s7 = t7.wrapping_add(t6);
    let s6 = m(C4S4, t7.wrapping_sub(t6));
    // Stage 3.
    let u0 = t0.wrapping_add(t3);
    let u3 = t0.wrapping_sub(t3);
    let u1 = t1.wrapping_add(t2);
    let u2 = t1.wrapping_sub(t2);
    let u6 = s6.wrapping_add(s5);
    let u5 = s6.wrapping_sub(s5);
    // Stage 4.
    [
        u0.wrapping_add(s7),
        u1.wrapping_add(u6),
        u2.wrapping_add(u5),
        u3.wrapping_add(s4),
        u3.wrapping_sub(s4),
        u2.wrapping_sub(u5),
        u1.wrapping_sub(u6),
        u0.wrapping_sub(s7),
    ]
}

/// Inverse transform of dequantized coefficients in natural order
/// (`coefs[8 * v + u]`) into residuals `out[8 * row + col]`, rows counted
/// from the bottom of the block like everything in Theora.
pub(crate) fn idct8x8(coefs: &[i16; 64], out: &mut [i16; 64]) {
    let mut w = [0i16; 64];
    // Rows of the input become columns of w.
    for i in 0..8 {
        let r: [i16; 8] = coefs[i * 8..i * 8 + 8].try_into().unwrap();
        if r == [0; 8] {
            continue;
        }
        let y = idct8(r);
        for k in 0..8 {
            w[i + 8 * k] = y[k];
        }
    }
    // Rows of w become columns of the output.
    for i in 0..8 {
        let r: [i16; 8] = w[i * 8..i * 8 + 8].try_into().unwrap();
        let y = idct8(r);
        for k in 0..8 {
            out[i + 8 * k] = y[k];
        }
    }
    for v in out.iter_mut() {
        *v = ((*v as i32 + 8) >> 4) as i16;
    }
}

/// The DC-only shortcut of 0x1002fd60 (libtheora 1.0 `oc_state_frag_recon_c`):
/// used when fewer than two coefficients were decoded. The dequantization of
/// the DC is rounded here and nowhere else.
#[inline]
pub(crate) fn dc_only(dc: i16, dc_quant: u16) -> i16 {
    ((dc as i32 * dc_quant as i32 + 15) >> 5) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_only_block_matches_shortcut_for_real_values() {
        // The shortcut and the full transform agree for every dequantized DC a
        // Theora quantizer can produce in practice (multiples of 4 below 10864).
        for x in (-10860i32..10860).step_by(4) {
            let mut c = [0i16; 64];
            c[0] = x as i16;
            let mut out = [0i16; 64];
            idct8x8(&c, &mut out);
            let s = ((x + 15) >> 5) as i16;
            assert!(out.iter().all(|&v| v == s), "dc {x}: {} vs {s}", out[0]);
        }
    }

    #[test]
    fn single_ac_coefficient() {
        // Hand-computed with the 16-bit rules: a lone (u=1, v=0) coefficient.
        let mut c = [0i16; 64];
        c[1] = 100;
        let mut out = [0i16; 64];
        idct8x8(&c, &mut out);
        // Every row is the same horizontal cosine.
        for r in 1..8 {
            assert_eq!(out[r * 8..r * 8 + 8], out[0..8]);
        }
        // Antisymmetric around the centre up to truncation, falling.
        for k in 0..4 {
            assert!((out[k] + out[7 - k]).abs() <= 1, "{out:?}");
        }
        assert!(out[0] >= out[1] && out[1] >= out[2] && out[2] >= out[3] && out[3] > 0 && out[0] > out[3], "{out:?}");
    }
}
