//! Differential check of the path network build against the original game
//! (scene.dll `Build` 0x100faee0, recorded on single_01 with
//! tools/oracle/record_pnet.js). The fixture `oracle_pnet.json.gz` holds one
//! network's input (obstacles, block edges, randomizer state) and output
//! (BSP trees, nodes, portals); `M2_PNET_RECORDING` may point at a whole
//! recording (all networks) instead.

use flate2::read::GzDecoder;
mod common;

use common::{check_state, network};
use serde_json::Value;
use std::io::Read;

fn check(inp: &Value, out: &Value) -> (usize, usize, usize) {
    let (mut net, mut rng) = network(inp);
    net.build(&mut rng);
    check_state(&net, out, "build");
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
