//! Differential check of the path network build against the original game
//! (scene.dll `Build` 0x100faee0, recorded on single_01 with
//! tools/oracle/record_pnet.js). The fixture `oracle_pnet.json.gz` holds one
//! network's input (obstacles, block edges, randomizer state) and output
//! (BSP trees, nodes, portals); `M2_PNET_RECORDING` may point at a whole
//! recording (all networks) instead.

use flate2::read::GzDecoder;
use m2_sim::loco::V2;
use m2_sim::num::Lcg;
use m2_sim::pnet::{Block, Network, Obstacle, Seg};
use serde_json::Value;
use std::io::Read;

fn f(v: &Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}
fn u(v: &Value) -> u32 {
    v.as_u64().unwrap() as u32
}
fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

fn network(inp: &Value) -> (Network, Lcg) {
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

fn check(inp: &Value, out: &Value) -> (usize, usize, usize) {
    let (mut net, mut rng) = network(inp);
    net.build(&mut rng);
    for (bi, (b, want)) in net.blocks.iter().zip(arr(&out["blocks"])).enumerate() {
        let tree: Vec<[u32; 6]> = b.tree.iter().map(|t| [t.a.to_bits(), t.b.to_bits(), t.c.to_bits(), t.neg, t.pos, t.parent]).collect();
        let wt: Vec<[u32; 6]> = arr(&want["tree"]).iter().map(|t| [u(&t[0]), u(&t[1]), u(&t[2]), u(&t[3]), u(&t[4]), u(&t[5])]).collect();
        assert_eq!(tree, wt, "block {bi} tree");
        let wn: Vec<u32> = arr(&want["nodes"]).iter().map(u).collect();
        assert_eq!(b.nodes, wn, "block {bi} nodes");
    }
    let wn = arr(&out["nodes"]);
    assert_eq!(net.nodes.len(), wn.len(), "node count");
    let wp = arr(&out["portals"]);
    assert_eq!(net.portals.len(), wp.len(), "portal count");
    for (i, (p, w)) in net.portals.iter().zip(wp).enumerate() {
        assert_eq!((p.a, p.b), (u(&w["a"]), u(&w["b"])), "portal {i} nodes");
        let seg = [p.seg.p.x.to_bits(), p.seg.p.y.to_bits(), p.seg.d.x.to_bits(), p.seg.d.y.to_bits()];
        let ws: Vec<u32> = arr(&w["seg"]).iter().map(u).collect();
        assert_eq!(seg.to_vec(), ws, "portal {i} segment");
    }
    for (i, (n, w)) in net.nodes.iter().zip(wn).enumerate() {
        let wp: Vec<u32> = arr(&w["p"]).iter().map(u).collect();
        assert_eq!(n.portals, wp, "node {i} portals");
        assert_eq!((n.center.x.to_bits(), n.center.y.to_bits()), (u(&w["c"][0]), u(&w["c"][1])), "node {i} centre");
        let wf: Vec<u32> = arr(&w["f"]).iter().map(u).collect();
        assert_eq!(n.factors.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), wf, "node {i} factors");
        assert_eq!(n.flags & 0x7fff_ffff, u(&w["flags"]) & 0x7fff_ffff, "node {i} flags");
        assert_eq!((n.block.0 as i64, n.block.1 as i64), (w["b"][0].as_i64().unwrap(), w["b"][1].as_i64().unwrap()), "node {i} block");
    }
    for (i, (p, w)) in net.portals.iter().zip(wp).enumerate() {
        let wc: Vec<u32> = arr(&w["costs"]).iter().map(u).collect();
        assert_eq!(p.costs.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), wc, "portal {i} costs");
    }
    (net.blocks.len(), net.nodes.len(), net.portals.len())
}

#[test]
fn network_build_matches_recorded_game() {
    let text = match std::env::var("M2_PNET_RECORDING") {
        Ok(p) => std::fs::read_to_string(p).unwrap(),
        Err(_) => {
            let mut s = String::new();
            GzDecoder::new(&include_bytes!("oracle_pnet.json.gz")[..]).read_to_string(&mut s).unwrap();
            s
        }
    };
    let lines: Vec<Value> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect();
    let mut n = 0;
    for pair in lines.chunks(2) {
        assert_eq!(pair[0]["kind"], "in");
        assert_eq!(pair[1]["kind"], "out");
        let (b, nodes, portals) = check(&pair[0], &pair[1]);
        eprintln!("network {n}: {b} blocks, {nodes} nodes, {portals} portals match");
        n += 1;
    }
    assert!(n > 0);
}
