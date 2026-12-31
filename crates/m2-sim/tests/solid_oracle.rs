//! A `record_rigid.js` run with the Intersecting hooks (`M2_ORACLE_RIGID` =
//! its rigid.jsonl): the `dirs` row must be `solid::directions()`, and every
//! `isx` call to traceable.dll's `xTraceable::Intersecting` (0x1000bd70) put
//! through `solid::intersecting` must give the recorded result and, when
//! the shapes meet, the recorded ePenetration bit for bit. Shapes by
//! vtable: 0x1000d470 eBox (+0x38 half sizes), 0x1000d43c eCylinder (+0x38
//! half height, +0x3c radius), 0x1000d50c ePolyhedron (vertices) [O].
//! Does nothing without the variable.
use m2_sim::solid::{directions, intersecting, Convex, Placed};

fn u(v: &serde_json::Value) -> u32 {
    v.as_u64().unwrap() as u32
}
fn f(v: &serde_json::Value) -> f32 {
    f32::from_bits(u(v))
}

fn shape(o: &serde_json::Value) -> Option<Convex> {
    let p = |i: usize| f(&o["p"][i]);
    match o["vt"].as_str()? {
        "0x1000d470" => Some(Convex::Box([p(0), p(1), p(2)])),
        "0x1000d43c" => Some(Convex::Cylinder { r: p(1), hh: p(0) }),
        "0x1000d50c" => {
            let v = o["v"].as_array()?;
            Some(Convex::Poly(v.chunks(3).map(|c| [f(&c[0]), f(&c[1]), f(&c[2])]).collect()))
        }
        _ => None,
    }
}

#[test]
fn oracle_intersecting_matches_the_game() {
    let Ok(path) = std::env::var("M2_ORACLE_RIGID") else { return };
    let text = std::fs::read_to_string(path).expect("recording");
    let dirs = directions();
    let (mut n, mut same_rv, mut exact, mut met, mut skipped) = (0, 0, 0, 0, 0);
    let mut worst = 0.0f32;
    for l in text.lines() {
        let Ok(r) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        if r["ev"] == "dirs" {
            let d: Vec<f32> = r["d"].as_array().unwrap().iter().map(f).collect();
            let want: Vec<f32> = dirs.iter().flatten().copied().collect();
            assert_eq!(d.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), want.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "direction table");
            continue;
        }
        if r["ev"] != "isx" {
            continue;
        }
        let (Some(a), Some(b)) = (shape(&r["a"]), shape(&r["b"])) else {
            skipped += 1;
            continue;
        };
        let m = |k: &str| -> [f32; 12] { std::array::from_fn(|i| f(&r[k][i])) };
        let got = intersecting(&Placed { shape: &a, m: m("ma") }, &Placed { shape: &b, m: m("mb") }, &dirs);
        n += 1;
        let rv = u(&r["rv"]) != 0;
        if got.is_some() == rv {
            same_rv += 1;
        } else if n - same_rv <= 3 {
            eprintln!("n {} rv game {rv} port {:?}", r["n"], got);
        }
        if let (true, Some(p)) = (rv, got) {
            met += 1;
            let want: Vec<f32> = r["pen"].as_array().unwrap().iter().map(f).collect();
            let mine = [p.point[0], p.point[1], p.point[2], p.normal[0], p.normal[1], p.normal[2], p.depth];
            if mine.iter().zip(&want).all(|(x, y)| x.to_bits() == y.to_bits()) {
                exact += 1;
            } else {
                let e = mine.iter().zip(&want).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
                if e > worst {
                    worst = e;
                    eprintln!("n {} pen game {:?} port {:?}", r["n"], want, mine);
                }
            }
        }
    }
    eprintln!("isx {n} (skipped {skipped}): result same {same_rv}; met {met}, penetration bit for bit {exact}, worst abs diff {worst}");
    assert!(n > 0);
    assert_eq!(same_rv, n);
    assert_eq!(exact, met);
}
