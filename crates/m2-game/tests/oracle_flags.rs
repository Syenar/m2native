//! Replays a tools/oracle/record_flags.js recording (protect bounty day
//! ticks 0x597d10 with the share 0x597730 / split 0x597280, and explore
//! bounty completion 0x59a670) against m2_game::targets::flags. Set
//! M2_FLAGS_RECORDING to the jsonl file; without it the test does nothing.

mod common;

use common::{arr, ev, f, i, u, Tally};
use m2_game::targets::flags::{protect_day_tick, split, ExploreFlag, OrderInfo};
use serde_json::Value;

fn info(days: i64, prize: f32) -> OrderInfo<()> {
    OrderInfo { days: days as i32, prize, id: 0, kingdom: () }
}

#[test]
fn flags_match_recording() {
    let Some(lines) = common::recording("M2_FLAGS_RECORDING") else { return };
    let mut t = Tally::default();
    // Orders of the protect flag whose day tick is running, in order, and
    // the share result of the current one.
    let mut pending: Vec<(i64, f32)> = Vec::new();
    let mut share: Option<&Value> = None;
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "pday0" => {
                pending = arr(&v["orders"]).iter().map(|o| (i(&o[1]), f(&o[2]))).rev().collect();
                share = None;
            }
            "pshare" => {
                // 0x597730(owner, kingdom, per): with recipients, split
                // `per` among them (0x597280).
                let per = f(&v["per"]);
                let n = u(&v["n"]) as usize;
                let amounts = arr(&v["amounts"]);
                if n > 0 {
                    assert_eq!(f(&v["total"]).to_bits(), per.to_bits(), "line {line}: split total ({v})");
                    let s = split(per, n);
                    let got: Vec<u32> = amounts.iter().map(u).collect();
                    let want: Vec<u32> = match s {
                        Some(s) => vec![s.to_bits(); n],
                        None => Vec::new(),
                    };
                    assert_eq!(got, want, "line {line}: shares ({v})");
                    t.add("protect: split");
                }
                share = Some(v);
            }
            "ppay" => {
                let mut o = info(i(&v["days"]), f(&v["prize0"]));
                let per = (o.whole_prize() / o.days) as f32;
                assert_eq!(per.to_bits(), u(&v["per"]), "line {line}: per-day share ({v})");
                protect_day_tick(&mut o, 1);
                assert_eq!(o.prize.to_bits(), u(&v["prize1"]), "line {line}: prize after paying ({v})");
                t.add("protect: paid branch");
            }
            "pday" => {
                let Some((days, prize)) = pending.pop() else { panic!("line {line}: day event without an order") };
                let sh = share.take().unwrap_or_else(|| panic!("line {line}: day event without a share call"));
                let mut o = info(days, prize);
                let whole = o.whole_prize();
                let per = if days != 0 { whole / days as i32 } else { 0 };
                assert_eq!(f(&sh["per"]), per as f32, "line {line}: per-day share ({sh})");
                let paid = u(&sh["ok"]) != 0;
                let n = if paid { (u(&sh["n"]) as usize).max(1) } else { 0 };
                let tick = protect_day_tick(&mut o, n);
                assert_eq!(o.days as i64, i(&v["days"]), "line {line}: days after ({v})");
                assert_eq!(o.prize.to_bits(), u(&v["prize"]), "line {line}: prize after ({v})");
                if paid && u(&sh["n"]) > 0 {
                    let want = u(&arr(&sh["amounts"])[0]);
                    assert_eq!(tick.share.map(f32::to_bits), Some(want), "line {line}: share ({sh})");
                }
                t.add(match (paid, tick.expired) {
                    (true, false) => "protect: day paid",
                    (true, true) => "protect: last day paid",
                    (false, false) => "protect: day unpaid",
                    (false, true) => "protect: last day unpaid",
                });
            }
            "pday1" => {
                assert!(pending.is_empty(), "line {line}: orders left without a day event");
            }
            "explore" => {
                let mut fl = ExploreFlag { info: info(i64::from(i32::MAX), f(&v["prize"])), pos: [0.0; 2], completed: u(&v["done"]) != 0 };
                let paid = fl.complete();
                match v.get("amount") {
                    Some(a) => {
                        assert_eq!(paid.map(f32::to_bits), Some(u(a)), "line {line}: explore reward ({v})");
                        t.add("explore: paid");
                    }
                    None => {
                        if u(&v["done"]) != 0 {
                            assert_eq!(paid, None, "line {line}: explore paid twice ({v})");
                            t.add("explore: already done");
                        } else {
                            // Older recordings (before the AddMoney match was fixed) lack the amount.
                            t.add("explore: amount not logged");
                        }
                    }
                }
            }
            _ => {}
        }
    }
    t.print("flags");
}
