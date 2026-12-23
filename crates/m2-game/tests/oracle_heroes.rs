//! Replays a tools/oracle/record_heroes.js recording (loot chests, the
//! randomizer's draws and gold, open-to-pickup delay, the party shuffle)
//! against the rules the world uses (m2_game::loot,
//! crates/m2/src/world/heroes.rs). Set M2_HEROES_RECORDING to the jsonl
//! file (several joined by `;`); without it the test does nothing.

mod common;

use common::{arr, ev, s, u, Tally};
use m2_game::loot::{self, Share, Shares};

#[test]
fn heroes_match_recording() {
    let Ok(var) = std::env::var("M2_HEROES_RECORDING") else { return };
    let mut t = Tally::default();
    for path in var.split(';').filter(|p| !p.is_empty()) {
        let mut shares = Shares::default();
        let mut chest_gold = 100;
        let mut opened: std::collections::HashMap<String, i64> = Default::default();
        let mut branch_draws: std::collections::BTreeMap<(String, u32), usize> = Default::default();
        for v in common::read(path) {
            match ev(&v) {
                "consts" => {
                    let a = arr(&v["shares"]);
                    shares = Shares { armour: u(&a[0]) as i32, weapon: u(&a[1]) as i32, elixir: u(&a[2]) as i32, potion: u(&a[3]) as i32 };
                    chest_gold = u(&v["gold"]) as i32;
                }
                "pick" => {
                    // The first draw chooses the item function.
                    let mut r = common::rng(&v["rng0"]);
                    let want = loot::share(&mut r, &shares);
                    let b = &v["branch"];
                    let got = match s(&b["fn"]) {
                        "armour" => Share::Armour,
                        "weapon" => Share::Weapon,
                        "elixir" => Share::Elixir,
                        "potion" => Share::Potion,
                        _ => Share::Artefact,
                    };
                    assert_eq!(want, got, "share: {v}");
                    t.add("chest share from the first draw");
                    let b0 = common::rng(&b["rng0"]);
                    assert_eq!((b0.state, b0.counter), (r.state, r.counter), "the item function starts after one draw: {v}");
                    let b1 = common::rng(&b["rng1"]);
                    *branch_draws.entry((s(&b["fn"]).to_owned(), u(&b["ok"]))).or_default() += b1.counter.wrapping_sub(b0.counter) as usize;
                    if u(&b["ok"]) == 0 {
                        // Nothing given: the gold draw.
                        let mut r = b1;
                        let gold = loot::gold(&mut r, chest_gold);
                        let rec = v["gold"].as_u64().map(|g| f32::from_bits(g as u32));
                        assert_eq!(rec, Some(gold), "chest gold: {v}");
                        let end = common::rng(&v["rng1"]);
                        assert_eq!((end.state, end.counter), (r.state, r.counter), "one gold draw: {v}");
                        t.add("chest gold");
                    } else {
                        assert!(v["gold"].is_null(), "an item and gold: {v}");
                        t.add("chest item");
                    }
                }
                "open" => {
                    opened.insert(s(&v["lp"]).to_owned(), v["now"].as_i64().unwrap());
                }
                "pickup" => {
                    if let Some(t0) = opened.get(s(&v["lp"])) {
                        let d = v["now"].as_i64().unwrap() - t0;
                        // CollectLootTask's deadline: now + 1000 at the open,
                        // picked up on the first quant at or after it.
                        assert!((1000..1200).contains(&d), "open to pickup {d} ms: {v}");
                        t.add("pickup 1 s after the open");
                    }
                }
                "shuffle" => {
                    // 0x5b6fe0: for i in 1..n, j = rng(i + 1), swap.
                    let mut r = common::rng(&v["rng0"]);
                    let mut a: Vec<u32> = arr(&v["before"]).iter().map(u).collect();
                    for i in 1..a.len() {
                        let j = ((r.next_raw() >> 8) % (i as u32 + 1)) as usize;
                        a.swap(i, j);
                    }
                    let after: Vec<u32> = arr(&v["after"]).iter().map(u).collect();
                    assert_eq!(a, after, "party shuffle: {v}");
                    t.add("party shuffle");
                }
                "res" => t.add("resurrections seen"),
                "casting_end" => t.add("castings ended"),
                "speed" => t.add("party speed factor changes"),
                _ => {}
            }
        }
        eprintln!("draws made inside the item functions (fn, gave): {branch_draws:?}");
    }
    t.print("heroes");
}
