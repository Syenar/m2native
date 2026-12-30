//! Run av2g [R] (record_rigid.js on 13_giant_ogre, 0x10073430 entry and
//! exit): every `Integrate` the game ran without forces or impulses, put
//! through `Body::integrate` from the recorded entry state, must leave the
//! recorded exit state bit for bit. Skipped without the recording.
use m2_sim::rigid::Body;
use std::collections::HashMap;

const REC: &str = "D:/m2native/target/oracle-recordings/av2g-37928/m2oracle-37928-rigid.jsonl";
/// Run av2h [R]: the recorder fixed (force, torque and both impulses whole,
/// gravity and damping from +0x08..+0x1c).
const REC_H: &str = "D:/m2native/target/oracle-recordings/av2h-32640/m2oracle-32640-rigid.jsonl";

fn f(v: &serde_json::Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}

fn fa<const N: usize>(v: &serde_json::Value, o: usize) -> [f32; N] {
    std::array::from_fn(|i| f(&v[o + i]))
}

/// The exit state the step left, in `s1`'s order.
fn state(b: &Body) -> Vec<f32> {
    b.pos.iter().chain(&b.quat).chain(&b.vel).chain(&b.ang).chain(&b.acc).chain(&b.dang).copied().collect()
}

#[test]
fn oracle_unforced_steps_match_the_game() {
    let Ok(text) = std::fs::read_to_string(REC) else { return };
    let mut bodies: HashMap<String, serde_json::Value> = HashMap::new();
    // (steps, bit-exact) for the RK4 step and the contact (Euler) step.
    let mut n = [(0, 0); 2];
    for l in text.lines() {
        let o: serde_json::Value = serde_json::from_str(l).unwrap();
        match o["ev"].as_str() {
            Some("body") => {
                bodies.insert(o["body"].as_str().unwrap().to_string(), o);
            }
            Some("int") => {
                let Some(bd) = bodies.get(o["body"].as_str().unwrap()) else { continue };
                // The run's recorder kept 6 words of force and impulse (the
                // z of torque and angular impulse missing): only steps
                // without any are checked.
                let quiet = |k: &str| o[k].as_array().unwrap().iter().enumerate().all(|(i, x)| i == 3 || x.as_u64() == Some(0));
                if !quiet("f") || !quiet("imp") {
                    continue;
                }
                let s0 = &o["s0"];
                let contact = o["fl"][1].as_u64() == Some(1);
                let want: Vec<f32> = [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 16, 17, 18, 20, 21, 22].iter().map(|&i| f(&o["s1"][i])).collect();
                // Damping is not in the recording: the constructor's 2 s
                // (0x100732b0), or none for the linear one.
                let run = |lin: f32| {
                    let mut b = Body {
                        mass: f(&bd["mass"]),
                        inertia: fa(&bd["inertia"], 0),
                        com: fa(&bd["com"], 0),
                        gravity: [0.0, 0.0, -9.81],
                        lin_damp: lin,
                        ang_damp: 2.0,
                        pos: fa(s0, 0),
                        quat: fa(s0, 4),
                        vel: fa(s0, 8),
                        ang: fa(s0, 12),
                        acc: fa(s0, 16),
                        dang: fa(s0, 20),
                        rest_t: f(&o["sl0"]),
                        dirty: o["fl"][0].as_u64() == Some(1),
                        contact,
                        ..Default::default()
                    };
                    b.derive();
                    b.integrate(f(&o["dt"]));
                    state(&b)
                };
                // Damping is not in the recording: the constructor's 2 s
                // (0x100732b0) for both, or no linear damping.
                let got = [run(0.0), run(2.0)];
                let linear = |g: &Vec<f32>| [0, 1, 2, 7, 8, 9, 13, 14, 15].iter().all(|&i| g[i] == want[i]);
                assert!(got.iter().any(linear), "linear state differs at t {}", o["t"]);
                let hit = got.contains(&want);
                let c = &mut n[contact as usize];
                c.0 += 1;
                c.1 += hit as usize;
            }
            _ => {}
        }
    }
    println!("rk4 {:?} euler {:?}", n[0], n[1]);
    assert!(n[0].0 > 500 && n[1].0 > 2000);
    // The misses (149 of 3992, on 7 pieces) differ only in the turn: the
    // z of torque and angular impulse the recorder did not keep.
    assert!(n[0].1 * 100 >= n[0].0 * 98 && n[1].1 * 100 >= n[1].0 * 95);
}

