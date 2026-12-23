//! `sshot.dds`, a save's thumbnail.
//!
//! The game writes it from a screen grab (`tmp_sshot.dds`, Majesty2.exe
//! 0x613740 uses "tmp_sshot.dds", 0x6150d0 "/sshot.dds", 0x66fc00 "sshot.dds"; docs/saves.md
//! §7.7): a 256 x 256 DXT1 DDS with one level. The header of the real
//! files: size 0x7c, flags 0x1007 (caps, height, width, pixel format), no
//! pitch, depth or mip count, pixel format FOURCC `DXT1`, caps 0x1000
//! (texture) [S]. 128 + 32768 bytes.

pub const SIZE: usize = 256;

/// The DDS file for a 256 x 256 RGBA picture (row major, top row first).
pub fn write(rgba: &[u8]) -> Vec<u8> {
    assert_eq!(rgba.len(), SIZE * SIZE * 4);
    let mut out = vec![0u8; 128];
    out[0..4].copy_from_slice(b"DDS ");
    let put = |o: &mut Vec<u8>, at: usize, v: u32| o[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut out, 4, 0x7c);
    put(&mut out, 8, 0x1007);
    put(&mut out, 12, SIZE as u32);
    put(&mut out, 16, SIZE as u32);
    put(&mut out, 76, 0x20);
    put(&mut out, 80, 4);
    out[84..88].copy_from_slice(b"DXT1");
    put(&mut out, 108, 0x1000);
    for by in 0..SIZE / 4 {
        for bx in 0..SIZE / 4 {
            let mut px = [[0u8; 3]; 16];
            for (k, p) in px.iter_mut().enumerate() {
                let (x, y) = (bx * 4 + k % 4, by * 4 + k / 4);
                let i = (y * SIZE + x) * 4;
                *p = [rgba[i], rgba[i + 1], rgba[i + 2]];
            }
            out.extend_from_slice(&block(&px));
        }
    }
    out
}

/// Scale any RGBA picture to 256 x 256 (box filter / nearest).
pub fn resize(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; SIZE * SIZE * 4];
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return out;
    }
    for y in 0..SIZE {
        let (y0, y1) = (y * h / SIZE, ((y + 1) * h / SIZE).max(y * h / SIZE + 1).min(h));
        for x in 0..SIZE {
            let (x0, x1) = (x * w / SIZE, ((x + 1) * w / SIZE).max(x * w / SIZE + 1).min(w));
            let mut s = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    for c in 0..4 {
                        s[c] += rgba[(yy * w + xx) * 4 + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            for c in 0..4 {
                out[(y * SIZE + x) * 4 + c] = (s[c] / n) as u8;
            }
        }
    }
    out
}

fn to565(c: [u8; 3]) -> u16 {
    ((c[0] as u16 >> 3) << 11) | ((c[1] as u16 >> 2) << 5) | (c[2] as u16 >> 3)
}

fn from565(v: u16) -> [i32; 3] {
    let r = ((v >> 11) & 31) as i32;
    let g = ((v >> 5) & 63) as i32;
    let b = (v & 31) as i32;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

/// One DXT1 block: the two extreme colours by luminance, four-colour mode.
fn block(px: &[[u8; 3]; 16]) -> [u8; 8] {
    let lum = |c: &[u8; 3]| c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32;
    let hi = px.iter().max_by_key(|c| lum(c)).unwrap();
    let lo = px.iter().min_by_key(|c| lum(c)).unwrap();
    let (mut a, mut b) = (to565(*hi), to565(*lo));
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    let mut idx = 0u32;
    if a != b {
        let (ca, cb) = (from565(a), from565(b));
        let pal = [ca, cb, [0, 1, 2].map(|k| (2 * ca[k] + cb[k]) / 3), [0, 1, 2].map(|k| (ca[k] + 2 * cb[k]) / 3)];
        for (k, p) in px.iter().enumerate() {
            let best = (0..4)
                .min_by_key(|&j| (0..3).map(|c| (p[c] as i32 - pal[j][c]).pow(2)).sum::<i32>())
                .unwrap();
            idx |= (best as u32) << (2 * k);
        }
    }
    let mut o = [0u8; 8];
    o[0..2].copy_from_slice(&a.to_le_bytes());
    o[2..4].copy_from_slice(&b.to_le_bytes());
    o[4..8].copy_from_slice(&idx.to_le_bytes());
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout_of_the_real_files() {
        let f = super::write(&vec![128u8; super::SIZE * super::SIZE * 4]);
        assert_eq!(f.len(), 32896);
        assert_eq!(&f[0..4], b"DDS ");
        assert_eq!(&f[84..88], b"DXT1");
    }
}
