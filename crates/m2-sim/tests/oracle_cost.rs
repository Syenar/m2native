//! Differential check of terrain passage cost (scene.dll 0x100ee5a0 and the
//! walk in 0x100ef550) against calls recorded with
//! tools/oracle/record_cost.js; set `M2_COST_RECORDING` to the recording.

mod common;

use common::{arr, f, u};
use m2_sim::cost::{evaluate, CostGrid, CostTables};
use m2_sim::loco::V2;
use serde_json::Value;

#[test]
fn terrain_cost_matches_recorded_game() {
    let Ok(path) = std::env::var("M2_COST_RECORDING") else {
        eprintln!("set M2_COST_RECORDING to check a recording");
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str::<Value>(l).unwrap());
    let hm = lines.next().unwrap();
    assert_eq!(hm["kind"], "heightmap");
    let hex = hm["cells"].as_str().unwrap().as_bytes();
    let cells = hex.chunks(4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    let grid = CostGrid { spacing: f(&hm["spacing"]), off: [f(&hm["off"][0]), f(&hm["off"][1])], w: u(&hm["w"]) as i32, h: u(&hm["h"]) as i32, cells };
    let k = f(&hm["K"]);
    let (mut calls, mut steps, mut blocked, mut skipped) = (0, 0, 0, 0);
    for (i, r) in lines.enumerate() {
        let rs = arr(&r["steps"]);
        if rs.is_empty() {
            skipped += 1;
            continue;
        }
        let tab = |v: &Value| -> [f32; 16] { core::array::from_fn(|j| f(&v[j])) };
        let t = CostTables { a: tab(&r["a"]), b: tab(&r["b"]) };
        let from = V2::new(f(&r["from"][0]), f(&r["from"][1]));
        let to = V2::new(f(&r["to"][0]), f(&r["to"][1]));
        let start = f(&rs[0][2]);
        let (_, hit, got) = evaluate(&grid, &t, from, to, start, k);
        assert_eq!(got.len(), rs.len(), "call {i}: step count");
        for (j, (g, s)) in got.iter().zip(rs).enumerate() {
            let want = [u(&s[0]), u(&s[1]), u(&s[2]), u(&s[3])];
            let have = [g.p.x.to_bits(), g.p.y.to_bits(), g.before.to_bits(), g.after.to_bits()];
            assert_eq!(have, want, "call {i} step {j}: {g:?}");
        }
        calls += 1;
        steps += got.len();
        blocked += hit as usize;
    }
    eprintln!("{calls} cost walks ({steps} steps, {blocked} blocked) match; {skipped} ended before the walk");
}
