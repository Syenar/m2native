//! Replays a tools/oracle/record_finder.js recording (the building spawn
//! place finder: requests with the spiral table before and after the
//! reshuffle, the quants, the place tests and the deliveries) through
//! m2_game::buildings::spawn::finder::PlaceFinder. Set M2_FINDER_RECORDING
//! to the jsonl file; without it the test does nothing.
//!
//! The recorder may start while requests are queued, so the replay starts
//! at the first request added to empty queues and takes the spiral table
//! as the game has it then (the order carries over between requests).

mod common;

use common::{arr, ev, f, rng, s, u, Tally};
use m2_game::buildings::spawn::finder::{FinderSettings, PlaceArgs, PlaceFinder, PlaceRequest, SpiralTable, TABLE_CELLS};
use m2_game::buildings::spawn::{KingdomId, PlaceWorld, ProbeId};
use serde_json::Value;
use std::collections::VecDeque;

fn cells(v: &Value) -> Vec<(i32, i32)> {
    let a: Vec<i32> = arr(v).iter().map(|x| x.as_i64().unwrap() as i32).collect();
    a.chunks(2).map(|c| (c[0], c[1])).collect()
}

fn bits3(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// Answers the finder's world calls from the recording.
#[derive(Default)]
struct World {
    clip: [f32; 4],
    probe: bool,
    turned: Option<u32>,
    /// The game's place tests of the quant being replayed, in order.
    fits: VecDeque<Value>,
    cur: Option<Value>,
    /// The land altitude of the recorded delivery.
    z: f32,
}

impl PlaceWorld for World {
    fn clipper(&self) -> [f32; 4] {
        self.clip
    }
    fn probe_create(&mut self, _raw: &str) -> Option<ProbeId> {
        self.probe.then_some(1)
    }
    fn probe_turn(&mut self, _p: ProbeId, ang: f32) {
        self.turned = Some(ang.to_bits());
    }
    fn probe_hide(&mut self, _p: ProbeId) {}
    fn probe_fits(&mut self, _p: ProbeId, pos: [f32; 3], _k: KingdomId) -> bool {
        let r = self.fits.pop_front().expect("the model tests more places than the game");
        // The game leaves the candidate z uninitialised: x and y only.
        assert_eq!([pos[0].to_bits(), pos[1].to_bits()], [u(&r["pos"][0]), u(&r["pos"][1])], "candidate position ({pos:?})");
        let fit = u(&r["fit"]) != 0;
        let free = fit && u(&r["nb"]) + u(&r["ns"]) == 0;
        assert_eq!(u(&r["ok"]) != 0, free, "place test result");
        self.cur = Some(r);
        fit
    }
    fn probe_destroy(&mut self, _p: ProbeId) {}
    fn buildings_touching(&self, _xy: [f32; 2], _r: f32) -> u32 {
        u(&self.cur.as_ref().unwrap()["nb"])
    }
    fn sewers_within(&self, _xy: [f32; 2], _r: f32) -> u32 {
        u(&self.cur.as_ref().unwrap()["ns"])
    }
    fn land_altitude(&self, _xy: [f32; 2]) -> f32 {
        self.z
    }
}

fn find<'a>(f: &'a PlaceFinder<String>, req: &str) -> Option<&'a PlaceRequest<String>> {
    f.queue_a.iter().chain(f.queue_b.iter()).find(|r| r.callback == req)
}

