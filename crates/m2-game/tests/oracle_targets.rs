//! Replays a tools/oracle/record_targets.js recording (the running game's
//! target allure with the inputs its terms read, the managers' factors,
//! death prizes and Unit::GiveMoney) against m2_game::targets::allure and
//! m2_game::economy::rewards. Set M2_TARGETS_RECORDING to the jsonl file
//! (several files separated by ';'); without it the test does nothing.
//! With the game installed (M2_GAME), the managers' factors are also
//! compared with what m2_game loads from the defs.

mod common;

use common::{arr, ev, f, i, s, u, Tally};
use m2_game::economy::rewards::{flag_prize_total, flag_reward_sum, give_money, take_unit_treasures, Card, UnitCards};
use m2_game::economy::treasure::{Keeper, Kind, Treasure};
use m2_game::targets::allure::{
    order_reward, HeroAllureFactors, HeroMonsterAllureFactors, HeroMonsterTargetManager, HeroTargetManager, OrderKind, OrderView, PeasantTargetManager,
    Relations, TargetWorld, TaskKind, TaxerTargetManager,
};
use m2_game::targets::consts::Settings;
use m2_sim::num::st;
use serde_json::Value;
use std::collections::HashMap;

/// The two entities of one allure record: 0 = owner, 1 = candidate, with
/// what the terms read.
struct Rec<'a> {
    op: [f32; 2],
    cp: [f32; 2],
    t: &'a Value,
    /// Set when the model asked for an input the recording lacks.
    missing: std::cell::Cell<bool>,
}

impl Rec<'_> {
    fn level(&self) -> i32 {
        if let Some(v) = self.t.get("lvl").or(self.t.get("plvl")) {
            return i(v) as i32;
        }
        // Explore quests have no danger term: the reward's divisor
        // `(min(L, max) + 5) * min(count, 20)` gives the (capped) level.
        match (self.t.get("div"), self.t.get("cnt")) {
            (Some(d), Some(c)) => (i(d) / (i(c).min(20)).max(1) - 5) as i32,
            _ => -1,
        }
    }
    /// The relation entries of one chain as (synthetic name, factor, match).
    fn chain(&self, key: &str, tag: char) -> Vec<(String, f32, bool)> {
        self.t.get(key).map_or(Vec::new(), |l| arr(l).iter().enumerate().map(|(k, e)| (format!("{tag}{k}"), f(&e[1]), u(&e[0]) != 0)).collect())
    }
}

impl TargetWorld for Rec<'_> {
    type Id = u8;
    fn pos2(&self, e: u8) -> [f32; 2] {
        if e == 0 {
            self.op
        } else {
            self.cp
        }
    }
    fn level(&self, _: u8) -> i32 {
        Rec::level(self)
    }
    fn safety_at(&self, _: u8, _: u8) -> f32 {
        // The recorded value is st(danger) = -safety when the field is
        // negative there, else 0.
        let d = self.t.get("dng").map_or(0.0, f);
        if d > 0.0 {
            -d
        } else {
            0.0
        }
    }
    fn prime_cost(&self, _: u8) -> f32 {
        self.t.get("pc").map_or(0.0, f)
    }
    fn has_class(&self, _: u8, class: &str) -> bool {
        self.chain("lm", 'l').into_iter().chain(self.chain("thm", 't')).any(|(n, _, m)| n == class && m)
    }
    fn has_gold(&self, _: u8) -> bool {
        self.t.get("gold").is_some_and(|g| u(g) != 0)
    }
    // Inputs the recorder does not log: the case is skipped.
    fn same_kingdom(&self, _: u8, _: u8) -> bool {
        self.missing.set(true);
        false
    }
    fn health(&self, _: u8) -> Option<(f32, f32)> {
        self.missing.set(true);
        None
    }
    /// The reward functions (0x4c4780 / 0x4c48b0 / 0x4c4670) log the prize
    /// they read and the uncapped hero count + 1.
    fn order(&self, _: u8, _: u8, _: OrderKind) -> Option<OrderView> {
        match (self.t.get("prize"), self.t.get("cnt")) {
            (Some(p), Some(c)) => Some(OrderView { prize: f(p), assigned: (i(c) - 1).max(0) as usize }),
            _ => {
                self.missing.set(true);
                None
            }
        }
    }
    /// The flag term logs its statue factor (1.0 or m2StatueAllure).
    fn has_statue(&self, _: u8) -> bool {
        match self.t.get("statue") {
            Some(v) => f(v) != 1.0,
            None => {
                self.missing.set(true);
                false
            }
        }
    }
}

