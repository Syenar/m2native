//! Replays a tools/oracle/record_areas.js recording (scene.dll's per-area
//! passage cost 0x100ee9f0 and the sum over met areas 0x100eeb30) against
//! m2_game::passage::{area_cost, areas_cost}. Set M2_AREAS_RECORDING to the
//! jsonl file; without it the test does nothing.
//!
//! The recording holds the raw inputs (positions, players, flags, the
//! profile's cost for the class) and what the helper calls answered when
//! they ran (uplink, stationary, collider test, relation, class flags); the
//! test rebuilds an `AreaOwner` / `Walker` from them and checks the exit
//! area_cost takes, then the running sums.

mod common;

use common::{arr, ev, f, u, Tally};
use m2_game::passage::{area_cost, areas_cost, Area, AreaOwner, ObstacleCosts, Walker, BLOCKED};
use serde_json::Value;
use std::cell::Cell;
use std::collections::HashMap;

fn pos(v: &Value) -> [f32; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

struct Case {
    walker: Walker,
    owner: Option<AreaOwner>,
    obstacle: u8,
    costs: ObstacleCosts,
    flags: u16,
    rel: Option<i32>,
    /// The cost the exit returned: 0, BLOCKED or the profile cost.
    want: f32,
}

fn case(v: &Value, oob: f32) -> Case {
    let me = (u(&v["me"]) != 0).then(|| AreaOwner {
        id: 1,
        uplink: None,
        unit: false,
        stationary: false,
        pos: pos(&v["mp"]),
        player: u(&v["mpl"]) as u8,
        collider_id: None,
    });
    let coll = v.get("coll").is_some_and(|c| u(c) != 0);
    let owner = (u(&v["owner"]) != 0).then(|| AreaOwner {
        id: if u(&v["same"]) != 0 { 1 } else { 2 },
        uplink: v.get("up").is_some_and(|x| u(x) != 0).then_some(1),
        unit: v.get("unit").is_some_and(|x| u(x) != 0),
        stationary: v.get("stat").is_some_and(|x| u(x) != 0),
        pos: v.get("op").map_or([0.0; 3], pos),
        player: v.get("opl").map_or(0, |x| u(x) as u8),
        collider_id: coll.then(|| "c".to_string()),
    });
    let obstacle = u(&v["ob"]) as u8;
    let cost = v.get("cost").and_then(|c| c.as_u64()).map(|b| f32::from_bits(b as u32));
    let mut costs = ObstacleCosts { costs: Vec::new(), blockers: v.get("blk").map_or(0, |b| u(b) as u16) };
    if let Some(c) = cost {
        costs.costs = vec![BLOCKED; obstacle as usize + 1];
        costs.costs[obstacle as usize] = c;
    }
    let want = match u(&v["x"]) {
        0 => 0.0,
        1 => BLOCKED,
        _ => cost.unwrap_or(oob),
    };
    Case {
        walker: Walker {
            entity: me,
            collide_with: if coll { vec!["c".to_string()] } else { Vec::new() },
            use_blockers: u(&v["f9"]) & 1 != 0,
            ignore_mask: u(&v["ign"]) as u16,
        },
        owner,
        obstacle,
        costs,
        flags: v.get("fl").map_or(0, |x| u(x) as u16),
        rel: v.get("rel").map(|x| x.as_i64().unwrap() as i32),
        want,
    }
}

#[test]
fn areas_match_recording() {
    let Some(lines) = common::recording("M2_AREAS_RECORDING") else { return };
    let mut t = Tally::default();
    let mut cases: HashMap<u64, Case> = HashMap::new();
    let mut oob = BLOCKED;
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "consts" => {
                assert_eq!(f(&v["blocked"]), BLOCKED, "BLOCKED");
                assert_eq!(f(&v["half"]), 0.5, "the moving-unit radius");
                oob = f(&v["oob"]);
            }
            "area" => {
                let c = case(v, oob);
                // Helpers the asm did not call must not be needed by the
                // model either: a relation the recording lacks is a panic.
                let rel_used = Cell::new(false);
                let rel = |_: u8, _: u8| {
                    rel_used.set(true);
                    c.rel.unwrap_or_else(|| panic!("line {line}: area_cost asked for a relation the game did not compute"))
                };
                let flags = |id: u8| {
                    assert_eq!(id, c.obstacle);
                    c.flags
                };
                let area = Area { owner: c.owner.as_ref(), obstacle: c.obstacle };
                let got = area_cost(&c.walker, &area, &c.costs, &flags, &rel);
                assert_eq!(got.to_bits(), c.want.to_bits(), "line {line}: area_cost exit {} ({v})", u(&v["x"]));
                assert_eq!(rel_used.get(), c.rel.is_some(), "line {line}: relation use");
                t.add(match (c.walker.entity.is_some(), u(&v["x"])) {
                    (false, 0) => "area: no walker, zero",
                    (false, 1) => "area: no walker, blocked",
                    (false, _) => "area: no walker, profile cost",
                    (true, 0) => "area: walker, zero",
                    (true, 1) => "area: walker, blocked",
                    (true, _) => "area: walker, profile cost",
                });
                cases.insert(v["k"].as_u64().unwrap(), c);
            }
            "sum" => {
                let ks: Vec<u64> = arr(&v["ks"]).iter().map(|k| k.as_u64().unwrap()).collect();
                assert!(ks.len() <= u(&v["n"]) as usize, "line {line}: more areas than the list holds");
                if ks.len() < u(&v["n"]) as usize && u(&v["blocked"]) == 0 {
                    panic!("line {line}: the sum stopped early without a blockage");
                }
                // Rebuild the met list in the game's order: the sum walks
                // it last to first, so the recorded calls are reversed.
                let Some(cs) = ks.iter().rev().map(|k| cases.get(k)).collect::<Option<Vec<&Case>>>() else {
                    t.add("sum (area records missing)");
                    continue;
                };
                // All areas of one sum share the walker; area_cost reads
                // the per-area helpers, so each area keeps its own closures.
                let accs: Vec<u32> = arr(&v["acc"]).iter().map(u).collect();
                let mut acc = 0.0f32;
                let mut got_accs = Vec::new();
                let mut blocked = false;
                for c in cs.iter().rev() {
                    let area = Area { owner: c.owner.as_ref(), obstacle: c.obstacle };
                    let rel = |_: u8, _: u8| c.rel.unwrap_or(2);
                    let flags = |_: u8| c.flags;
                    let a = area_cost(&c.walker, &area, &c.costs, &flags, &rel);
                    let sum = a as f64 + acc as f64;
                    acc = sum as f32;
                    got_accs.push(acc.to_bits());
                    if sum >= BLOCKED as f64 {
                        blocked = true;
                        break;
                    }
                }
                assert_eq!(got_accs, accs, "line {line}: running sums");
                assert_eq!(blocked, u(&v["blocked"]) != 0, "line {line}: blockage");
                // And areas_cost itself when the walker and closures agree
                // across the areas (one profile per sum).
                if cs.iter().all(|c| c.rel.is_none() && c.flags == cs[0].flags && c.costs == cs[0].costs && c.walker == cs[0].walker) && !cs.is_empty() {
                    let areas: Vec<Area> = cs.iter().map(|c| Area { owner: c.owner.as_ref(), obstacle: c.obstacle }).collect();
                    let (total, hit) = areas_cost(&cs[0].walker, &areas, &cs[0].costs, &|_| cs[0].flags, &|_, _| 2);
                    assert_eq!(hit.is_some(), blocked, "line {line}: areas_cost blockage");
                    if blocked {
                        assert_eq!(total, BLOCKED as f64, "line {line}: areas_cost blocked total");
                    } else {
                        assert_eq!((total as f32).to_bits(), *accs.last().unwrap(), "line {line}: areas_cost total");
                    }
                    t.add("areas_cost");
                }
                t.add(if ks.is_empty() { "sum (no areas)" } else { "sum" });
            }
            other => panic!("line {line}: unknown event {other:?}"),
        }
    }
    t.print("areas");
    assert!(t.0.values().sum::<usize>() > 0, "the recording holds no passage costs");
}
