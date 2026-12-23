//! Differential check of obstacle insertion (scene.dll 0x100f96f0 and the
//! inflation 0x100f7170) against inserts recorded at map load with
//! tools/oracle/record_obstacles.js. `M2_OBSTACLE_RECORDING` (the inserts)
//! with `M2_PNET_RECORDING` (the same run's network builds) replays every
//! insert into an empty network, compares each inserted obstacle and its
//! block edges, then the whole registered state against the build's input.

mod common;

use common::{arr, f, u};
use m2_sim::loco::V2;
use m2_sim::pnet::{Block, Network, Shape};
use serde_json::Value;
use std::collections::HashMap;

fn lines(path: &str) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap().lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn empty(q: &Value) -> Network {
    let (nx, ny) = (u(&q["nx"]) as usize, u(&q["ny"]) as usize);
    Network {
        size: f(&q["S"]),
        origin: V2::new(f(&q["origin"][0]), f(&q["origin"][1])),
        nx,
        ny,
        slots: u(&q["slots"]) as usize,
        obstacles: Vec::new(),
        blocks: vec![Block::default(); nx * ny],
        nodes: Vec::new(),
        portals: Vec::new(),
        margin: f(&q["r"][0]),
        inflate: f(&q["r"][1]),
        obstacle_free: Vec::new(),
        node_free: Vec::new(),
        portal_free: Vec::new(),
        pending: Vec::new(),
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
        let verts = p.chunks(15).map(|v| (V2::new(f(&v[0]), f(&v[1])), V2::new(f(&v[12]), f(&v[13])))).collect();
        Some(Shape::Polygon { radius: f(&raw[0]), verts })
    } else {
        None
    }
}

#[test]
fn obstacle_inserts_match_recorded_game() {
    let (Ok(op), Ok(np)) = (std::env::var("M2_OBSTACLE_RECORDING"), std::env::var("M2_PNET_RECORDING")) else {
        eprintln!("set M2_OBSTACLE_RECORDING and M2_PNET_RECORDING to check a recording");
        return;
    };
    let inserts = lines(&op);
    let mut nets: HashMap<String, Network> = HashMap::new();
    let mut broken: std::collections::HashSet<String> = Default::default();
    let (mut checked, mut skipped) = (0, 0);
    for (i, q) in inserts.iter().enumerate() {
        let key = q["net"].as_str().unwrap().to_string();
        let net = nets.entry(key.clone()).or_insert_with(|| empty(q));
        let Some(sh) = shape(q) else {
            skipped += 1;
            broken.insert(key);
            continue;
        };
        let mut costs = [0.0f32; 8];
        for (k, c) in arr(&q["costs"]).iter().enumerate() {
            costs[k] = f(c);
        }
        let idx = net.insert_shape(&sh, &costs, u(&q["clone"]) & 1 != 0);
        let want = q["index"].as_i64().unwrap();
        if !broken.contains(&key) {
            assert_eq!(idx.map_or(-1, |x| x as i64), want, "insert {i} index");
        }
        let Some(idx) = idx else { continue };
        let o = &net.obstacles[idx];
        let w = &q["obstacle"];
        let verts: Vec<u32> = o.verts.iter().flat_map(|v| [v.x.to_bits(), v.y.to_bits()]).collect();
        assert_eq!(verts, arr(&w["verts"]).iter().map(u).collect::<Vec<_>>(), "insert {i} ({}) verts", q["shape"]["type"]);
        assert_eq!(o.bbox.map(f32::to_bits).to_vec(), arr(&w["bbox"]).iter().map(u).collect::<Vec<_>>(), "insert {i} bbox");
        let (b0, b1) = (u(&w["blocks"][0]), u(&w["blocks"][1]));
        assert_eq!(o.blocks, [b0 as u16, (b0 >> 16) as u16, b1 as u16, (b1 >> 16) as u16], "insert {i} block range");
        assert_eq!(o.flags & 0x0d, u(&w["flags"]) as u8 & 0x0d, "insert {i} flags");
        let mut edges: HashMap<String, Vec<[u32; 5]>> = HashMap::new();
        for (bi, b) in net.blocks.iter().enumerate() {
            let mine: Vec<[u32; 5]> = b.edges.iter().filter(|e| e.owner == idx as i32).map(|e| [e.p.x.to_bits(), e.p.y.to_bits(), e.d.x.to_bits(), e.d.y.to_bits(), e.owner as u32]).collect();
            if !mine.is_empty() {
                edges.insert(bi.to_string(), mine);
            }
        }
        let want_edges: HashMap<String, Vec<[u32; 5]>> = q["edges"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), arr(v).iter().map(|e| { let e = arr(e); [u(&e[0]), u(&e[1]), u(&e[2]), u(&e[3]), u(&e[4])] }).collect())).collect();
        if !broken.contains(&key) {
            assert_eq!(edges, want_edges, "insert {i} edges");
        }
        checked += 1;
    }
    let mut whole = 0;
    for v in lines(&np) {
        if v["kind"] != "in" || broken.contains(v["net"].as_str().unwrap()) {
            continue;
        }
        let Some(net) = nets.get(v["net"].as_str().unwrap()) else { continue };
        let (want, _) = common::network(&v);
        assert_eq!(net.obstacles.len(), want.obstacles.len(), "obstacle count");
        for (k, (a, b)) in net.obstacles.iter().zip(&want.obstacles).enumerate() {
            assert_eq!((a.verts.clone(), a.bbox, a.blocks, a.flags & 0x0d), (b.verts.clone(), b.bbox, b.blocks, b.flags & 0x0d), "obstacle {k}");
        }
        for (k, (a, b)) in net.blocks.iter().zip(&want.blocks).enumerate() {
            assert_eq!(a.obstacles, b.obstacles, "block {k} obstacles");
            assert_eq!(a.edges, b.edges, "block {k} edges");
        }
        whole += 1;
    }
    eprintln!("{checked} inserts match ({skipped} without shape data skipped); {whole} whole networks match");
}
