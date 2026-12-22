//! Replays a tools/oracle/record_buildings.js recording (the building
//! health-percent hook 0x542f80 and the flying-piece direction it draws or
//! normalises) against m2_game::buildings::building::piece_direction. Set
//! M2_BUILDINGS_RECORDING to the jsonl file (several separated by ';');
//! without it the test does nothing.

mod common;

use common::{arr, ev, f, rng, u, Tally};
use m2_game::buildings::building::{piece_direction, VEC3_K};
use m2_sim::num::st;

fn v3(v: &serde_json::Value) -> [f32; 3] {
    let a = arr(v);
    [f(&a[0]), f(&a[1]), f(&a[2])]
}

#[test]
fn buildings_match_recording() {
    let Ok(paths) = std::env::var("M2_BUILDINGS_RECORDING") else { return };
    let mut t = Tally::default();
    for path in paths.split(';') {
        let mut scale = None;
        for (ln, v) in common::read(path).iter().enumerate() {
            let line = ln + 1;
            match ev(v) {
                "consts" => {
                    assert_eq!(v3(&v["k"]).map(f32::to_bits), VEC3_K.map(f32::to_bits), "Vec3::K");
                    // The cosmetic piece scale (x256).
                    assert_eq!(f(&v["scale"]), 256.0, "piece scale");
                    scale = Some(f(&v["scale"]));
                }
                "hp" => {
                    let hit = v3(&v["vin"]);
                    let mut g = rng(&v["rng0"]);
                    let got = piece_direction(hit, &mut g);
                    assert_eq!(g, rng(&v["rng1"]), "{path} line {line}: draws (hit {hit:?})");
                    let len2 = hit.iter().map(|x| *x as f64 * *x as f64).sum::<f64>();
                    let drawn = !(len2 > 0.0);
                    t.add(if drawn { "draws (zero hit)" } else { "no draws (hit)" });
                    let Some(dir) = v.get("dir") else { continue };
                    assert_eq!(got.map(f32::to_bits), v3(dir).map(f32::to_bits), "{path} line {line}: piece_direction({hit:?})");
                    t.add(if drawn { "direction drawn" } else { "direction normalised" });
                    // The drop st(last - pct) picks the scale: x256 unless
                    // the percent fell (then x(pow(drop, c) + 1)x256, not
                    // modelled: cosmetic).
                    let drop = st(f(&v["c0"]) as f64 - f(&v["arg"]) as f64);
                    assert_eq!(drop.to_bits(), u(&v["drop"]), "{path} line {line}: drop");
                    if !(drop > 0.0) {
                        let s = scale.expect("consts line") as f64;
                        assert_eq!(got.map(|x| st(x as f64 * s).to_bits()), v3(&v["vout"]).map(f32::to_bits), "{path} line {line}: scaled direction");
                        t.add("scale (not falling)");
                    }
                }
                other => panic!("line {line}: unknown event {other:?}"),
            }
        }
    }
    t.print("buildings");
}
