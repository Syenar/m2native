//! Explored-map explores against the game (Majesty2.exe M2Fogmap explore
//! 0x4d14a0), recorded by tools/oracle/record_fog.js. Each recorded call is
//! replayed on its own: the map is seeded with the recorded block counters
//! and the window's cells before the call, and after `explore` the window's
//! cells and every block counter must equal the game's, bit for bit. Set
//! `M2_FOG_RECORDING` to the recording (`;` joins several).

use m2_render::fog::{ExploredMap, Rect, CELLS};
use serde_json::Value;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn blocks(s: &str) -> Vec<u32> {
    (0..s.len() / 8).map(|i| u32::from_str_radix(&s[8 * i..8 * i + 8], 16).unwrap()).collect()
}

fn f(v: &Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}

/// Window bits (x-major, LSB first) into a full map's cells.
fn cells(bits: &[u8], w: [usize; 4]) -> Vec<u8> {
    let mut out = vec![0u8; CELLS * CELLS];
    let mut k = 0;
    for ix in w[0]..w[1] {
        for iy in w[2]..w[3] {
            out[ix * CELLS + iy] = (bits[k / 8] >> (k % 8)) & 1;
            k += 1;
        }
    }
    out
}

#[test]
fn oracle_explore() {
    let Ok(paths) = std::env::var("M2_FOG_RECORDING") else {
        eprintln!("set M2_FOG_RECORDING to check a recording");
        return;
    };
    let (mut calls, mut grew) = (0usize, 0usize);
    for path in paths.split(';').filter(|p| !p.is_empty()) {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        for (line, l) in text.lines().enumerate() {
            let Ok(rec) = serde_json::from_str::<Value>(l) else { continue };
            assert_eq!(rec["odd"].as_u64(), Some(0), "{path}:{line}: cells other than 0 and 1");
            let b: Vec<f32> = rec["bounds"].as_array().unwrap().iter().map(f).collect();
            let rect = Rect::new([b[0], b[1]], [b[2], b[3]]).expect("bounds are min x, min y, max x, max y");
            let w: Vec<usize> = rec["win"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
            let w = [w[0], w[1], w[2], w[3]];
            let pos: Vec<f32> = rec["pos"].as_array().unwrap().iter().map(f).collect();
            let r = f(&rec["r"]);
            let before = cells(&unhex(rec["cells"][0].as_str().unwrap()), w);
            let after = cells(&unhex(rec["cells"][1].as_str().unwrap()), w);
            let mut m = ExploredMap::from_parts(before.clone(), blocks(rec["blocks"][0].as_str().unwrap())).unwrap();
            m.explore(&rect, pos[0], pos[1], r);
            let want = ExploredMap::from_parts(after.clone(), vec![0; 256]).unwrap();
            for ix in w[0]..w[1] {
                for iy in w[2]..w[3] {
                    assert_eq!(m.is_set(ix, iy), want.is_set(ix, iy), "{path}:{line}: cell ({ix}, {iy}) at {pos:?} r {r}");
                }
            }
            assert_eq!(m.blocks(), &blocks(rec["blocks"][1].as_str().unwrap())[..], "{path}:{line}: block counters");
            calls += 1;
            grew += (before != after) as usize;
        }
    }
    eprintln!("{calls} explores match ({grew} set new cells)");
    assert!(calls > 0, "no records");
}