/// av2h: every `Integrate` the game ran, forces and impulses included, from
/// the recorded entry state, gravity and damping.
#[test]
fn oracle_every_step_matches_the_game() {
    let Ok(text) = std::fs::read_to_string(REC_H) else { return };
    let mut bodies: HashMap<String, serde_json::Value> = HashMap::new();
    let (mut n, mut exact, mut lin_miss) = ([0usize; 2], [0usize; 2], 0);
    let mut missed = std::collections::HashSet::new();
    for l in text.lines() {
        let o: serde_json::Value = serde_json::from_str(l).unwrap();
        match o["ev"].as_str() {
            Some("body") => {
                bodies.insert(o["body"].as_str().unwrap().to_string(), o);
            }
            Some("int") => {
                let Some(bd) = bodies.get(o["body"].as_str().unwrap()) else { continue };
                let (s0, g) = (&o["s0"], &o["g"]);
                let contact = o["fl"][1].as_u64() == Some(1);
                let mut b = Body {
                    mass: f(&bd["mass"]),
                    inertia: fa(&bd["inertia"], 0),
                    com: fa(&bd["com"], 0),
                    gravity: fa(g, 0),
                    lin_damp: f(&g[4]),
                    ang_damp: f(&g[5]),
                    pos: fa(s0, 0),
                    quat: fa(s0, 4),
                    vel: fa(s0, 8),
                    ang: fa(s0, 12),
                    acc: fa(s0, 16),
                    dang: fa(s0, 20),
                    force: fa(&o["f"], 0),
                    torque: fa(&o["f"], 4),
                    imp_lin: fa(&o["imp"], 0),
                    imp_ang: fa(&o["imp"], 4),
                    rest_t: f(&o["sl0"]),
                    dirty: o["fl"][0].as_u64() == Some(1),
                    contact,
                    ..Default::default()
                };
                b.derive();
                b.integrate(f(&o["dt"]));
                let want: Vec<f32> = [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 16, 17, 18, 20, 21, 22].iter().map(|&i| f(&o["s1"][i])).collect();
                let k = contact as usize;
                n[k] += 1;
                let got = state(&b);
                if got == want {
                    exact[k] += 1;
                } else {
                    // Position, velocity and acceleration (words 0-2, 7-9, 13-15).
                    let lin = |v: &[f32]| [0, 1, 2, 7, 8, 9, 13, 14, 15].map(|i| v[i]);
                    if lin(&got) != lin(&want) {
                        lin_miss += 1;
                    }
                    missed.insert(o["body"].as_str().unwrap().to_string());
                    if n[k] - exact[k] <= 3 {
                        eprintln!("t {} body {} contact {contact}: port {:?} game {:?}", o["t"], o["body"], got, want);
                    }
                }
            }
            _ => {}
        }
    }
    println!("rk4 {}/{} euler {}/{} (bodies missed {}, linear misses {lin_miss})", exact[0], n[0], exact[1], n[1], missed.len());
    assert!(n[0] > 0 && n[1] > 0);
    assert_eq!(exact[0], n[0], "every RK4 step");
    // Every Euler miss (194 of 3569, on 12 peasant_house1 pieces) is in the
    // turn alone and runs from some step to the body's last, starting with
    // the piece extender's rest (0x540f60). [I] An input the recorder logs
    // once per body changed under it: eSimulatorRigidBody::OnNotify
    // (0x10075610) reruns UpdateBody (0x100751b0: com, inertia from the
    // volumes in the current pose) on notify 0 and 0x12 (NC_MassChanged),
    // and record_rigid.js logs `body` only on the first SimulateBody.
    assert_eq!(lin_miss, 0, "linear state");
    assert!(missed.len() <= 12 && (n[1] - exact[1]) * 100 <= n[1] * 6);
}
