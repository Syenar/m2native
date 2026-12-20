//! Differential check against FootMover ticks recorded from the original game
//! on single_01 (oracle_movement.json, from tools/oracle/record_movement.js).
//!
//! * Every mover definition seen: turning radii and effective speed must match
//!   the game's stored floats bit for bit.
//! * Moving ticks: on straight steps the distance covered must equal
//!   `step_distance(dt)`; turning steps cover the chord of an arc, which is
//!   shorter. A few ticks (52 of 2,000, all with another unit nearby) cover
//!   more: the unit is placed at path position + avoidance offset
//!   (FollowPath 0x4baa50, docs/simulation.md §2.7), and that offset changes
//!   by at most |rep| <= 4 m/s per quant as units pass and then relax back.
//!   So the extra distance must stay within 4 * dt (observed: <= 0.41 m/s).

use m2_sim::loco::{FootMover, SpeedMode};

fn doc() -> serde_json::Value {
    serde_json::from_str(include_str!("oracle_movement.json")).unwrap()
}
fn f(v: &serde_json::Value) -> f32 {
    v.as_f64().unwrap() as f32
}

#[test]
fn radii_and_speed_match_recorded_movers() {
    let d = doc();
    let configs = d["configs"].as_array().unwrap();
    assert!(!configs.is_empty());
    for c in configs {
        let s = c["speeds"].as_array().unwrap();
        let mut m = FootMover::new([f(&s[0]), f(&s[1]), f(&s[2])], f(&c["angleSpeed"]), f(&c["stepLength"]), false);
        let mode = match c["mode"].as_u64().unwrap() {
            0 => SpeedMode::Walk,
            1 => SpeedMode::Run,
            _ => SpeedMode::Slow,
        };
        m.set_speed_mode(mode);
        assert_eq!(m.r.to_bits(), f(&c["R"]).to_bits(), "R for {c}");
        assert_eq!(m.r_min.to_bits(), f(&c["rMin"]).to_bits(), "rMin for {c}");
        assert_eq!(m.cur_speed.to_bits(), f(&c["curSpeed"]).to_bits(), "curSpeed for {c}");
    }
}

#[test]
fn distance_per_tick_matches_recorded_ticks() {
    let d = doc();
    let ticks = d["ticks"].as_array().unwrap();
    let (mut exact, mut faster, mut total) = (0, 0, 0);
    for (i, t) in ticks.iter().enumerate() {
        let t: Vec<f64> = t.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let m = FootMover { cur_speed: t[1] as f32, ..Default::default() };
        let want = m.step_distance(t[0] as f32) as f64;
        let got = (t[4] - t[2]).hypot(t[5] - t[3]);
        // Positions are f32 near |x| < 100: allow a few of their ulps.
        assert!(got <= want + 4.0 * t[0] + 1e-4, "tick {i}: moved {got}, step {want}, beyond the avoidance limit");
        total += 1;
        if got > want + 1e-4 {
            faster += 1;
        }
        if (got - want).abs() <= 1e-4 {
            exact += 1;
        }
    }
    assert!(total >= 1000);
    assert!(exact * 2 > total, "only {exact} of {total} straight steps matched");
    assert!(faster * 20 < total, "{faster} of {total} ticks moved faster than their speed");
}
