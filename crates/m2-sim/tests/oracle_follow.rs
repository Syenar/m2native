//! Differential check of path following against the original game
//! (Majesty2.exe FollowPath 0x4baa50 with scene.dll's eController, recorded
//! on single_01 with tools/oracle/record_follow.js; oracle_follow.json).
//!
//! Each step gives the unit's speed, quant, land normal, matrix rows,
//! avoidance offset and controller; `follow_step` must give the same
//! MoveToEnd distance, controller afterwards, path point and tangent, heading
//! change, new forward vector and new position.

use m2_sim::curve::{follow_step, Arc, Controller, Line, Seg, Traj};
use m2_sim::loco::V2;
use serde_json::Value;

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}
fn v2(v: &Value) -> V2 {
    V2::new(f(&v[0]), f(&v[1]))
}
fn wf(v: &Value, i: usize) -> f32 {
    f32::from_bits(v[i].as_u64().unwrap() as u32)
}
fn wv(v: &Value, i: usize) -> V2 {
    V2::new(wf(v, i), wf(v, i + 1))
}

fn seg(s: &Value) -> Seg {
    let t = &s["traj"];
    let traj = if s["arc"].as_bool().unwrap() {
        Traj::Arc(Arc { len: wf(t, 2), a0: wf(t, 4), sweep: wf(t, 5), r: wf(t, 6), c: wv(t, 7) })
    } else {
        Traj::Line(Line { len: wf(t, 2), a: wv(t, 4), d: wv(t, 6), dir: wv(t, 8) })
    };
    Seg { traj, flags: s["flags"].as_u64().unwrap() as u32, to_stop: f(&s["toStop"]) }
}

fn ctl(c: &Value) -> Controller {
    Controller { seg: c[0].as_u64().unwrap() as usize, t: f(&c[1]), dist: f(&c[2]), total: f(&c[3]) }
}

#[test]
fn follow_steps_match_recorded_game() {
    let d: Value = serde_json::from_str(include_str!("oracle_follow.json")).unwrap();
    let paths: Vec<Vec<Seg>> = d["paths"].as_array().unwrap().iter().map(|p| p.as_array().unwrap().iter().map(seg).collect()).collect();
    let steps = d["steps"].as_array().unwrap();
    assert!(steps.len() > 2000);
    let mut placed = 0;
    for (i, s) in steps.iter().enumerate() {
        let segs = &paths[s["p"].as_u64().unwrap() as usize];
        let mut c = ctl(&s["c0"]);
        let n = (f(&s["n"][0]), f(&s["n"][1]));
        let r = follow_step(&mut c, segs, f(&s["v"]), f(&s["dt"]), n, v2(&s["fwd"]), v2(&s["side"]), v2(&s["off0"]));
        assert_eq!(r.d, f(&s["d"]), "step {i}: distance");
        assert_eq!(c, ctl(&s["c1"]), "step {i}: controller");
        assert_eq!(c.position(segs), v2(&s["P"]), "step {i}: path point");
        assert_eq!(c.tangent(segs), v2(&s["tan"]), "step {i}: tangent");
        assert_eq!(r.turn, f(&s["turn"]), "step {i}: turn");
        // A blocked step (repath requested) leaves the unit where it was.
        if s["rc"].as_u64().unwrap() == 0 {
            assert_eq!(r.fwd, v2(&s["fwd1"]), "step {i}: forward");
            assert_eq!(r.pos, v2(&s["pos1"]), "step {i}: position");
            placed += 1;
        }
    }
    eprintln!("{} steps match, {placed} placed", steps.len());
}
