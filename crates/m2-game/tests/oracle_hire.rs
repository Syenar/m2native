//! Replays a tools/oracle/record_hire.js recording (EntitySeller order
//! payment 0x582b90, TradeOrder progress 0x44b000, hero hire completion
//! 0x5862a0 and spawn placement 0x421ac0) against
//! m2_game::economy::{prices, trading} and m2_game::buildings::hire. Set
//! M2_HIRE_RECORDING to the jsonl file; without it the test does nothing.
//! With the install found (m2_game::install::vfs) the hire cost and time
//! are also checked against shops.set.

mod common;

use common::{arr, ev, f, rng, s, u, Tally};
use m2_game::buildings::hire::production::{place, push_out, spawn_direction, trade_progress_step, PUSH_OUT_STEPS};
use m2_game::economy::prices::pay_order;
use m2_game::economy::trading::{CommodityKind, CommodityType, Shops};
use m2_game::economy::treasure::{Keeper, Treasure};
use serde_json::Value;

fn tr(v: &Value) -> Treasure {
    let pr = u(&v["pr"]);
    Treasure { value: [f(&v["m"]), f(&v["w"])], present: [pr & 0xff != 0, pr >> 8 != 0] }
}

fn bits(t: &Treasure) -> [u32; 2] {
    t.value.map(f32::to_bits)
}

fn want(v: &Value) -> [u32; 2] {
    [u(&v["m"]), u(&v["w"])]
}

fn v3(v: &Value) -> [f32; 3] {
    let a = arr(v);
    [f(&a[0]), f(&a[1]), f(&a[2])]
}

fn v3bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

#[test]
fn hire_matches_recording() {
    let Some(lines) = common::recording("M2_HIRE_RECORDING") else { return };
    let shops = m2_game::install::vfs().map(|vfs| Shops::load(&vfs).expect("shops.set"));
    let mut t = Tally::default();
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "order" => {
                if v.get("payer").is_none() {
                    t.add("order: payment not logged");
                    continue;
                }
                let ty = CommodityType::ALL[u(&v["ty"]) as usize];
                let mut payer = tr(&v["payer"]);
                let price = tr(&v["price"]);
                let mut acc = v.get("acc").map(tr);
                // record_hire.js does not log the buyer argument; its orders were all
                // hero rest orders, which have one, so a non-unit order has a buyer.
                pay_order(&mut payer, &price, ty != CommodityType::Units, acc.as_mut().map(|a| a as &mut dyn Keeper)).expect("recorded orders were paid");
                assert_eq!(bits(&payer), want(&v["payer1"]), "line {line}: payer after ({v})");
                if let Some(a) = &acc {
                    assert_eq!(bits(a), want(&v["acc1"]), "line {line}: seller account after ({v})");
                }
                t.add(if price.value[0] == 0.0 { "order: free" } else { "order: paid" });
            }
            "trade" => {
                let p1 = trade_progress_step(f(&v["p0"]), f(&v["dt"]), f(&v["time"]));
                // Only the plain getter 0x58c610 returns Commodity +0xa4;
                // inventions read their time elsewhere.
                if s(&v["vt5"]) != "0x58c610" {
                    t.add("trade: other time getter (skipped)");
                    continue;
                }
                assert_eq!(p1.to_bits(), u(&v["p1"]), "line {line}: progress ({v})");
                t.add(if f(&v["time"]).abs() <= 1e-5 { "trade: instant" } else { "trade: step" });
            }
            "hire" => {
                let uname = v["uname"].as_str().unwrap_or_else(|| panic!("line {line}: hire without a placed unit ({v})"));
                if let Some(shops) = &shops {
                    let shop = shops.by_entity(s(&v["sname"])).unwrap_or_else(|| panic!("line {line}: no shop for {}", v["sname"]));
                    let c = shop
                        .list(CommodityType::Units)
                        .iter()
                        .find(|c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity == uname))
                        .unwrap_or_else(|| panic!("line {line}: {} does not sell {uname}", v["sname"]));
                    assert_eq!(bits(&c.base_cost()), want(&v["cost"]), "line {line}: hire cost ({v})");
                    assert_eq!(c.production_time.unwrap_or(0.0).to_bits(), u(&v["time"]), "line {line}: hire time ({v})");
                    t.add("hire: cost and time from shops.set");
                } else {
                    t.add("hire: no install (shops not checked)");
                }
            }
            "place" => {
                let pos = v3(&v["pos"]);
                let org = v3(&v["org"]);
                let mut g = rng(&v["rng0"]);
                let dir = spawn_direction(pos, org, &mut g);
                assert_eq!(g, rng(&v["rng1"]), "line {line}: draws ({v})");
                let Some(spos) = v.get("spos") else {
                    t.add("place: no mover (no placement)");
                    continue;
                };
                assert_eq!(v3bits(dir), v3bits(v3(&v["sdir"])), "line {line}: facing ({v})");
                let occ: Vec<bool> = arr(&v["occ"]).iter().map(|o| u(o) != 0).collect();
                let answers = std::cell::Cell::new(0usize);
                let occupied = |_: [f32; 3]| {
                    let k = answers.get();
                    answers.set(k + 1);
                    *occ.get(k).unwrap_or_else(|| panic!("line {line}: more occupancy tests than recorded ({v})"))
                };
                if let Some(step) = v.get("step") {
                    let step = v3(step);
                    assert_eq!(v3bits(v3(&v["p0"])), v3bits(pos), "line {line}: push-out start ({v})");
                    let p = push_out(pos, step, PUSH_OUT_STEPS, occupied);
                    assert_eq!(answers.get(), occ.len(), "line {line}: occupancy tests ({v})");
                    assert_eq!(v3bits(p), v3bits(v3(spos)), "line {line}: placed at ({v})");
                    // The whole placement with the step size the mover gave.
                    let size = if dir[1] != 0.0 { step[1] / dir[1] } else { step[0] / dir[0] };
                    let mut g = rng(&v["rng0"]);
                    answers.set(0);
                    let pl = place(pos, org, Some(Some(size)), &mut g, |_| {
                        let k = answers.get();
                        answers.set(k + 1);
                        occ[k]
                    })
                    .expect("mover");
                    if v3bits(pl.pos) == v3bits(v3(spos)) {
                        t.add("place: whole placement");
                    } else {
                        // The mover size is not logged; it is recovered from
                        // the rounded step, which may not round-trip.
                        t.add("place: size not recoverable");
                    }
                }
                t.add(if occ.len() > 1 { "place: pushed out" } else { "place: free spot" });
            }
            _ => {}
        }
    }
    t.print("hire");
}
