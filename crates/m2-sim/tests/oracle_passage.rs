//! Differential check of passage cost along trajectories (scene.dll
//! 0x100ef890 with 0x100eec10) against calls recorded with
//! tools/oracle/record_passage.js; set `M2_PASSAGE_RECORDING`. The area
//! costs met on the way come from the recording.

mod common;

use common::{arr, f, u};
use m2_sim::cost::{passage, CostGrid, CostTables, BLOCKED};
use m2_sim::curve::{Arc, Line, Traj};
use m2_sim::loco::V2;
use m2_sim::num::Lcg;
use serde_json::Value;

fn wf(t: &[Value], i: usize) -> f32 {
    f(&t[i])
}
fn wv(t: &[Value], i: usize) -> V2 {
    V2::new(f(&t[i]), f(&t[i + 1]))
}

#[test]
fn passage_cost_matches_recorded_game() {
    let Ok(path) = std::env::var("M2_PASSAGE_RECORDING") else {
        eprintln!("set M2_PASSAGE_RECORDING to check a recording");
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let hm = lines.next().unwrap();
    let hex = hm["cells"].as_str().unwrap().as_bytes();
    let cells = hex.chunks(4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    let grid = CostGrid { spacing: f(&hm["spacing"]), off: [f(&hm["off"][0]), f(&hm["off"][1])], w: u(&hm["w"]) as i32, h: u(&hm["h"]) as i32, cells };
    let k = f(&hm["K"]);
    let (mut calls, mut samples, mut with_areas, mut skipped) = (0, 0, 0, 0);
    for (i, r) in lines.enumerate() {
        let t = arr(&r["traj"]["raw"]);
        let traj = match r["traj"]["kind"].as_str().unwrap() {
            "line" => Traj::Line(Line { len: wf(t, 2), a: wv(t, 4), d: wv(t, 6), dir: wv(t, 8) }),
            "arc" => Traj::Arc(Arc { len: wf(t, 2), a0: wf(t, 4), sweep: wf(t, 5), r: wf(t, 6), c: wv(t, 7) }),
            _ => {
                skipped += 1;
                continue;
            }
        };
        let tab = |v: &Value| -> [f32; 16] { core::array::from_fn(|j| f(&v[j])) };
        let tabs = CostTables { a: tab(&r["a"]), b: tab(&r["b"]) };
        let mut rng = Lcg { state: u(&r["rng"][0]), counter: u(&r["rng"][1]) };
        let rs = arr(&r["samples"]);
        let mut n = 0usize;
        let (_, got) = passage(&grid, &tabs, &traj, f(&r["t0"]), f(&r["t1"]), k, &mut rng, |_, _| {
            let sums = rs.get(n).map(|s| arr(&s["areas"]).iter().map(f).collect::<Vec<f32>>()).unwrap_or_default();
            n += 1;
            match sums.last() {
                None => 0.0,
                Some(&x) if x >= BLOCKED => BLOCKED as f64,
                Some(&x) => x as f64,
            }
        });
        assert_eq!(got.len(), rs.len(), "call {i}: sample count");
        for (j, (g, s)) in got.iter().zip(rs).enumerate() {
            assert_eq!(g.t.to_bits(), u(&s["t"]), "call {i} sample {j} t");
            assert_eq!([g.p.x.to_bits(), g.p.y.to_bits()], [u(&s["p"][0]), u(&s["p"][1])], "call {i} sample {j} position");
            assert_eq!(g.terrain.to_bits(), u(&s["terrain"]), "call {i} sample {j} terrain");
            assert_eq!(g.acc.to_bits(), u(&s["acc"]), "call {i} sample {j} total");
            with_areas += !arr(&s["areas"]).is_empty() as usize;
        }
        assert_eq!([rng.state, rng.counter], [u(&r["rngAfter"][0]), u(&r["rngAfter"][1])], "call {i}: generator after");
        calls += 1;
        samples += got.len();
    }
    eprintln!("{calls} trajectory passages ({samples} samples, {with_areas} meeting areas) match; {skipped} of other shapes skipped");
}
