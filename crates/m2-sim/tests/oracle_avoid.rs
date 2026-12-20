//! Differential check of unit avoidance against calls recorded from the
//! original game (Majesty2.exe 0x41f760) on single_01 with a crowd of rats
//! (oracle_avoid.json, from tools/oracle/record_avoid.js): every call with
//! neighbours, plus calls where only the offset relaxes and calls with no
//! offset at all. For each call the Rust `avoid` gets the same radius, quant,
//! step, offset and neighbours, and must give the same new offset, bit for
//! bit, and push the same neighbours to the same spots.

use m2_sim::avoid::{avoid, Neighbour};
use m2_sim::loco::V2;

fn f(v: &serde_json::Value) -> f32 {
    v.as_f64().unwrap() as f32
}
fn v2(v: &serde_json::Value) -> V2 {
    V2::new(f(&v[0]), f(&v[1]))
}

#[test]
fn avoidance_matches_recorded_calls() {
    let d: serde_json::Value = serde_json::from_str(include_str!("oracle_avoid.json")).unwrap();
    let calls = d["calls"].as_array().unwrap();
    assert!(calls.len() > 1000);
    let mut pushes = 0;
    for (i, c) in calls.iter().enumerate() {
        let nb: Vec<Neighbour> = c["nb"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| Neighbour { pos: V2::new(f(&n[0]), f(&n[1])), radius: f(&n[2]), moving: n[3].as_u64().unwrap() != 0 })
            .collect();
        let want_pushed: Vec<V2> = c["pushed"].as_array().unwrap().iter().map(v2).collect();
        // A push the game did not make was refused because the spot was blocked.
        let blocked = |p: V2| !want_pushed.iter().any(|q| (q.x - p.x).abs() < 1e-3 && (q.y - p.y).abs() < 1e-3);
        let got = avoid(f(&c["rs"]), v2(&c["old"]), v2(&c["new"]), v2(&c["off0"]), &nb, f(&c["dt"]), blocked);
        let want = v2(&c["off1"]);
        let got_pushed: Vec<V2> = got.pushed.iter().map(|p| p.1).collect();
        assert_eq!(got_pushed, want_pushed, "call {i}: pushes");
        pushes += want_pushed.len();
        assert_eq!(got.offset, want, "call {i}: offset (game rounding must match bit for bit)");
    }
    eprintln!("{} calls bit-exact; {pushes} pushes", calls.len());
    assert!(pushes > 0);
}
