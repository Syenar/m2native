//! Replays a tools/oracle/record_repair.js recording (Health Add 0x443070
//! with the peasant repair step 0x51bb70, the magic_construction regrowth
//! in 0x549820, the fire thresholds 0x547320 and the upgrade start
//! 0x53bcf0) against m2_game::buildings::{building, upgrades}. Set
//! M2_REPAIR_RECORDING to the jsonl file; without it the test does
//! nothing.

mod common;

use common::{arr, ev, f, i, s, u, Tally};
use m2_game::buildings::building::{fire_change, fire_prefix, magic_construction_amount, repair_amount, FireChange, ValueBounds};
use m2_game::buildings::consts::BuildingSettings;
use m2_game::buildings::upgrades::{UpgradeSlot, Upgrades, UpgradesDef};
use serde_json::Value;

/// `[value, min, max, has_min, has_max]` as recorded.
fn vb(v: &Value) -> ValueBounds {
    let a = arr(v);
    ValueBounds { value: f(&a[0]), min: f(&a[1]), max: f(&a[2]), has_min: u(&a[3]) != 0, has_max: u(&a[4]) != 0 }
}

fn locked(v: &Value) -> bool {
    arr(&v["lock"]).iter().any(|l| u(l) != 0)
}

#[test]
fn repair_matches_recording() {
    let Some(lines) = common::recording("M2_REPAIR_RECORDING") else { return };
    let mut t = Tally::default();
    let mut st = BuildingSettings::default();
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "consts" => {
                st.repair_speed = f(&v["repair"]);
                st.magic_repair_speed = f(&v["magic"]);
            }
            "add" => {
                if v.get("lock").is_none() {
                    // Recordings from before the Health layout fix read the wrong object.
                    t.add("add: old layout (skipped)");
                    continue;
                }
                let mut h = vb(&v["vb"]);
                let before = h.value;
                let amount = f(&v["arg"]);
                let Some(sets) = v.get("sets").map(u) else {
                    // Older recordings cannot tell a potion drunk inside the Add apart.
                    t.add("add: no nesting count (skipped)");
                    continue;
                };
                if sets > 1 {
                    // An event handler stored health again during the Add
                    // (a hero drinking a potion on the damage event).
                    t.add("add: changed again by a handler (skipped)");
                    continue;
                }
                if u(&v["rep"]) != 0 {
                    assert_eq!(amount.to_bits(), repair_amount(f(&v["dt"]), &st).to_bits(), "line {line}: repair amount ({v})");
                    t.add("add: repair amount");
                }
                h.add(amount);
                // SetValue 0x56d260 ignores the store while either lock is set
                // and when the value does not change.
                let want = if locked(v) { before } else { h.value };
                assert_eq!(want.to_bits(), u(&v["v1"]), "line {line}: health after add ({v})");
                t.add(match (locked(v), amount < 0.0) {
                    (true, _) => "add: locked",
                    (false, true) => "add: damage",
                    (false, false) => "add: heal",
                });
            }
            "magic" => {
                let mut h = vb(&v["vb"]);
                let before = h.value;
                h.add(magic_construction_amount(f(&v["dt"]), &st));
                // 0x443010 builds the bounded sum that SetValue then stores.
                assert_eq!(h.value.to_bits(), u(&v["arg"]), "line {line}: magic regrowth target ({v})");
                let want = if locked(v) { before } else { h.value };
                assert_eq!(want.to_bits(), u(&v["v1"]), "line {line}: health after regrowth ({v})");
                t.add(if before == h.value { "magic: full" } else { "magic: grows" });
            }
            "fire" => {
                let last = f(&v["last"]);
                let pct = f(&v["pct"]);
                let in_build = u(&v["inb"]) != 0;
                let lvl = v.get("lvl").map(|l| i(l) as i32).unwrap_or(0);
                let starts: Vec<&str> = arr(&v["starts"]).iter().map(s).collect();
                let stops: Vec<Option<&str>> = arr(&v["stops"]).iter().map(|x| x.as_str()).collect();
                let c = fire_change(last, pct, in_build, lvl);
                match &c {
                    FireChange::Start(ts) => {
                        let want: Vec<String> = ts.iter().map(|&t| fire_prefix(t)).collect();
                        assert_eq!(starts, want, "line {line}: fire starts ({v})");
                        t.add("fire: start");
                    }
                    FireChange::Stop(ts) => {
                        assert!(starts.is_empty(), "line {line}: no starts when rising ({v})");
                        let prefixes: Vec<String> = ts.iter().map(|&t| fire_prefix(t)).collect();
                        for n in stops.iter().flatten() {
                            assert!(prefixes.iter().any(|p| n.starts_with(p.as_str())), "line {line}: stopped {n} ({v})");
                        }
                        t.add(if stops.is_empty() { "fire: stop (none burning)" } else { "fire: stop" });
                    }
                    FireChange::ClearAll => {
                        assert!(starts.is_empty(), "line {line}: no starts when clearing ({v})");
                        for n in stops.iter().flatten() {
                            assert!(["fire_25_", "fire_50_", "fire_75_"].iter().any(|p| n.starts_with(p)), "line {line}: cleared {n} ({v})");
                        }
                        t.add(if in_build { "fire: clear (upgrading)" } else { "fire: clear (destroyed)" });
                    }
                    FireChange::None => {
                        assert!(starts.is_empty() && stops.is_empty(), "line {line}: fire handler acted ({v})");
                        t.add(if in_build { "fire: none (constructing)" } else { "fire: none" });
                    }
                }
                if starts.is_empty() {
                    // Only effect starts draw from the synced generator.
                    assert_eq!(v["rng0"], v["rng1"], "line {line}: no draws without a start ({v})");
                }
            }
            "upg" => {
                let cur = i(&v["cur0"]) as i32;
                let n = i(&v["nslots"]) as usize;
                let mut slots = vec![UpgradeSlot::default(); n];
                if let Some(h) = v.get("slot_h").filter(|h| !h.is_null()) {
                    slots[cur as usize].health = f(h);
                }
                let mut g = Upgrades::new(UpgradesDef { slots, current: cur, ..UpgradesDef::default() });
                g.announced = u(&v["ann0"]) != 0;
                let mut h = vb(&v["vb0"]);
                let r = g.start_next(&mut h, true);
                assert_eq!(g.current as i64, i(&v["cur1"]), "line {line}: level after ({v})");
                assert_eq!(g.announced, u(&v["ann1"]) != 0, "line {line}: announced after ({v})");
                if let Some(r) = r {
                    assert_eq!(r.new_max_health.to_bits(), u(&v["setmax"]), "line {line}: new max health ({v})");
                    let want = vb(&v["vb1"]);
                    assert_eq!(h.max.to_bits(), want.max.to_bits(), "line {line}: max after ({v})");
                    assert_eq!(h.value.to_bits(), want.value.to_bits(), "line {line}: value after ({v})");
                }
                t.add("upgrade: started");
            }
            _ => {}
        }
    }
    t.print("repair");
}