#[test]
fn finder_matches_recording() {
    let Some(lines) = common::recording("M2_FINDER_RECORDING") else { return };
    let s_ = FinderSettings::default();
    let mut t = Tally::default();
    let mut finder: PlaceFinder<String> = PlaceFinder::new();
    let mut world = World::default();
    let mut synced = false;
    let mut req: Option<&Value> = None;
    let mut i = 0;
    while i < lines.len() {
        let v = &lines[i];
        let line = i + 1;
        i += 1;
        match ev(v) {
            "req" => {
                req = Some(v);
                // The table is a permutation of the spiral and the last
                // cell never moves.
                let (b, a) = (cells(&v["before"]), cells(&v["after"]));
                if b.len() == TABLE_CELLS {
                    let (mut sb, mut sa, mut st) = (b.clone(), a.clone(), SpiralTable::build().cells);
                    sb.sort();
                    sa.sort();
                    st.sort();
                    assert_eq!(sb, st, "line {line}: table cells");
                    assert_eq!(sa, st, "line {line}: table cells after");
                    assert_eq!(a[TABLE_CELLS - 1], b[TABLE_CELLS - 1], "line {line}: last cell");
                    t.add("table is the spiral");
                }
            }
            "add" => {
                let r = req.take();
                let (na, nb) = (u(&v["na"]) as usize, u(&v["nb"]) as usize);
                if !synced {
                    if na + nb != 0 {
                        continue;
                    }
                    synced = true;
                }
                assert_eq!((finder.queue_a.len(), finder.queue_b.len()), (na, nb), "line {line}: queue lengths");
                let ok = u(&v["ok"]) != 0;
                let Some(r) = r else {
                    assert!(!ok, "line {line}: added without a request");
                    let mut g = m2_sim::num::Lcg::new(0);
                    let mut gs = m2_sim::num::Lcg::new(0);
                    let args = PlaceArgs { raw: "", origin: [0.0; 3], remoutness: 0.0, callback: String::new(), kingdom: 0, alt: u(&v["alt"]) != 0, rand_turn: 0.0 };
                    assert!(!finder.add(args, &s_, &mut g, &mut gs, &mut world), "line {line}: a full queue drops the request");
                    t.add("add (queue full)");
                    continue;
                };
                let alt = u(&r["alt"]) != 0;
                let table = if alt { &mut finder.table_b } else { &mut finder.table_a };
                match table {
                    Some(tab) => assert_eq!(tab.cells, cells(&r["before"]), "line {line}: table before the shuffle"),
                    None if u(&r["n0"]) != 0 => *table = Some(SpiralTable { cells: cells(&r["before"]) }),
                    None => {}
                }
                world.clip = [f(&r["clip"][0]), f(&r["clip"][1]), f(&r["clip"][2]), f(&r["clip"][3])];
                world.probe = u(&r["probe"]) != 0;
                world.turned = None;
                if let Some(b) = r.get("built") {
                    assert_eq!(SpiralTable::build().cells, cells(b), "line {line}: spiral table build");
                    t.add("table build");
                }
                // Making the probe (a world call here) may draw: the
                // shuffle starts from the generators as they are then.
                let at_shuffle = r.get("rngs").zip(r.get("stds"));
                let (mut g, mut gs) = match at_shuffle {
                    Some((a, b)) => {
                        assert_eq!(rng(a), rng(&r["rng0"]), "line {line}: synced draws before the shuffle");
                        let pre = rng(b).counter.wrapping_sub(rng(&r["std0"]).counter);
                        t.add_n("std draws before the shuffle (probe)", pre as usize);
                        (rng(a), rng(b))
                    }
                    None => (rng(&r["rng0"]), rng(&r["std0"])),
                };
                // Without the state at the shuffle (older recordings) queue
                // B's std shuffle cannot be replayed: take the game's table.
                let exact = at_shuffle.is_some() || !alt;
                let args = PlaceArgs {
                    raw: "probe",
                    origin: [f(&r["origin"][0]), f(&r["origin"][1]), f(&r["origin"][2])],
                    remoutness: f(&r["rem"]),
                    callback: s(&r["req"]).to_string(),
                    kingdom: 0,
                    alt,
                    rand_turn: f(&r["turn"]),
                };
                assert!(finder.add(args, &s_, &mut g, &mut gs, &mut world), "line {line}: add");
                let tab = if alt { &mut finder.table_b } else { &mut finder.table_a };
                if exact {
                    assert_eq!((g, gs), (rng(&r["rng1"]), rng(&r["std1"])), "line {line}: shuffle draws");
                    assert_eq!(tab.as_ref().unwrap().cells, cells(&r["after"]), "line {line}: table after the shuffle");
                    t.add(if alt { "shuffle (std)" } else { "shuffle (synced)" });
                } else {
                    let after = cells(&r["after"]);
                    if u(&r["n0"]) == 0 {
                        // This request built the table: some small number of
                        // std draws before the shuffle reproduces the game's
                        // table, which checks the build order exactly.
                        let hit = (0..8).find(|&k| {
                            let mut gs = rng(&r["std0"]);
                            (0..k).for_each(|_| {
                                gs.next_raw();
                            });
                            let mut b = SpiralTable::build();
                            b.shuffle(s_.random_parts, &mut gs);
                            b.cells == after && gs == rng(&r["std1"])
                        });
                        assert!(hit.is_some(), "line {line}: no std start reproduces the first shuffle of the built table");
                        t.add("table build (through its first std shuffle)");
                    }
                    *tab = Some(SpiralTable { cells: after });
                    t.add("shuffle (std, state unknown)");
                }
                let q = find(&finder, s(&r["req"])).unwrap();
                let bounds: Vec<u32> = arr(&r["bounds"]).iter().map(u).collect();
                assert_eq!(q.bounds.map(f32::to_bits).to_vec(), bounds, "line {line}: search box");
                assert_eq!(world.turned, r.get("angle").map(u), "line {line}: probe turn");
                t.add(if alt { "add (queue B)" } else { "add (queue A)" });
            }
            "quant" => {
                if !synced {
                    continue;
                }
                let (na, nb) = (u(&v["na"]) as usize, u(&v["nb"]) as usize);
                assert_eq!((finder.queue_a.len(), finder.queue_b.len()), (na, nb), "line {line}: queue lengths");
                world.fits.clear();
                while i < lines.len() && ev(&lines[i]) == "fits" {
                    world.fits.push_back(lines[i].clone());
                    i += 1;
                }
                let tests = world.fits.len();
                let deliver = (i < lines.len() && ev(&lines[i]) == "deliver").then(|| &lines[i]);
                if deliver.is_some() {
                    i += 1;
                }
                world.z = deliver.map_or(0.0, |d| f(&d["pos"][2]));
                let got = finder.quant(&s_, &mut world);
                assert!(world.fits.is_empty(), "line {line}: the game tested more places ({} left)", world.fits.len());
                match (got, deliver) {
                    (None, None) => t.add(if tests == 0 { "quant (no step)" } else { "quant (searching)" }),
                    (Some(d), Some(w)) => {
                        assert_eq!(d.callback, s(&w["req"]), "line {line}: delivered request");
                        let want: Vec<u32> = arr(&w["pos"]).iter().map(u).collect();
                        assert_eq!(bits3(d.pos).to_vec(), want, "line {line}: delivered position ({})", s(&w["at"]));
                        t.add(match s(&w["at"]) {
                            "origin" => "deliver (origin)",
                            "found" => "deliver (found)",
                            _ => "deliver (not found)",
                        });
                    }
                    (got, want) => panic!("line {line}: delivery {got:?} vs recorded {want:?}"),
                }
                t.add_n("place tests", tests);
            }
            "step" => {
                if !synced {
                    continue;
                }
                let q = find(&finder, s(&v["req"])).unwrap_or_else(|| panic!("line {line}: step of an unknown request"));
                assert_eq!((q.cursor, q.done), (u(&v["cur1"]), u(&v["done1"]) != 0), "line {line}: cursor and done");
                t.add("step");
            }
            "fits" | "deliver" => assert!(!synced, "line {line}: {} outside a quant", ev(v)),
            other => panic!("line {line}: unknown event {other:?}"),
        }
    }
    t.print("finder");
}