fn relations(l: Vec<(String, f32, bool)>) -> Relations {
    Relations(l.into_iter().map(|(n, v, _)| (n, v)).collect())
}

/// A unit's two purses as recorded (None = no card).
struct Cards([Option<Treasure>; 2]);

impl Cards {
    fn new(tax: &Value, personal: &Value) -> Self {
        let t = |v: &Value| {
            v.as_u64().map(|b| {
                let mut t = Treasure::empty();
                t.value[Kind::Money.index()] = f32::from_bits(b as u32);
                t
            })
        };
        Cards([t(tax), t(personal)])
    }
    fn money(&self, k: usize) -> Option<u32> {
        self.0[k].as_ref().map(|t| t.get(Kind::Money).to_bits())
    }
}

impl UnitCards for Cards {
    fn card(&mut self, c: Card) -> Option<&mut dyn Keeper> {
        let k = match c {
            Card::Tax => 0,
            Card::Personal => 1,
        };
        self.0[k].as_mut().map(|t| t as &mut dyn Keeper)
    }
}

#[test]
fn targets_match_recording() {
    let Ok(paths) = std::env::var("M2_TARGETS_RECORDING") else { return };
    let settings = Settings::SHIPPED;
    let defs = m2_game::install::vfs().map(|vfs| m2_def::load_all(&vfs).expect("defs").defs);
    let mut t = Tally::default();
    let mut mismatches: Vec<String> = Vec::new();
    for path in paths.split(';') {
        let lines = common::read(path);

        let mut g = HeroAllureFactors::default();
        let mut gm = HeroMonsterAllureFactors::default();
        let mut tms: HashMap<String, &Value> = HashMap::new();
        let mut take: Option<(&Value, usize)> = None;
        let mut payout0: Option<&Value> = None;
        let mut orders: HashMap<String, Vec<String>> = HashMap::new();
        // The split in progress: (share, recipients left).
        let mut split: Option<(f32, usize)> = None;
        for (ln, v) in lines.iter().enumerate() {
            let line = ln + 1;
            match ev(v) {
                "globals" => {
                    let h: Vec<f32> = arr(&v["hero"]).iter().map(f).collect();
                    g = HeroAllureFactors {
                        dist: h[0],
                        loot: h[1],
                        danger_1: h[2],
                        danger_2: h[3],
                        flag_attack: h[4],
                        flag_protect: h[5],
                        flag_explore: h[6],
                        theft: h[7],
                        building: h[8],
                        research: h[9],
                    };
                    let m: Vec<f32> = arr(&v["monster"]).iter().map(f).collect();
                    gm = HeroMonsterAllureFactors { dist: m[0], loot: m[1], danger_1: m[2], danger_2: m[3] };
                }
                "tm" => {
                    tms.insert(s(&v["tm"]).to_string(), v);
                    // The factors as m2_game loads them from the def.
                    if let (Some(defs), Some(name)) = (&defs, v["name"].as_str()) {
                        let fs: Vec<u32> = arr(&v["f"]).iter().map(u).collect();
                        let def = defs.iter().find(|d| d.name == name);
                        match u(&v["ev3"]) {
                            0x4c2580 => {
                                let tm = def.and_then(m2_game::targets::data::hero_target_manager).unwrap_or_default();
                                let want = [tm.cl_dist, tm.cl_danger, tm.cl_flag_attack, tm.cl_flag_protect, tm.cl_flag_explore, tm.cl_loot, tm.cl_theft, tm.cl_building, tm.cl_research];
                                assert_eq!(fs, want.map(f32::to_bits).to_vec(), "line {line}: {name} HeroTargetManager factors");
                                let rel: Vec<u64> = arr(&v["rel"]).iter().map(|x| x.as_u64().unwrap()).collect();
                                assert_eq!(rel, vec![tm.loot_relations.0.len() as u64, tm.theft_relations.0.len() as u64], "line {line}: {name} relation counts");
                                t.add("hero manager factors vs def");
                            }
                            0x4c4130 => {
                                let tm = def.and_then(m2_game::targets::data::hero_monster_target_manager).unwrap_or_default();
                                assert_eq!(fs[..2].to_vec(), vec![tm.cl_dist.to_bits(), tm.cl_danger.to_bits()], "line {line}: {name} HeroMonsterTargetManager factors");
                                if let Some(r) = v["rel"][0].as_u64() {
                                    assert_eq!(r as usize, tm.relations.0.len(), "line {line}: {name} relation count");
                                }
                                t.add("hero-monster manager factors vs def");
                            }
                            _ => {}
                        }
                    }
                }
                "allure" => {
                    let tm = tms.get(s(&v["tm"])).unwrap_or_else(|| panic!("line {line}: unknown manager"));
                    let fs: Vec<f32> = arr(&tm["f"]).iter().map(f).collect();
                    let kind = TaskKind::from_id(s(&v["id"]));
                    let none = Value::Null;
                    let w = Rec {
                        op: [f(&v["op"][0]), f(&v["op"][1])],
                        cp: [f(&v["cp"][0]), f(&v["cp"][1])],
                        t: v.get("t").unwrap_or(&none),
                        missing: Default::default(),
                    };
                    let ev3 = u(&tm["ev3"]);
                    if matches!(ev3, 0x4c2580 | 0x4c4130) && v.get("t").is_none() {
                        t.add("allure (inputs not recorded)");
                        continue;
                    }
                    let got: Option<f64> = match (ev3, kind) {
                        (0x4c2580, _) => {
                            let m = HeroTargetManager {
                                cl_dist: fs[0],
                                cl_danger: fs[1],
                                cl_flag_attack: fs[2],
                                cl_flag_protect: fs[3],
                                cl_flag_explore: fs[4],
                                cl_loot: fs[5],
                                cl_theft: fs[6],
                                cl_building: fs[7],
                                cl_research: fs[8],
                                loot_relations: relations(w.chain("lm", 'l')),
                                theft_relations: relations(w.chain("thm", 't')),
                            };
                            Some(m.evaluate(&g, &settings, &w, kind, 0, 1))
                        }
                        (0x4c4130, _) => {
                            let m = HeroMonsterTargetManager { cl_dist: fs[0], cl_danger: fs[1], relations: relations(w.chain("lm", 'l')) };
                            Some(m.evaluate(&gm, &w, kind, 0, 1))
                        }
                        (0x4c0aa0, TaskKind::GoSafetyBuildingTask | TaskKind::GoSafetyBuildingFearTask) => {
                            Some(PeasantTargetManager { building: fs[0] }.evaluate(&w, kind, 0, 1))
                        }
                        (0x4c06c0, TaskKind::GoSafetyBuildingTask | TaskKind::GoSafetyBuildingFearTask) => {
                            Some(TaxerTargetManager { dist: fs[0], taxes: fs[1] }.evaluate(&w, kind, 0, 1))
                        }
                        _ => None,
                    };
                    let Some(got) = got.filter(|_| !w.missing.get()) else {
                        t.add("allure (inputs not recorded)");
                        continue;
                    };
                    let (got, want) = (st(got).to_bits(), u(&v["score"]));
                    if got != want {
                        mismatches.push(format!(
                            "{path} line {line}: {} {} -> {}: got {} ({got:#x}) want {} ({want:#x}) t={}",
                            tms[s(&v["tm"])]["name"],
                            s(&v["id"]),
                            v["cname"],
                            f32::from_bits(got),
                            f32::from_bits(want),
                            w.t
                        ));
                    }
                    if let (Some(r), Some(p), Some(c)) = (w.t.get("R"), w.t.get("prize"), w.t.get("cnt")) {
                        // The reward value alone (0x4c2024 / 0x4c2264 / 0x4c24a4 read it back).
                        let o = OrderView { prize: f(p), assigned: (i(c) - 1).max(0) as usize };
                        let want_r = u(r);
                        let got_r = st(order_reward(Some(o), w.level(), settings.max_hero_level)).to_bits();
                        assert_eq!(got_r, want_r, "line {line}: flag reward {} t={}", s(&v["id"]), w.t);
                        if let Some(st_) = w.t.get("statue") {
                            let sf = f(st_);
                            assert!(sf == 1.0 || sf == settings.statue_allure, "line {line}: statue factor {sf}");
                        }
                        t.add(match kind {
                            TaskKind::AttackQuest => "flag reward attack",
                            TaskKind::ProtectQuest => "flag reward protect",
                            _ => "flag reward explore",
                        });
                    }
                    if matches!(kind, TaskKind::AttackQuest | TaskKind::ProtectQuest | TaskKind::ExploreQuest) {
                        t.add("allure hero quest");
                    }
                    t.add(match u(&tm["ev3"]) {
                        0x4c2580 => "allure hero",
                        0x4c4130 => "allure hero-monster",
                        0x4c0aa0 => "allure peasant",
                        _ => "allure taxer",
                    });
                }
                "take" => take = Some((v, line)),
                "taken" => {
                    // No take record: the dead has no Unit (0x597000 returns 0).
                    let Some((tk, at)) = take.take() else {
                        assert_eq!(u(&v["unit_part"]), 0, "line {line}: unit part without a Unit");
                        t.add("death take (no unit)");
                        continue;
                    };
                    let mut c = Cards::new(&tk["tax"], &tk["personal"]);
                    let total = take_unit_treasures(f(&tk["pct"]), &mut c).expect("no negative purse");
                    assert_eq!(total.to_bits(), u(&v["unit_part"]), "line {at}: take_unit_treasures");
                    t.add("death take");
                }
                "split" => {
                    assert!(split.is_none_or(|(_, n)| n == 0), "line {line}: split inside a split");
                    let n = arr(&v["heroes"]).len();
                    let total = f(&v["total"]);
                    if total <= 0.0 || n == 0 {
                        split = None;
                    } else {
                        split = Some((st(total as f64 / n as f64), n));
                    }
                    t.add("prize split");
                }
                "give" => {
                    let in_split = v["split"].as_bool() == Some(true);
                    if in_split {
                        let (share, left) = split.as_mut().unwrap_or_else(|| panic!("line {line}: give inside a split with nothing to share"));
                        assert_eq!(u(&v["amount"]), share.to_bits(), "line {line}: prize share");
                        *left -= 1;
                    }
                    let mut c = Cards::new(&v["tax"], &v["personal"]);
                    let ok = give_money(&mut c, f(&v["amount"])).expect("no negative purse");
                    assert_eq!(ok as u64, v["ok"].as_u64().unwrap(), "line {line}: GiveMoney result");
                    let after = [v["tax_after"].as_u64().map(|b| b as u32), v["personal_after"].as_u64().map(|b| b as u32)];
                    assert_eq!([c.money(0), c.money(1)], after, "line {line}: GiveMoney purses (amount {})", f(&v["amount"]));
                    t.add(if in_split { "give (prize share)" } else { "give (other)" });
                }
                "payout0" => {
                    // 0x5984e0: the attack flag's orders, summed truncated.
                    let orders: Vec<f32> = arr(&v["orders"]).iter().map(f).collect();
                    assert_eq!(flag_reward_sum(&orders).to_bits(), u(&v["total"]), "line {line}: flag reward sum {orders:?}");
                    payout0 = Some(v);
                    t.add("flag reward sum");
                }
                "payout" => {
                    let p0 = payout0.take().unwrap_or_else(|| panic!("line {line}: payout without its flag"));
                    // The dead unit's purses are taken in between (0x597000);
                    // a building target's cash machine is not recorded.
                    let unit = match take.take() {
                        Some((tk, _)) => {
                            let mut c = Cards::new(&tk["tax"], &tk["personal"]);
                            take_unit_treasures(f(&tk["pct"]), &mut c).expect("no negative purse")
                        }
                        None => 0.0,
                    };
                    let total = flag_prize_total(s(&p0["tname"]) == "tower_guard", 0.0, unit, f(&p0["total"]));
                    assert_eq!(total.to_bits(), u(&v["amount"]), "line {line}: flag prize total (flag {}, unit part {unit})", f(&p0["total"]));
                    t.add("flag prize total");
                }
                // Order::AddHero 0x450900 / RemoveHero 0x4507c0: a hero is on
                // an order at most once (AddHero returns when it is listed),
                // and only a listed hero is removed.
                "addhero" => {
                    let set = orders.entry(s(&v["order"]).to_owned()).or_default();
                    let h = s(&v["hero"]).to_owned();
                    t.add(if set.contains(&h) { "order hero added again (no-op)" } else { "order hero added" });
                    if !set.contains(&h) {
                        set.push(h);
                    }
                }
                "removehero" => {
                    let set = orders.entry(s(&v["order"]).to_owned()).or_default();
                    let h = s(&v["hero"]);
                    let n = set.len();
                    set.retain(|x| x != h);
                    t.add(if set.len() < n { "order hero removed" } else { "order hero removed (not seen added)" });
                }
                other => panic!("line {line}: unknown event {other:?}"),
            }
        }
    }
    t.print("targets");
    assert!(mismatches.is_empty(), "{} allure mismatches:\n{}", mismatches.len(), mismatches.join("\n"));
}
