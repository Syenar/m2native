//! Differential check of path network edits during play against the
//! original game: obstacle inserts of new buildings (`xNetwork::InsertObstacle`
//! 0x100fab60 -> 0x100f9fa0 / 0x100f96f0), removals (0x100f7c80, from
//! `xNetwork::RemoveObstacle` 0x100f7f80), the rebuild queue applied at the
//! next query (0x100faa90 with the containment merge 0x100f6860) and the
//! block rebuilds (0x100f9210). Recorded with tools/oracle/record_netedit.js;
//! `M2_NETEDIT_RECORDING` names the file (several joined by `;`).
//!
//! Each network starts from its recorded snapshot; every later edit is run
//! by `m2_sim::pnet` and compared with what the game did: removed records,
//! free lists, block lists and edges, the queued rectangles, and the whole
//! network after each rebuild (for the first rebuilds the recorder dumps).

mod common;

use common::{arr, check_state, edges, f, obstacles, u};
use m2_sim::loco::V2;
use m2_sim::num::Lcg;
use m2_sim::pnet::{Block, Network, Node, Portal, Seg, Shape, TreeNode};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn ulist(v: &Value) -> Vec<u32> {
    arr(v).iter().map(u).collect()
}
fn rects(v: &Value) -> Vec<[i64; 4]> {
    arr(v).iter().map(|r| { let r = arr(r); [r[0].as_i64().unwrap(), r[1].as_i64().unwrap(), r[2].as_i64().unwrap(), r[3].as_i64().unwrap()] }).collect()
}
fn rng(v: &Value) -> Lcg {
    Lcg { state: u(&v[0]), counter: u(&v[1]) }
}

/// A network from a record_netedit "snap".
fn snapshot(s: &Value) -> Network {
    let slots = s["slots"].as_u64().unwrap() as usize;
    let blocks = arr(&s["blocks"])
        .iter()
        .map(|b| Block {
            obstacles: arr(&b["obs"]).iter().map(|x| x.as_u64().unwrap() as usize).collect(),
            edges: edges(&b["edges"]),
            tree: arr(&b["tree"]).iter().map(|t| TreeNode { a: f(&t[0]), b: f(&t[1]), c: f(&t[2]), neg: u(&t[3]), pos: u(&t[4]), parent: u(&t[5]) }).collect(),
            nodes: ulist(&b["nodes"]),
        })
        .collect();
    let nodes = arr(&s["nodes"])
        .iter()
        .map(|n| Node {
            flags: u(&n["flags"]),
            center: V2::new(f(&n["c"][0]), f(&n["c"][1])),
            factors: arr(&n["f"]).iter().map(f).collect(),
            block: (n["b"][0].as_i64().unwrap() as i16, n["b"][1].as_i64().unwrap() as i16),
            portals: ulist(&n["p"]),
        })
        .collect();
    let portals = arr(&s["portals"])
        .iter()
        .map(|p| Portal {
            a: u(&p["a"]),
            b: u(&p["b"]),
            costs: arr(&p["costs"]).iter().map(f).collect(),
            seg: Seg::new(V2::new(f(&p["seg"][0]), f(&p["seg"][1])), V2::new(f(&p["seg"][2]), f(&p["seg"][3])), 0),
        })
        .collect();
    Network {
        size: f(&s["S"]),
        origin: V2::new(f(&s["origin"][0]), f(&s["origin"][1])),
        nx: s["nx"].as_u64().unwrap() as usize,
        ny: s["ny"].as_u64().unwrap() as usize,
        slots,
        obstacles: obstacles(&s["obstacles"]),
        blocks,
        nodes,
        portals,
        margin: f(&s["r"][0]),
        inflate: f(&s["r"][1]),
        obstacle_free: ulist(&s["obstacleFree"]),
        node_free: ulist(&s["nodeFree"]),
        portal_free: ulist(&s["portalFree"]),
        pending: rects(&s["pending"]),
    }
}

fn shape(q: &Value) -> Option<Shape> {
    let s = &q["shape"];
    let raw = arr(&s["raw"]);
    let t = s["type"].as_str().unwrap();
    if t.contains("eBoxGeneric") {
        Some(Shape::Box { min: V2::new(f(&raw[0]), f(&raw[1])), max: V2::new(f(&raw[2]), f(&raw[3])) })
    } else if t.contains("ePolygon2") {
        let p = arr(&s["poly"]);
        if p.is_empty() {
            return None;
        }
        Some(Shape::Polygon { radius: f(&raw[0]), verts: p.chunks(15).map(|v| (V2::new(f(&v[0]), f(&v[1])), V2::new(f(&v[12]), f(&v[13])))).collect() })
    } else if t.contains("eObb2") {
        Some(Shape::Obb { center: V2::new(f(&raw[0]), f(&raw[1])), axis: V2::new(f(&raw[2]), f(&raw[3])), extent: V2::new(f(&raw[4]), f(&raw[5])) })
    } else {
        None
    }
}

