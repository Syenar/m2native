//! Differential check of network path queries against the original game
//! (scene.dll `ePoint::GetPath` 0x101007a0, recorded on single_01 with
//! tools/oracle/record_path.js together with record_pnet.js). The fixture
//! `oracle_path.json.gz` holds the network builds the queries ran on and the
//! queries; `M2_PATH_RECORDING` (path queries) with `M2_PNET_RECORDING`
//! (the same run's networks) checks a whole recording instead.

mod common;

use common::{arr, check_state, edges, f, network, obstacles, u};
use flate2::read::GzDecoder;
use m2_sim::loco::V2;
use m2_sim::pnet::Network;
use m2_sim::pquery::Query;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;

fn v2(v: &Value) -> V2 {
    V2::new(f(&v[0]), f(&v[1]))
}
fn bits(p: V2) -> [u32; 2] {
    [p.x.to_bits(), p.y.to_bits()]
}

fn lines(text: &str) -> Vec<Value> {
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect()
}

#[test]
fn path_queries_match_recorded_game() {
    let (nets, queries) = match (std::env::var("M2_PNET_RECORDING"), std::env::var("M2_PATH_RECORDING")) {
        (Ok(n), Ok(p)) => (lines(&std::fs::read_to_string(n).unwrap()), lines(&std::fs::read_to_string(p).unwrap())),
        _ => {
            let mut s = String::new();
            GzDecoder::new(&include_bytes!("oracle_path.json.gz")[..]).read_to_string(&mut s).unwrap();
            let all = lines(&s);
            let (n, q): (Vec<Value>, Vec<Value>) = all.into_iter().partition(|v| v["kind"] == "in");
            (n, q)
        }
    };
    let used: std::collections::HashSet<&str> = queries.iter().map(|q| q["net"].as_str().unwrap()).collect();
    let mut built: HashMap<String, Network> = HashMap::new();
    for v in &nets {
        if v["kind"] == "in" && used.contains(v["net"].as_str().unwrap()) {
            let (mut net, mut rng) = network(v);
            net.build(&mut rng);
            built.insert(v["net"].as_str().unwrap().to_string(), net);
        }
    }
    let (mut checked, mut skipped, mut with_gates, mut rebuilt, mut disabled) = (0, 0, 0, 0, 0);
    let mut stale: std::collections::HashSet<String> = Default::default();
    for (i, q) in queries.iter().enumerate() {
        let key = q["net"].as_str().unwrap().to_string();
        match q["kind"].as_str() {
            Some("rebuild") => {
                let net = built.get_mut(&key).unwrap();
                net.obstacles = obstacles(&q["obstacles"]);
                for (k, b) in q["blocks"].as_object().unwrap() {
                    let bi: usize = k.parse().unwrap();
                    net.blocks[bi].obstacles = arr(&b["obs"]).iter().map(|x| x.as_u64().unwrap() as usize).collect();
                    net.blocks[bi].edges = edges(&b["edges"]);
                }
                let mut rng = m2_sim::num::Lcg { state: u(&q["rng"][0]), counter: u(&q["rng"][1]) };
                let r = arr(&q["rect"]);
                let at = |k: usize| r[k].as_i64().unwrap();
                net.rebuild((at(0), at(1)), (at(2), at(3)), &mut rng);
                continue;
            }
            Some("disable") => {
                let oi = q["obstacle"].as_i64().unwrap();
                if oi >= 0 {
                    built.get_mut(&key).unwrap().set_disabled(oi as usize, u(&q["on"]) != 0);
                }
                continue;
            }
            Some("disabled") => {
                check_state(&built[&key], q, &format!("line {i} obstacle disable"));
                disabled += 1;
                continue;
            }
            Some("rebuilt") => {
                check_state(&built[&key], q, &format!("line {i} rebuild"));
                rebuilt += 1;
                continue;
            }
            _ => {}
        }
        // Terrain changes (0x100fa1c0) only edit obstacles and block edge
        // lists and queue block rebuilds, which are recorded and replayed
        // above, as are obstacle disables. Older recordings without those
        // lines can't be followed past an edit.
        let replayed = q.get("terrain").is_some();
        if !replayed && (u(&q["rebuilds"]) != 0 || u(&q["disables"]) != 0) {
            stale.insert(key.clone());
        }
        if stale.contains(&key) {
            skipped += 1;
            continue;
        }
        let net = &built[&key];
        let r = &q["rect"];
        let query = Query {
            from: v2(&q["from"]),
            to: v2(&q["to"]),
            rect: [f(&r[0]), f(&r[1]), f(&r[2]), f(&r[3])],
            slot: q["slot"].as_i64().unwrap() as usize,
            radius: f(&q["radius"]),
            partial: u(&q["partial"]) != 0,
            smooth: u(&q["smooth"]) != 0 && u(&q["taskFlag"]) != 0,
            max_cost: f(&q["maxCost"]),
        };
        let got = net.get_path(&query);
        assert_eq!(bits(got.from), [u(&q["fromC"][0]), u(&q["fromC"][1])], "query {i} clipped start");
        assert_eq!(bits(got.to), [u(&q["toC"][0]), u(&q["toC"][1])], "query {i} clipped goal");
        let found = q["found"].as_i64().unwrap();
        assert_eq!(got.found.map_or(-1, |n| n as i64), found, "query {i} found node");
        if found >= 0 {
            assert_eq!(got.best.to_bits(), u(&q["best"]), "query {i} best distance");
        }
        let want: Option<Vec<[u32; 7]>> = if u(&q["built"]) != 0 {
            Some(arr(&q["gates"]).iter().map(|g| { let a = arr(g); [a[0].as_i64().unwrap() as u32, u(&a[1]), u(&a[2]), u(&a[3]), u(&a[4]), u(&a[5]), u(&a[6])] }).collect())
        } else {
            None
        };
        let have = got.gates.as_ref().map(|gs| gs.iter().map(|g| [g.node, g.p.x.to_bits(), g.p.y.to_bits(), g.d.x.to_bits(), g.d.y.to_bits(), g.t.to_bits(), g.cost.to_bits()]).collect::<Vec<_>>());
        assert_eq!(have, want, "query {i} gates");
        if want.is_some() {
            with_gates += 1;
        }
        checked += 1;
    }
    eprintln!("{rebuilt} block rebuilds, {disabled} obstacle disables and {checked} queries match ({with_gates} with paths); {skipped} after unmodelled network edits skipped");
    assert!(checked > 0);
}
