//! Replays a tools/oracle/record_abilities.js recording (guard tower
//! StationaryAttack gathers and targets, HealEntity / BuffEntity hand-overs,
//! UnitAction::Execute with the caster's mana, thefts) against the rules
//! the world uses (crates/m2/src/world/ability.rs, fight.rs). Set
//! M2_ABILITIES_RECORDING to the jsonl file (several joined by `;`); without
//! it the test does nothing.

mod common;

use common::{arr, ev, f, s, Tally};
use serde_json::Value;

/// `world::fight::mana_ok` and the Execute spend (0x4a3820 -> 0x4a4640 with
/// -cost, clamped to [0, max]).
fn spend(mana: f32, cost: f32) -> f32 {
    (mana - cost).max(0.0)
}

/// The Death extender's +0x18 byte, 1 while alive (`dead` in the first run).
fn alive(c: &Value) -> bool {
    c.get("alive").or_else(|| c.get("dead")).and_then(Value::as_u64) == Some(1)
}

#[test]
fn abilities_match_recording() {
    let Ok(var) = std::env::var("M2_ABILITIES_RECORDING") else { return };
    let mut t = Tally::default();
    for path in var.split(';').filter(|p| !p.is_empty()) {
        // Per tower task: the last gather and its time.
        let mut gathers: std::collections::HashMap<String, (i64, Vec<Value>)> = Default::default();
        let mut gap_hist: std::collections::BTreeMap<i64, usize> = Default::default();
        for v in common::read(path) {
            match ev(&v) {
                "enemies" => {
                    let task = s(&v["task"]).to_owned();
                    let now = v["t"].as_i64().unwrap();
                    let list = arr(&v["list"]).clone();
                    if let Some((prev, pl)) = gathers.get(&task) {
                        // An empty gather starts Waiting(0.8 s) (0x4e7be0);
                        // the next try comes on the first quant after it.
                        if pl.is_empty() {
                            let d = now - prev;
                            *gap_hist.entry(d / 10 * 10).or_default() += 1;
                            // The upper end depends on the quant length
                            // (the game speed): no bound.
                            assert!(d >= 800, "tower retry after {d} ms: {v}");
                            t.add("tower waits 0.8 s after an empty gather");
                        }
                    }
                    gathers.insert(task, (now, list));
                }
                "start" => {
                    let kind = s(&v["kind"]);
                    let mode = v["mode"].as_u64().unwrap();
                    match kind {
                        "tower" => {
                            assert_eq!(mode, 0, "{v}");
                            // No target manager: the first candidate that passes 0x51fd90.
                            let (_, list) = gathers.get(s(&v["task"])).expect("a gather before the start");
                            let first = list.iter().find(|c| alive(c) && c["hp"].as_u64().is_some_and(|h| f32::from_bits(h as u32) > 0.0));
                            assert_eq!(first.map(|c| s(&c["e"])), Some(s(&v["target"])), "tower target {v}");
                            t.add("tower takes the first living enemy of its list");
                        }
                        "heal" => {
                            assert_eq!(mode, 1, "{v}");
                            let pct = f(&v["thp"]) / f(&v["tmax"]) * 100.0;
                            assert!(pct <= 90.0, "heal target at {pct} %: {v}");
                            t.add("heal target at or below 90 %, mode 1");
                        }
                        "buff" => {
                            assert_eq!(mode, 2, "{v}");
                            t.add("buff mode 2");
                        }
                        _ => {}
                    }
                }
                "exec" => {
                    let cost = f(&v["mana_cost"]);
                    if cost > 1e-6 {
                        if let (Some(m0), Some(m1)) = (v["mana0"].as_u64(), v["mana1"].as_u64()) {
                            let (m0, m1) = (f32::from_bits(m0 as u32), f32::from_bits(m1 as u32));
                            assert_eq!(spend(m0, cost).to_bits(), m1.to_bits(), "mana {m0} - {cost} -> {m1}: {v}");
                            t.add("Execute spends the mana cost");
                        }
                    } else {
                        t.add("actions without a cost");
                    }
                }
                "steal" => {
                    let total: f32 = arr(&v["give"]).iter().map(f).sum();
                    assert!(arr(&v["give"]).len() <= 1, "one GiveMoney per steal: {v}");
                    // 0x521160: a living victim is a building, a dead one a unit.
                    let victim_alive = v.get("valive").or_else(|| v.get("vdead")).and_then(Value::as_u64) == Some(1);
                    if !victim_alive {
                        t.add("theft from a corpse");
                    }
                    if total > 0.0 {
                        t.add("theft gives the purse to the thief");
                    } else {
                        t.add("theft of an empty purse");
                    }
                }
                _ => {}
            }
        }
        eprintln!("{path}: tower retry gaps (ms, 10 ms bins) {gap_hist:?}");
    }
    t.print("abilities");
}
