//! Replays a tools/oracle/record_behaviour.js recording (the running game's
//! behaviour cadence, ask timer, crazy and SOS draws, Motivator counts and
//! safety entries) against m2_game::behaviour. Set M2_BEHAVIOUR_RECORDING
//! to the jsonl file; without it the test does nothing.
//!
//! Every draw is checked against the recorded generator state before and
//! after; floats are compared as bits.

mod common;

use common::{ev, f, i, rng, u, Tally};
use m2_game::behaviour::ids::Motive;
use m2_game::behaviour::motivator::{Motivator, ValueBounds};
use m2_game::behaviour::num::{ask_period, draw24, first_update_secs, unit_of, update_delay_ms};
use m2_sim::num::Lcg;
use m2_sim::timers::{self, Periodic};
use serde_json::Value;
use std::collections::HashMap;

fn motivator(v: &Value) -> Motivator {
    let vb = |w: &Value| ValueBounds { value: f(&w[0]), min: f(&w[1]), max: f(&w[2]), use_min: u(&w[3]) != 0, use_max: u(&w[4]) != 0 };
    Motivator {
        current: Motive::from_index(u(&v["cur"]) as usize).expect("motive"),
        previous: None,
        max_tasks: [u(&v["max"][0]) as i32, u(&v["max"][1]) as i32],
        counters: [u(&v["cnt"][0]) as i32, u(&v["cnt"][1]) as i32],
        values: [vb(&v["vb"][0]), vb(&v["vb"][1])],
        refresh: [u(&v["refresh"][0]) != 0, u(&v["refresh"][1]) != 0],
        factors: [f(&v["factor"][0]), f(&v["factor"][1])],
    }
}

fn same_motivator(a: &Motivator, b: &Motivator) -> bool {
    let vb = |v: &ValueBounds| (v.value.to_bits(), v.min.to_bits(), v.max.to_bits(), v.use_min, v.use_max);
    a.current == b.current
        && a.max_tasks == b.max_tasks
        && a.counters == b.counters
        && vb(&a.values[0]) == vb(&b.values[0])
        && vb(&a.values[1]) == vb(&b.values[1])
        && a.refresh == b.refresh
        && a.factors.map(f32::to_bits) == b.factors.map(f32::to_bits)
}

/// One draw from `before`, which must land on `after`; returns r24.
fn one_draw(before: &Value, after: &Value, what: &str, line: usize) -> u32 {
    let mut g = rng(before);
    let r = draw24(&mut g);
    assert_eq!(g, rng(after), "line {line}: {what}: not exactly one draw");
    r
}

#[derive(Default)]
struct Per {
    /// 'first' waiting for its draw: (now, rng, period).
    first: Option<(i64, Value, f32)>,
    /// first_secs waiting for the deadline store: (now, secs).
    first_secs: Option<(i64, f32)>,
    /// The last cadence: (now, passed, generator after the draw).
    cadence: Option<(i64, bool, Lcg)>,
    /// An update ran since the last cadence.
    updated: bool,
    /// The last ask record: (now, rng).
    ask: Option<(i64, Value)>,
    /// The ask timer's deadline expected at the next ask record.
    ask_deadline: Option<i64>,
}

