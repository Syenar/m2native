//! Replays a tools/oracle/record_economy.js recording (treasure payments
//! Pay 0x4b1280 and building prices CommodityBuilding::GetCost 0x4ce130)
//! against m2_game::economy::{treasure::pay, prices::building_cost}. Set
//! M2_ECONOMY_RECORDING to the jsonl file; without it the test does
//! nothing.

mod common;

use common::{ev, f, u, Tally};
use m2_game::economy::prices::building_cost;
use m2_game::economy::treasure::{pay, Keeper, Treasure};
use serde_json::Value;

/// `Game::TreasureKeeper` vtable and the `Game::Kingdom` one.
const KEEPER_VT: u32 = 0x88ccc8;
const KINGDOM_VT: u32 = 0x8ae834;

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

#[test]
fn economy_matches_recording() {
    let Some(lines) = common::recording("M2_ECONOMY_RECORDING") else { return };
    let mut t = Tally::default();
    let mut coef = None;
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "consts" => {
                assert_eq!(f(&v["step"]), 10.0, "price rounding step");
                coef = Some(f(&v["coef"]));
            }
            "pay" => {
                let mut payer = tr(&v["payer"]);
                let cost = tr(&v["cost"]);
                let mut recv = (!v["recv"].is_null()).then(|| tr(&v["recv"]));
                let ok = pay(&mut payer, &cost, recv.as_mut().map(|r| r as &mut dyn Keeper), u(&v["throw"]) != 0).expect("no throw on a recorded return");
                assert_eq!(ok, u(&v["ok"]) != 0, "line {line}: paid ({v})");
                assert_eq!(bits(&payer), want(&v["payer1"]), "line {line}: payer after ({v})");
                if let Some(r) = &recv {
                    assert_eq!(bits(r), want(&v["recv1"]), "line {line}: receiver after ({v})");
                }
                t.add(match (u(&v["payer"]["vt"]), ok) {
                    (KINGDOM_VT, true) => "pay: kingdom pays",
                    (KINGDOM_VT, false) => "pay: kingdom cannot pay",
                    (KEEPER_VT, true) => "pay: keeper pays",
                    (KEEPER_VT, false) => "pay: keeper cannot pay",
                    (_, true) => "pay: other payer pays",
                    (_, false) => "pay: other payer cannot pay",
                });
            }
            "price" => {
                let base = tr(&v["base"]);
                let got = building_cost(&base, u(&v["count"]), coef.expect("consts line")).expect("non-negative price");
                assert_eq!(bits(&got), want(&v["out"]), "line {line}: building price ({v})");
                t.add(if u(&v["count"]) == 0 { "price (first of its kind)" } else { "price (raised)" });
            }
            other => panic!("line {line}: unknown event {other:?}"),
        }
    }
    t.print("economy");
}
