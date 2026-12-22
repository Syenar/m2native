//! Replays a tools/oracle/record_tasks.js recording (the running game's
//! candidate ranking in Task::Evaluate and ChooseBest across task kinds)
//! against m2_game's ranking, the evaluate walk and choose_best. Set
//! M2_TASKS_RECORDING to the jsonl file; without it the test does nothing.

mod common;

use common::{arr, ev, s, u, Tally};
use m2_game::targets::allure::{choose_best as choose_best_allure, rank};
use m2_game::tasks::framework::{choose_best, evaluate, Offer};
use m2_game::tasks::sort::msvc_sort_desc;
use serde_json::Value;

fn pairs(v: &Value) -> Vec<(f32, String)> {
    arr(v).iter().map(|p| (f32::from_bits(u(&p[0])), s(&p[1]).to_string())).collect()
}

fn bits(p: &[(f32, String)]) -> Vec<(u32, String)> {
    p.iter().map(|(a, c)| (a.to_bits(), c.clone())).collect()
}

#[test]
fn tasks_match_recording() {
    let Some(lines) = common::recording("M2_TASKS_RECORDING") else { return };
    let mut t = Tally::default();
    for (ln, v) in lines.iter().enumerate() {
        let line = ln + 1;
        match ev(v) {
            "rank" => {
                let before = pairs(&v["before"]);
                let after = pairs(&v["after"]);
                assert_eq!(u(&v["n"]) as usize, before.len(), "line {line}: count");
                // The sort (0x427a70) as both entry points model it.
                let mut a = before.clone();
                rank(&mut a);
                assert_eq!(bits(&a), bits(&after), "line {line}: rank ({} candidates)", before.len());
                let mut idx: Vec<(f32, usize)> = before.iter().enumerate().map(|(i, p)| (p.0, i)).collect();
                msvc_sort_desc(&mut idx);
                let by_sort: Vec<(u32, String)> = idx.iter().map(|&(sc, i)| (sc.to_bits(), before[i].1.clone())).collect();
                assert_eq!(by_sort, bits(&after), "line {line}: msvc_sort_desc");
                // The walk: walk[j] = [index, vt16, tried, result].
                let walk = arr(&v["walk"]);
                let skip = walk.first().is_some_and(|w| u(&w[1]) != 0);
                let result_at = |j: usize| walk.iter().find(|w| u(&w[0]) as usize == j).and_then(|w| w[3].as_str()).filter(|r| *r != "0x0");
                let mut tried: Vec<usize> = Vec::new();
                let cands: Vec<usize> = (0..before.len()).collect();
                let mut score = |c: &usize| before[*c].0 as f64;
                let got = evaluate(&cands, Some(&mut score as &mut dyn FnMut(&usize) -> f64), skip, |sc, c| {
                    // The rank position of this candidate in the recorded order.
                    let j = (0..after.len()).find(|&j| after[j].1 == before[*c].1 && after[j].0.to_bits() == sc.to_bits()).expect("candidate in the ranked list");
                    tried.push(j);
                    result_at(j).map(str::to_string)
                });
                let want_tried: Vec<usize> = walk.iter().filter(|w| u(&w[2]) != 0).map(|w| u(&w[0]) as usize).collect();
                assert_eq!(tried, want_tried, "line {line}: candidates tried (skip {skip})");
                let want = walk.iter().filter_map(|w| w[3].as_str()).find(|r| *r != "0x0");
                assert_eq!(got.as_ref().map(|o| o.payload.as_str()), want, "line {line}: evaluate offer");
                t.add(if before.len() > 1 { "rank (several)" } else { "rank (one)" });
                if skip {
                    t.add("walk with skip");
                }
            }
            "choose" => {
                let entries = arr(&v["entries"]);
                let offers: Vec<Option<Offer<String>>> = entries
                    .iter()
                    .map(|e| {
                        let o = s(&e[3]);
                        (o != "0x0").then(|| Offer { score: f32::from_bits(u(&e[4])), payload: o.to_string() })
                    })
                    .collect();
                let n_offers = offers.iter().flatten().count();
                let got = choose_best(offers.clone());
                let best = s(&v["best"]);
                match &got {
                    Some((i, o)) => {
                        assert_eq!(o.payload, best, "line {line}: ChooseBest offer");
                        assert_eq!(v["index"].as_i64(), Some(*i as i64), "line {line}: ChooseBest index");
                        // The allure-only form over the offers present.
                        let present: Vec<(usize, f32)> = offers.iter().enumerate().filter_map(|(i, o)| o.as_ref().map(|o| (i, o.score))).collect();
                        let k = choose_best_allure(&present.iter().map(|p| p.1).collect::<Vec<_>>()).expect("an offer");
                        assert_eq!(present[k].0, *i, "line {line}: targets::allure::choose_best");
                    }
                    None => assert_eq!(best, "0x0", "line {line}: ChooseBest found nothing"),
                }
                t.add(match n_offers {
                    0 => "choose (no offer)",
                    1 => "choose (one offer)",
                    _ => "choose (several offers)",
                });
            }
            other => panic!("line {line}: unknown event {other:?}"),
        }
    }
    t.print("tasks");
    assert!(t.0.values().sum::<usize>() > 0, "the recording holds no task choices");
}