#[test]
fn behaviour_matches_recording() {
    let Some(lines) = common::recording("M2_BEHAVIOUR_RECORDING") else { return };
    let mut per: HashMap<String, Per> = HashMap::new();
    // A passing crazy or SOS draw is followed at once by its *_pass event
    // (the hooks sit on the unconditional call after the compare); a
    // failing one by anything else. (event, key, passed, line)
    let mut draw: Option<(&str, String, bool, usize)> = None;
    let mut t = Tally::default();
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        let key = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if let Some((what, k, passed, at)) = draw.take() {
            let is_pass = ev(v) == format!("{what}_pass") && key(if what == "sos" { "unit" } else { "b" }) == k;
            assert_eq!(is_pass, passed, "line {at}: {what} draw passed = {passed}, line {line} is {}", ev(v));
            if is_pass {
                t.add(if what == "sos" { "sos answered" } else { "crazy attack" });
                continue;
            }
        }
        match ev(v) {
            "first" => {
                // A first quant: a new behaviour (addresses are reused).
                let p = per.entry(key("b")).or_default();
                *p = Per::default();
                p.first = Some((i(&v["now"]), v["rng"].clone(), f(&v["period"])));
            }
            "first_secs" => {
                let p = per.entry(key("b")).or_default();
                let (now, before, period) = p.first.take().unwrap_or_else(|| panic!("line {line}: first_secs without first"));
                let r = one_draw(&before, &v["rng"], "first delay", line);
                let secs = u(&v["secs"]);
                assert_eq!(first_update_secs(period, r).to_bits(), secs, "line {line}: first_update_secs(r24 {r:#x})");
                assert_eq!(timers::first_deadline_secs(period, r).to_bits(), secs, "line {line}: m2_sim first_deadline_secs(r24 {r:#x})");
                p.first_secs = Some((now, f32::from_bits(secs)));
                t.add("first delay");
            }
            "first_set" => {
                let p = per.entry(key("b")).or_default();
                if let Some((now, secs)) = p.first_secs.take() {
                    assert_eq!(i(&v["now"]), now, "line {line}: first deadline in another quant");
                    assert_eq!(i(&v["deadline"]), timers::set(now, secs), "line {line}: first deadline");
                    t.add("first deadline");
                }
            }
            "cadence" => {
                let p = per.entry(key("b")).or_default();
                let (now, deadline, force) = (i(&v["now"]), i(&v["deadline"]), u(&v["force"]) != 0);
                // The hook sits after the gate: forced, or due.
                assert!(force || (deadline != 0 && now >= deadline), "line {line}: cadence ran before its deadline");
                if let Some((_, true, _)) = p.cadence {
                    assert!(p.updated, "line {line}: the previous cadence passed but no update ran");
                }
                let mut g = rng(&v["rng"]);
                let r = draw24(&mut g);
                let pass = unit_of(r) <= f(&v["freq"]) as f64;
                p.cadence = Some((now, pass, g));
                p.updated = false;
                t.add("cadence draw");
            }
            "update" => {
                let p = per.entry(key("b")).or_default();
                let (now, pass, g) = p.cadence.unwrap_or_else(|| panic!("line {line}: update without cadence"));
                assert!(pass, "line {line}: update ran although the frequency draw failed");
                assert!(!p.updated, "line {line}: two updates for one cadence");
                assert_eq!(i(&v["now"]), now, "line {line}: update in another quant");
                assert_eq!(rng(&v["rng"]), g, "line {line}: draws between the frequency draw and the update");
                p.updated = true;
                t.add("update");
            }
            "cadence_set" => {
                let p = per.entry(key("b")).or_default();
                let (now, _, _) = p.cadence.unwrap_or_else(|| panic!("line {line}: cadence_set without cadence"));
                assert!(p.updated, "line {line}: next deadline without update");
                assert_eq!(i(&v["now"]), now, "line {line}: next deadline in another quant");
                if u(&v["speeds"]) == 0 {
                    // m2AIFix1 is on by default; an empty speed list is 1.0.
                    let d = update_delay_ms(f(&v["period"]), Some(1.0));
                    assert_eq!(i(&v["deadline"]), now + d, "line {line}: next update deadline");
                    assert_eq!(update_delay_ms(f(&v["period"]), None), d);
                    t.add("next deadline");
                } else {
                    t.add("next deadline (speed set, unchecked)");
                }
            }
            "ask" => {
                let p = per.entry(key("b")).or_default();
                if let Some(want) = p.ask_deadline.take() {
                    assert_eq!(i(&v["askd"]), want, "line {line}: ask timer deadline after the last poll");
                    t.add("ask timer poll");
                }
                p.ask = Some((i(&v["now"]), v["rng"].clone()));
                assert_eq!(f(&v["ask"]), 30.0, "line {line}: m2Behaviour_HeroAskPeriod");
            }
            "ask_period" => {
                let p = per.entry(key("b")).or_default();
                let (now, before) = p.ask.take().unwrap_or_else(|| panic!("line {line}: ask_period without ask"));
                let r = one_draw(&before, &v["rng"], "ask period", line);
                let period = u(&v["period"]);
                assert_eq!(ask_period(30.0, r).to_bits(), period, "line {line}: ask_period(r24 {r:#x})");
                // The poll right after (0x48f760 on +0x50).
                let mut timer = Periodic { deadline: i(&v["timer"]) };
                let mut g = rng(&v["rng"]);
                timer.poll(now, f32::from_bits(period), &mut g);
                p.ask_deadline = Some(timer.deadline);
                t.add("ask period");
            }
            "crazy" => {
                let mut g = rng(&v["rng"]);
                let r = draw24(&mut g);
                draw = Some(("crazy", key("b"), unit_of(r) <= f(&v["crazy"]) as f64, line));
                t.add("crazy draw");
            }
            "sos" => {
                let mut g = rng(&v["rng"]);
                let r = draw24(&mut g);
                draw = Some(("sos", key("unit"), unit_of(r) <= f(&v["sos"]) as f64, line));
                t.add("sos draw");
            }
            "crazy_pass" | "sos_pass" => panic!("line {line}: {} without its passing draw", ev(v)),            "count" => {
                let mut m = motivator(&v["before"]);
                m.task_done();
                let want = motivator(&v["after"]);
                assert!(same_motivator(&m, &want), "line {line}: Motivator::task_done\n got {m:?}\nwant {want:?}");
                t.add("motivator count");
            }
            "safety" => {
                let (b, a) = (&v["before"], &v["after"]);
                if u(&b["locked"]) == 0 && u(&a["safety"]) == 1 {
                    let want = timers::set(i(&v["now"]), f(&v["timer"]));
                    assert_eq!(i(&a["stimer"]), want, "line {line}: safety timer");
                    t.add("safety entry");
                } else {
                    t.add("safety (no entry)");
                }
            }
            other => panic!("line {line}: unknown event {other:?}"),
        }
    }
    t.print("behaviour");
    assert!(t.get("first delay") > 0 && t.get("cadence draw") > 0, "the recording holds no behaviour quants");
}
