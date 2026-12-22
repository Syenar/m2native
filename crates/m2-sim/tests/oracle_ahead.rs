//! Differential check of passage cost ahead along a locomotion path
//! (scene.dll 0x100efa40) against calls recorded with
//! tools/oracle/record_ahead.js; set `M2_AHEAD_RECORDING`. The area costs
//! met on the way come from the recording.

mod common;

use common::{arr, f, u};
use m2_sim::cost::{passage_ahead, CostGrid, CostTables, BLOCKED};
use m2_sim::curve::{Arc, Controller, Line, Seg, Traj};
use m2_sim::loco::V2;
use m2_sim::num::Lcg;
use serde_json::Value;

fn wv(t: &[Value], i: usize) -> V2 {
    V2::new(f(&t[i]), f(&t[i + 1]))
}

fn seg(s: &Value) -> Option<Seg> {
    let t = arr(&s["traj"]);
    let traj = match s["kind"].as_str().unwrap() {
        "line" => Traj::Line(Line { len: f(&t[2]), a: wv(t, 4), d: wv(t, 6), dir: wv(t, 8) }),
        "arc" => Traj::Arc(Arc { len: f(&t[2]), a0: f(&t[4]), sweep: f(&t[5]), r: f(&t[6]), c: wv(t, 7) }),
        _ => return None,
    };
    Some(Seg { traj, flags: u(&s["flags"]), to_stop: f(&s["toStop"]) })
}

fn ctl(c: &Value) -> Controller {
    Controller { seg: u(&c[0]) as usize, t: f(&c[1]), dist: f(&c[2]), total: f(&c[3]) }
}

#[test]
fn passage_ahead_matches_recorded_game() {
    let Ok(path) = std::env::var("M2_AHEAD_RECORDING") else {
        eprintln!("set M2_AHEAD_RECORDING to check a recording");
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let hm = lines.next().unwrap();
    let hex = hm["cells"].as_str().unwrap().as_bytes();
    let cells = hex.chunks(4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    let grid = CostGrid { spacing: f(&hm["spacing"]), off: [f(&hm["off"][0]), f(&hm["off"][1])], w: u(&hm["w"]) as i32, h: u(&hm["h"]) as i32, cells };
    let k = f(&hm["K"]);
    let (mut calls, mut samples, mut skipped) = (0, 0, 0);
    for (i, r) in lines.enumerate() {
        let Some(segs) = arr(&r["segs"]).iter().map(seg).collect::<Option<Vec<Seg>>>() else {
            skipped += 1;
            continue;
        };
        let tab = |v: &Value| -> [f32; 16] { core::array::from_fn(|j| f(&v[j])) };
        let tabs = CostTables { a: tab(&r["a"]), b: tab(&r["b"]) };
        let mut rng = Lcg { state: u(&r["rng"][0]), counter: u(&r["rng"][1]) };
        let rs = arr(&r["samples"]);
        let mut n = 0usize;
        let (_, used, got) = passage_ahead(&grid, &tabs, &segs, ctl(&r["c"]), f(&r["d"]), k, &mut rng, |_, _| {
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
            assert_eq!(g.c, ctl(&s["c"]), "call {i} sample {j} controller");
            assert_eq!(g.rem.to_bits(), u(&s["rem"]), "call {i} sample {j} budget left");
            assert_eq!([g.p.x.to_bits(), g.p.y.to_bits()], [u(&s["p"][0]), u(&s["p"][1])], "call {i} sample {j} position");
            assert_eq!(g.terrain.to_bits(), u(&s["terrain"]), "call {i} sample {j} terrain");
            assert_eq!(g.acc.to_bits(), u(&s["acc"]), "call {i} sample {j} total");
        }
        if !r["used"].is_null() {
            assert_eq!(used.to_bits(), u(&r["used"]), "call {i}: distance used");
        }
        assert_eq!([rng.state, rng.counter], [u(&r["rngAfter"][0]), u(&r["rngAfter"][1])], "call {i}: generator after");
        calls += 1;
        samples += got.len();
    }
    eprintln!("{calls} passages ahead ({samples} samples) match; {skipped} on other shapes skipped");
}