/// Where a network is in a queue apply (0x100faa90).
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// Applying the queue; `terrain`: 0x100fa1c0 ran first and queued
    /// rectangles of its own (terrain regions are not modelled, so its
    /// rebuild order is taken from the recording); `rebuilt`: a rebuild
    /// has run.
    Applying { terrain: bool, rebuilt: bool },
}

#[test]
fn network_edits_match_recorded_game() {
    let Ok(path) = std::env::var("M2_NETEDIT_RECORDING") else {
        eprintln!("set M2_NETEDIT_RECORDING to check a recording");
        return;
    };
    use std::io::BufRead;
    let mut nets: HashMap<String, Network> = HashMap::new();
    let mut phase: HashMap<String, Phase> = HashMap::new();
    // Networks an unknown shape touched; they are no longer followed.
    let mut lost: HashSet<String> = HashSet::new();
    let (mut ins, mut rem, mut applied, mut rebuilt, mut short, mut dis, mut terrain, mut queued) = (0, 0, 0, 0, 0, 0, 0, 0);
    let mut probe = Value::Null;
    let mut unit_ranges = 0;
    let mut i = 0usize;
    for file in path.split(';') {
        for line in std::io::BufReader::new(std::fs::File::open(file).unwrap()).lines() {
            let line = line.unwrap();
            i += 1;
            if line.trim().is_empty() {
                continue;
            }
            let q: Value = serde_json::from_str(&line).unwrap();
            let kind = q["kind"].as_str().unwrap_or("");
            if kind == "probe" {
                probe = q["counts"].clone();
                continue;
            }
            let key = q["net"].as_str().unwrap().to_string();
            if kind == "snap" {
                nets.insert(key.clone(), snapshot(&q));
                phase.insert(key.clone(), Phase::Idle);
                continue;
            }
            if lost.contains(&key) {
                continue;
            }
            let Some(net) = nets.get_mut(&key) else { continue };
            let ph = phase.get_mut(&key).unwrap();
            // The end of an apply: 0x100faa90 empties the queue.
            if let Phase::Applying { terrain: t, rebuilt: true } = *ph {
                if kind != "rebuild" && kind != "rebuilt" {
                    if !t {
                        assert!(net.pending.is_empty(), "line {i}: queue left after apply: {:?}", net.pending);
                    }
                    net.pending.clear();
                    *ph = Phase::Idle;
                }
            }
            match kind {
                "insert" => {
                    let Some(sh) = shape(&q) else {
                        lost.insert(key);
                        continue;
                    };
                    assert_eq!(net.obstacle_free, ulist(&q["free"]), "line {i}: obstacle free list before insert");
                    let mut costs = [0.0f32; 8];
                    for (k, c) in arr(&q["costs"]).iter().enumerate() {
                        costs[k] = f(c);
                    }
                    // Entity zones come through 0x100fab60, which queues
                    // the block range; terrain regions (id -1, inserted by
                    // 0x100fa1c0 straight into 0x100f96f0) do not.
                    let entity = q["id"].as_i64().unwrap() >= 0;
                    let owned = u(&q["clone"]) & 1 != 0;
                    // An actor's polygon comes as an eBoundingTemplate whose
                    // cached box, not the polygon's own, sets the block
                    // range; that cache is not decoded [unconfirmed], so
                    // for actors the recorded range stands in when the
                    // polygon's own box gives another. Building zones must
                    // match.
                    let w = &q["obstacle"];
                    let (b0, b1) = (u(&w["blocks"][0]), u(&w["blocks"][1]));
                    let want = [b0 as u16, (b0 >> 16) as u16, b1 as u16, (b1 >> 16) as u16];
                    let unit = u(&q["unit"]) != 0;
                    let own = unit.then(|| {
                        let mut trial = net.clone();
                        trial.insert_shape(&sh, &costs, owned).map(|k| trial.obstacles[k].blocks)
                    });
                    let range = if own.flatten().is_some_and(|b| b != want) {
                        unit_ranges += 1;
                        Some(want)
                    } else {
                        None
                    };
                    let idx = net.insert_shape_in(&sh, &costs, owned, range);
                    if entity {
                        if let Some(k) = idx {
                            let [x0, y0, x1, y1] = net.obstacles[k].blocks;
                            net.pending.push([x0 as i64, y0 as i64, x1 as i64, y1 as i64]);
                        }
                    }
                    assert_eq!(idx.map_or(-1, |x| x as i64), q["index"].as_i64().unwrap(), "line {i}: insert index");
                    if let Some(idx) = idx {
                        let o = &net.obstacles[idx];
                        let w = &q["obstacle"];
                        let verts: Vec<u32> = o.verts.iter().flat_map(|v| [v.x.to_bits(), v.y.to_bits()]).collect();
                        assert_eq!(verts, ulist(&w["verts"]), "line {i}: insert verts");
                        assert_eq!(o.bbox.map(f32::to_bits).to_vec(), ulist(&w["bbox"]), "line {i}: insert bbox");
                        assert_eq!(o.flags, u(&w["flags"]) as u8, "line {i}: insert flags");
                        assert_eq!(o.blocks, want, "line {i}: insert block range ({})", q["shape"]);
                        // 0x100f9fa0 then sets the unit bit (+0x52 bit 1)
                        // for a unit's zone whose profile has a network
                        // slot (all recorded units do).
                        if unit {
                            net.obstacles[idx].flags |= 2;
                        }
                    }
                    ins += 1;
                }
                "remove" => {
                    let oi = q["index"].as_i64().unwrap();
                    if oi >= 0 {
                        net.remove_obstacle(oi as usize);
                    }
                }
                "removed" => {
                    let oi = q["index"].as_u64().unwrap() as usize;
                    let o = &net.obstacles[oi];
                    let w = &obstacles(&Value::Array(vec![q["obstacle"].clone()]))[0];
                    assert_eq!((&o.verts, &o.costs, o.blocks, o.flags), (&w.verts, &w.costs, w.blocks, w.flags), "line {i}: removed record");
                    assert_eq!(net.obstacle_free, ulist(&q["obstacleFree"]), "line {i}: obstacle free list");
                    if *ph == Phase::Idle {
                        assert_eq!(net.pending, rects(&q["pending"]), "line {i}: queued rebuilds");
                        queued += 1;
                    }
                    for (k, b) in q["blocks"].as_object().unwrap() {
                        let bi: usize = k.parse().unwrap();
                        let want: Vec<usize> = arr(&b["obs"]).iter().map(|x| x.as_u64().unwrap() as usize).collect();
                        assert_eq!(net.blocks[bi].obstacles, want, "line {i}: block {bi} obstacles after removal");
                        assert_eq!(net.blocks[bi].edges, edges(&b["edges"]), "line {i}: block {bi} edges after removal");
                    }
                    rem += 1;
                }
                "apply" => {
                    assert_eq!(net.pending, rects(&q["pending"]), "line {i}: queue at apply");
                    *ph = Phase::Applying { terrain: false, rebuilt: false };
                    applied += 1;
                }
                "terrain" => {
                    *ph = Phase::Applying { terrain: true, rebuilt: false };
                    terrain += 1;
                }
                "rebuild" => {
                    let r = arr(&q["rect"]);
                    let want = [r[0].as_i64().unwrap(), r[1].as_i64().unwrap(), r[2].as_i64().unwrap(), r[3].as_i64().unwrap()];
                    match *ph {
                        Phase::Applying { terrain: false, rebuilt } => {
                            if !rebuilt {
                                net.merge_pending();
                            }
                            assert_eq!(net.pending.first(), Some(&want), "line {i}: next queued rebuild ({:?})", net.pending);
                            net.pending.remove(0);
                        }
                        _ => {
                            if let Some(k) = net.pending.iter().position(|r| *r == want) {
                                net.pending.remove(k);
                            }
                        }
                    }
                    let t = matches!(*ph, Phase::Applying { terrain: true, .. });
                    *ph = Phase::Applying { terrain: t, rebuilt: true };
                    let mut g = rng(&q["rng"]);
                    net.rebuild((want[0], want[1]), (want[2], want[3]), &mut g);
                }
                "rebuilt" => {
                    if q.get("short").is_some() {
                        short += 1;
                    } else {
                        check_state(net, &q, &format!("line {i} rebuild"));
                        rebuilt += 1;
                    }
                }
                "disable" => {
                    let oi = q["obstacle"].as_i64().unwrap();
                    if oi >= 0 {
                        net.set_disabled(oi as usize, u(&q["on"]) != 0);
                    }
                }
                "disabled" => {
                    check_state(net, &q, &format!("line {i} disable"));
                    dis += 1;
                }
                _ => {}
            }
        }
    }
    eprintln!(
        "{ins} inserts, {rem} removals ({queued} with the queue checked), {applied} queue applies, {terrain} terrain changes, {rebuilt} rebuilds checked whole ({short} more followed), {dis} disables; {unit_ranges} unit block ranges taken from the record; {} networks left unfollowed",
        lost.len()
    );
    eprintln!("walker probes: {probe}");
}
