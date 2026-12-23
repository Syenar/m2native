//! Replays a tools/oracle/record_duty.js recording (duty payment
//! BuildingLogic 0x4319f0, tax collection 0x431a30, the day counter
//! 0x677a90 and daily building income TreasuresGenerator::Pay 0x724c00)
//! against m2_game::economy::{machine, income}. Set M2_DUTY_RECORDING to
//! the jsonl file; without it the test does nothing.

mod common;

use common::{arr, ev, f, i, u, Tally};
use m2_game::economy::cards::{CardType, CashCard};
use m2_game::economy::income::{income_with_bonus, DaysCounter};
use m2_game::economy::kingdom::Kingdom;
use m2_game::economy::machine::{Accounts, CashMachine};
use m2_game::economy::treasure::{Keeper, Kind, Treasure};
use m2_sim::num::st;
use serde_json::Value;

/// `DefaultCashMachine` and `CastleCashMachine` vtables.
const DEFAULT_VT: u32 = 0x884538;
const CASTLE_VT: u32 = 0x884578;
/// `Game::TreasureKeeper` and `Game::Kingdom` vtables.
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

/// Class tags are interned pointers in the game; their identity is all
/// the acceptance test compares, so the pointer value names the class.
fn tags(v: &Value) -> Vec<String> {
    arr(v).iter().map(|t| format!("tag{:x}", u(t))).collect()
}

fn card(v: &Value) -> CashCard {
    let ty = if u(&v["ty"]) == 0 { CardType::Tax } else { CardType::Personal };
    let mut c = CashCard::with_flags(ty, 0.0, u(&v["get"]) != 0, u(&v["put"]) != 0);
    c.classes = tags(&v["cls"]);
    c.treasure = tr(&v["k"]);
    c
}

fn machine(v: &Value) -> CashMachine {
    let vt = u(&v["vt"]);
    let mut m = match vt {
        DEFAULT_VT => CashMachine::default_machine(),
        CASTLE_VT => CashMachine::castle(),
        _ => panic!("unknown cash machine vtable {vt:#x}"),
    };
    let acc = arr(&v["acc"]);
    m.acceptable = [tags(&acc[0]), tags(&acc[1])];
    if let Accounts::Own(a) = &mut m.accounts {
        let own = arr(&v["own"]);
        *a = [tr(&own[0]), tr(&own[1])];
    }
    m
}

fn kingdom(v: &Value) -> Kingdom {
    assert_eq!(u(&v["vt"]), KINGDOM_VT, "treasury keeper is a kingdom");
    let mut k = Kingdom::new("k", false);
    k.treasure = tr(v);
    k
}

fn check_machine(m: &CashMachine, v: &Value, what: &str) {
    if let Accounts::Own(a) = &m.accounts {
        let own = arr(&v["own"]);
        assert_eq!(bits(&a[0]), want(&own[0]), "{what}: tax account");
        assert_eq!(bits(&a[1]), want(&own[1]), "{what}: personal account");
    }
}

#[test]
fn duty_matches_recording() {
    let Some(lines) = common::recording("M2_DUTY_RECORDING") else { return };
    let mut t = Tally::default();
    let mut long_day = None;
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "consts" => long_day = Some(f(&v["long"])),
            "put" => {
                let mut c = card(&v["card"]);
                let mut m = machine(&v["mach"]);
                let mut k = (!v["tr"].is_null()).then(|| kingdom(&v["tr"]));
                let ok = m
                    .put_card(&mut c, f(&v["amount"]), u(&v["skip"]) != 0, k.as_mut().map(|k| k as &mut dyn Keeper))
                    .expect("no negative value");
                assert_eq!(ok, u(&v["ok"]) != 0, "line {line}: put ok ({v})");
                assert_eq!(bits(&c.treasure), want(&v["card1"]["k"]), "line {line}: card after put ({v})");
                check_machine(&m, &v["mach1"], &format!("line {line}: put"));
                if let Some(k) = &k {
                    if !v["tr1"].is_null() {
                        assert_eq!(bits(&k.treasure), want(&v["tr1"]), "line {line}: treasury after put ({v})");
                    }
                }
                t.add(match (m.is_castle(), ok, c.money() == 0.0) {
                    (true, true, _) => "put: into the castle treasury",
                    (false, true, _) => "put: into a building account",
                    (_, false, _) => "put: refused",
                });
            }
            "get" => {
                let mut c = card(&v["card"]);
                let mut m = machine(&v["mach"]);
                let ok = m.get_to_card(&mut c, f(&v["amount"])).expect("no negative value");
                assert_eq!(ok, u(&v["ok"]) != 0, "line {line}: get ok ({v})");
                assert_eq!(bits(&c.treasure), want(&v["card1"]["k"]), "line {line}: card after get ({v})");
                check_machine(&m, &v["mach1"], &format!("line {line}: get"));
                t.add(if ok { "get: collected" } else { "get: refused" });
            }
            "day" => {
                let long_day = long_day.expect("consts first");
                let mut d = DaysCounter { day: i(&v["d0"]) as i32, deadline: i(&v["t0"]) };
                let fired = d.quant(i(&v["now"]), true, long_day);
                assert_eq!(d.day as i64, i(&v["d1"]), "line {line}: day ({v})");
                assert_eq!(d.deadline, i(&v["t1"]), "line {line}: deadline ({v})");
                t.add(if fired.is_some() { "day: new day" } else { "day: armed" });
            }
            "income" => {
                let adds = arr(&v["adds"]);
                if adds.is_empty() {
                    // No keeper Add: the building is still under construction
                    // (0x544290) or has no cash machine.
                    t.add("income: not paid");
                    continue;
                }
                let gen = arr(&v["gen"]);
                // The money amount is income_with_bonus(per_day, bonus); the
                // bonus is not logged, so solve for 0 % first.
                let money = f(&adds[0][1]);
                assert_eq!(u(&adds[0][0]), 0, "line {line}: money first");
                assert_eq!(u(&adds[1][0]), 1, "line {line}: wood second");
                assert_eq!(f(&adds[1][1]).to_bits(), f(&gen[1]).to_bits(), "line {line}: wood amount ({v})");
                if money.to_bits() == st(income_with_bonus(f(&gen[0]), 0.0)).to_bits() {
                    t.add("income: no bonus");
                } else {
                    t.add("income: with bonus (amount not checked)");
                }
                let vt = u(&v["k0"]["vt"]);
                let mut k = tr(&v["k0"]);
                for a in adds {
                    let kind = if u(&a[0]) == 0 { Kind::Money } else { Kind::Wood };
                    if vt == KINGDOM_VT {
                        let mut kg = Kingdom::new("k", false);
                        kg.treasure = k;
                        kg.add(kind, f(&a[1])).expect("no negative value");
                        k = kg.treasure;
                    } else {
                        assert_eq!(vt, KEEPER_VT, "line {line}: keeper vtable");
                        k.add(kind, f(&a[1])).expect("no negative value");
                    }
                }
                assert_eq!(bits(&k), want(&v["k1"]), "line {line}: keeper after income ({v})");
                t.add(if vt == KINGDOM_VT { "income: into the kingdom" } else { "income: into the building account" });
            }
            _ => {}
        }
    }
    t.print("duty");
}
