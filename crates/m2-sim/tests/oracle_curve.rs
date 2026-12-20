//! Differential check of path curves against the original game
//! (scene.dll eCurveBuilder and ePath, recorded on single_01 with
//! tools/oracle/record_curve.js; oracle_curve.json).
//!
//! For each recorded curve:
//! * `build_rotors` from the same waypoints, radii and directions gives the
//!   recorded rotors;
//! * `clean_rotors` gives the rotors the game had when it checked passability;
//! * `create` + `build` on the game's final rotors (after its passability
//!   check, which needs the terrain) give the recorded lines and arcs, flags
//!   and distances to the next stop.

use m2_sim::curve::{build, create, CurveBuilder, Rotor, Seg, Traj};
use m2_sim::loco::V2;
use serde_json::Value;

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}
fn v2(v: &Value) -> V2 {
    V2::new(f(&v[0]), f(&v[1]))
}
fn w(v: &Value, i: usize) -> u32 {
    v[i].as_u64().unwrap() as u32
}
fn wf(v: &Value, i: usize) -> f32 {
    f32::from_bits(w(v, i))
}
fn wv(v: &Value, i: usize) -> V2 {
    V2::new(wf(v, i), wf(v, i + 1))
}

fn rotor(r: &Value) -> Rotor {
    let b = w(r, 7);
    Rotor {
        pos: wv(r, 0),
        r: wf(r, 2),
        base: wv(r, 3),
        dir: wv(r, 5),
        flag: b & 0xff != 0,
        has_in: (b >> 8) & 0xff != 0,
        has_out: (b >> 16) & 0xff != 0,
        tin: wv(r, 8),
        tout: wv(r, 10),
        level: w(r, 12) as i32,
        step: wf(r, 13),
        r_min: wf(r, 14),
    }
}

/// The geometry of a rotor (what BuildRotors and CleanRotors decide).
fn shape(r: &Rotor) -> (V2, f32, V2, V2, bool, i32) {
    (r.pos, r.r, r.base, r.dir, r.flag, r.level)
}

fn builder(c: &Value) -> CurveBuilder {
    let pts = c["pts"].as_array().unwrap().iter().map(v2).collect();
    let mut b = CurveBuilder::new(pts, f(&c["rmin"]), f(&c["R"]));
    assert_eq!(b.step, f(&c["step"]));
    if !c["start"].is_null() {
        b.start_dir = Some(v2(&c["start"]));
    }
    if !c["end"].is_null() {
        b.end_dir = Some(v2(&c["end"]));
    }
    b
}

fn rotors(v: &Value) -> Vec<Rotor> {
    v.as_array().unwrap().iter().map(rotor).collect()
}

#[test]
fn rotors_match_recorded_curves() {
    let d: Value = serde_json::from_str(include_str!("oracle_curve.json")).unwrap();
    let curves = d["curves"].as_array().unwrap();
    assert!(curves.len() > 200);
    for (i, c) in curves.iter().enumerate() {
        let mut b = builder(c);
        b.build_rotors();
        let want: Vec<_> = rotors(&c["built"]).iter().map(shape).collect();
        let got: Vec<_> = b.rotors.iter().map(shape).collect();
        assert_eq!(got, want, "curve {i}: BuildRotors");
        b.clean_rotors();
        let want = rotors(&c["clean"]);
        for (k, (g, w)) in b.rotors.iter().zip(&want).enumerate() {
            assert_eq!(shape(g), shape(w), "curve {i} rotor {k}: CleanRotors");
            assert_eq!((g.tin, g.tout, g.has_in, g.has_out), (w.tin, w.tout, w.has_in, w.has_out), "curve {i} rotor {k}: tangents");
        }
    }
}

#[test]
fn segments_match_recorded_paths() {
    let d: Value = serde_json::from_str(include_str!("oracle_curve.json")).unwrap();
    let mut n = 0;
    for (i, c) in d["curves"].as_array().unwrap().iter().enumerate() {
        let mut b = builder(c);
        b.rotors = rotors(&c["final"]);
        let mut segs = create(&b);
        build(&mut segs);
        let want = c["segs"].as_array().unwrap();
        // The exe may put a task of its own first (0x4be920); compare the tail.
        let skip = want.len().checked_sub(segs.len()).unwrap_or_else(|| panic!("curve {i}: {} segments, game {}", segs.len(), want.len()));
        for (k, (g, s)) in segs.iter().zip(&want[skip..]).enumerate() {
            check(i, k, g, s);
            n += 1;
        }
    }
    eprintln!("{n} segments match");
}

fn check(i: usize, k: usize, g: &Seg, s: &Value) {
    let t = &s["traj"];
    match (g.traj, s["arc"].as_bool().unwrap()) {
        (Traj::Line(l), false) => {
            assert_eq!((l.len, l.a, l.d, l.dir), (wf(t, 2), wv(t, 4), wv(t, 6), wv(t, 8)), "curve {i} seg {k}: line");
        }
        (Traj::Arc(a), true) => {
            assert_eq!((a.len, a.a0, a.sweep, a.r, a.c), (wf(t, 2), wf(t, 4), wf(t, 5), wf(t, 6), wv(t, 7)), "curve {i} seg {k}: arc");
        }
        _ => panic!("curve {i} seg {k}: kind differs: {g:?} vs {s}"),
    }
    assert_eq!(g.flags, s["flags"].as_u64().unwrap() as u32, "curve {i} seg {k}: flags");
    assert_eq!(g.to_stop, f(&s["toStop"]), "curve {i} seg {k}: distance to stop");
}
