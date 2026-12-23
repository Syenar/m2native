//! `kingdoms.fogmap.tga`: every kingdom's explored map.
//!
//! Writer Majesty2.exe 0x59c150 (on event 0x3312, after the mission layer
//! is stored): an 18-byte TGA header (type 3, grey; width 0x200, height
//! `kingdoms * 0x200`, 1 bit per pixel, descriptor 0x20), then for each
//! kingdom of the kingdoms extender, in its order (0x6548e0), 0x8000 bytes
//! from 0x4d0f40: explored cell `i` of the M2Fogmap (`i = ix * 512 + iy`,
//! x-major, the byte at fogmap +8 + i) is bit `0x80 >> (i & 7)` of byte
//! `i >> 3`. Loader 0x59c370 (from 0x6554f0).

use anyhow::{bail, Result};

pub const CELLS: usize = 512;
const PLANE: usize = CELLS * CELLS / 8;

/// The explored maps of a save, one per kingdom in the kingdoms block's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FogMaps {
    planes: Vec<Vec<u8>>,
}

impl FogMaps {
    pub fn parse(data: &[u8]) -> Result<FogMaps> {
        if data.len() < 18 {
            bail!("fog map: short header");
        }
        let (kind, w, h, bpp) = (data[2], u16::from_le_bytes([data[12], data[13]]) as usize, u16::from_le_bytes([data[14], data[15]]) as usize, data[16]);
        let skip = 18 + data[0] as usize;
        if kind != 3 || w != CELLS || bpp != 1 || h % CELLS != 0 {
            bail!("fog map: not the game's layout (type {kind}, {w}x{h}, {bpp} bpp)");
        }
        let n = h / CELLS;
        if data.len() < skip + n * PLANE {
            bail!("fog map: {} bytes for {n} kingdoms", data.len());
        }
        Ok(FogMaps { planes: (0..n).map(|k| data[skip + k * PLANE..skip + (k + 1) * PLANE].to_vec()).collect() })
    }

    pub fn kingdoms(&self) -> usize {
        self.planes.len()
    }

    /// Kingdom `k`'s cells as M2Fogmap holds them: 512 x 512 bytes, 1 for
    /// explored, `ix * 512 + iy`.
    pub fn cells(&self, k: usize) -> Option<Vec<u8>> {
        let p = self.planes.get(k)?;
        Some((0..CELLS * CELLS).map(|i| (p[i >> 3] >> (7 - (i & 7))) & 1).collect())
    }

    /// The file 0x59c150 writes for these cells (one 512 x 512 plane per kingdom).
    pub fn write(cells: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0u8; 18];
        out[2] = 3;
        out[12..14].copy_from_slice(&(CELLS as u16).to_le_bytes());
        out[14..16].copy_from_slice(&((cells.len() * CELLS) as u16).to_le_bytes());
        out[16] = 1;
        out[17] = 0x20;
        for c in cells {
            let mut p = vec![0u8; PLANE];
            for (i, &v) in c.iter().enumerate().take(CELLS * CELLS) {
                if v != 0 {
                    p[i >> 3] |= 0x80 >> (i & 7);
                }
            }
            out.extend_from_slice(&p);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_round_trip() {
        let mut a = vec![0u8; CELLS * CELLS];
        a[0] = 1;
        a[7] = 1;
        a[511 * 512 + 3] = 1;
        let b = vec![0u8; CELLS * CELLS];
        let f = FogMaps::write(&[a.clone(), b.clone()]);
        assert_eq!(f.len(), 18 + 2 * PLANE);
        assert_eq!(f[18], 0x81);
        let m = FogMaps::parse(&f).unwrap();
        assert_eq!(m.kingdoms(), 2);
        assert_eq!(m.cells(0).unwrap(), a);
        assert_eq!(m.cells(1).unwrap(), b);
    }
}
