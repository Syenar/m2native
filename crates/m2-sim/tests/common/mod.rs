//! Shared loaders for the oracle tests.
#![allow(dead_code)]

use m2_sim::loco::V2;
use m2_sim::num::Lcg;
use m2_sim::pnet::{Block, Network, Obstacle, Seg};
use serde_json::Value;

pub fn f(v: &Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}
pub fn u(v: &Value) -> u32 {
    v.as_u64().unwrap() as u32
}
pub fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

pub fn network(inp: &Value) -> (Network, Lcg) {
    let slots = inp["slots"].as_u64().unwrap() as usize;
    let obstacles = arr(&inp["obstacles"])
        .iter()
        .map(|o| {
            let vs = arr(&o["verts"]);
            Obstacle {
                costs: arr(&o["costs"]).iter().map(f).collect(),
                verts: vs.chunks(2).map(|c| V2::new(f(&c[0]), f(&c[1]))).collect(),
                bbox: [f(&o["bbox"][0]), f(&o["bbox"][1]), f(&o["bbox"][2]), f(&o["bbox"][3])],
                flags: o["flags"].as_u64().unwrap() as u8,
            }
        })
        .collect();
    let blocks = arr(&inp["blocks"])
        .iter()
        .map(|b| Block {
            obstacles: arr(&b["obs"]).iter().map(|x| x.as_u64().unwrap() as usize).collect(),
            edges: arr(&b["edges"]).iter().map(|e| Seg::new(V2::new(f(&e[0]), f(&e[1])), V2::new(f(&e[2]), f(&e[3])), u(&e[4]) as i32)).collect(),
            ..Default::default()
        })
        .collect();
    let net = Network {
        size: f(&inp["S"]),
        origin: V2::new(f(&inp["origin"][0]), f(&inp["origin"][1])),
        nx: inp["nx"].as_u64().unwrap() as usize,
        ny: inp["ny"].as_u64().unwrap() as usize,
        slots,
        obstacles,
        blocks,
        nodes: Vec::new(),
        portals: Vec::new(),
    };
    let rng = Lcg { state: u(&inp["rng"][0]), counter: u(&inp["rng"][1]) };
    (net, rng)
}

