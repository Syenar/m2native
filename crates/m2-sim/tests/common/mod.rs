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

pub fn obstacles(v: &Value) -> Vec<Obstacle> {
    arr(v)
        .iter()
        .map(|o| {
            let vs = arr(&o["verts"]);
            Obstacle {
                costs: arr(&o["costs"]).iter().map(f).collect(),
                verts: vs.chunks(2).map(|c| V2::new(f(&c[0]), f(&c[1]))).collect(),
                bbox: [f(&o["bbox"][0]), f(&o["bbox"][1]), f(&o["bbox"][2]), f(&o["bbox"][3])],
                blocks: o.get("blocks").map_or([0; 4], |b| {
                    let (a, c) = (u(&b[0]), u(&b[1]));
                    [a as u16, (a >> 16) as u16, c as u16, (c >> 16) as u16]
                }),
                flags: o["flags"].as_u64().unwrap() as u8,
            }
        })
        .collect()
}

pub fn edges(v: &Value) -> Vec<Seg> {
    arr(v).iter().map(|e| Seg::new(V2::new(f(&e[0]), f(&e[1])), V2::new(f(&e[2]), f(&e[3])), u(&e[4]) as i32)).collect()
}

/// Panics unless `net` equals a recorded network state (record_pnet "out"
/// or record_path "rebuilt"); free lists are checked when recorded.
pub fn check_state(net: &Network, out: &Value, what: &str) {
    for (bi, (b, want)) in net.blocks.iter().zip(arr(&out["blocks"])).enumerate() {
        let tree: Vec<[u32; 6]> = b.tree.iter().map(|t| [t.a.to_bits(), t.b.to_bits(), t.c.to_bits(), t.neg, t.pos, t.parent]).collect();
        let wt: Vec<[u32; 6]> = arr(&want["tree"]).iter().map(|t| [u(&t[0]), u(&t[1]), u(&t[2]), u(&t[3]), u(&t[4]), u(&t[5])]).collect();
        assert_eq!(tree, wt, "{what}: block {bi} tree");
        let wn: Vec<u32> = arr(&want["nodes"]).iter().map(u).collect();
        assert_eq!(b.nodes, wn, "{what}: block {bi} nodes");
    }
    let wn = arr(&out["nodes"]);
    assert_eq!(net.nodes.len(), wn.len(), "{what}: node count");
    let wp = arr(&out["portals"]);
    assert_eq!(net.portals.len(), wp.len(), "{what}: portal count");
    if let Some(free) = out.get("nodeFree") {
        assert_eq!(net.node_free, arr(free).iter().map(u).collect::<Vec<_>>(), "{what}: free nodes");
        assert_eq!(net.portal_free, arr(&out["portalFree"]).iter().map(u).collect::<Vec<_>>(), "{what}: free portals");
    }
    for (i, (p, w)) in net.portals.iter().zip(wp).enumerate() {
        assert_eq!((p.a, p.b), (u(&w["a"]), u(&w["b"])), "{what}: portal {i} nodes");
        let seg = [p.seg.p.x.to_bits(), p.seg.p.y.to_bits(), p.seg.d.x.to_bits(), p.seg.d.y.to_bits()];
        let ws: Vec<u32> = arr(&w["seg"]).iter().map(u).collect();
        assert_eq!(seg.to_vec(), ws, "{what}: portal {i} segment");
    }
    for (i, (n, w)) in net.nodes.iter().zip(wn).enumerate() {
        let wp: Vec<u32> = arr(&w["p"]).iter().map(u).collect();
        assert_eq!(n.portals, wp, "{what}: node {i} portals");
        assert_eq!((n.center.x.to_bits(), n.center.y.to_bits()), (u(&w["c"][0]), u(&w["c"][1])), "{what}: node {i} centre");
        let wf: Vec<u32> = arr(&w["f"]).iter().map(u).collect();
        assert_eq!(n.factors.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), wf, "{what}: node {i} factors");
        assert_eq!(n.flags & 0x7fff_ffff, u(&w["flags"]) & 0x7fff_ffff, "{what}: node {i} flags");
        assert_eq!((n.block.0 as i64, n.block.1 as i64), (w["b"][0].as_i64().unwrap(), w["b"][1].as_i64().unwrap()), "{what}: node {i} block");
    }
    for (i, (p, w)) in net.portals.iter().zip(wp).enumerate() {
        let wc: Vec<u32> = arr(&w["costs"]).iter().map(u).collect();
        assert_eq!(p.costs.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), wc, "{what}: portal {i} costs");
    }
}

pub fn network(inp: &Value) -> (Network, Lcg) {
    let slots = inp["slots"].as_u64().unwrap() as usize;
    let obstacles = obstacles(&inp["obstacles"]);
    let blocks = arr(&inp["blocks"])
        .iter()
        .map(|b| Block {
            obstacles: arr(&b["obs"]).iter().map(|x| x.as_u64().unwrap() as usize).collect(),
            edges: edges(&b["edges"]),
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
        margin: f(&inp["r"][0]),
        inflate: f(&inp["r"][1]),
        obstacle_free: Vec::new(),
        node_free: Vec::new(),
        portal_free: Vec::new(),
        pending: Vec::new(),
    };
    let rng = Lcg { state: u(&inp["rng"][0]), counter: u(&inp["rng"][1]) };
    (net, rng)
}

