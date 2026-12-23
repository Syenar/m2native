//! Replays a tools/oracle/record_spells.js recording (the spell table at
//! 0xac0ce0, casts driven through the sender's own calls: cooldown start
//! 0x65bba0, multiplier 0x4de790, SpellCastUserAction 0x5ad4a0 applied by
//! Game::ApplyUserAction, health change 0x47ed40, remaining time 0x65ba10)
//! against m2_game::magic. Set M2_SPELLS_RECORDING to one or more jsonl
//! files of one game run joined by `;`, in order (the cooldowns carry over
//! from file to file); without it the test does nothing. With the install
//! found (m2_game::install::vfs) the table is also checked against
//! spells.xml.

mod common;

use common::{arr, ev, f, s, u, Tally};
use m2_game::magic::{cast_price, game_seconds, health_change, Cooldowns, Spell, SpellDb, Target};
use m2_sim::combat::Health;
use m2_sim::num::st;
use serde_json::Value;
use std::collections::HashMap;

fn strs(v: &Value) -> Vec<String> {
    arr(v).iter().map(|x| s(x).to_string()).collect()
}

/// The recorded table row as a port Spell (the fields the game holds).
fn spell(v: &Value) -> Spell {
    let inv = s(&v["inv"]);
    Spell {
        name: s(&v["name"]).to_string(),
        school: String::new(),
        icon: String::new(),
        invention: (!inv.is_empty()).then(|| inv.to_string()),
        building_count: None,
        player_spell_gfx: String::new(),
        target_gfx: String::new(),
        target: match u(&v["target"]) {
            0 => Target::Enemy,
            1 => Target::Friend,
            2 => Target::Grave,
            3 => Target::Any,
            _ => Target::Caster,
        },
        area: f(&v["area"]),
        cooldown: f(&v["cd"]),
        cost: v["cost"].as_i64().unwrap() as i32,
        strength: f(&v["str"]),
        channel: m2_sim::combat::Channel::Magic,
        perk: None,
        percent: f(&v["pct"]),
        spawn: None,
        live_time: f(&v["live"]),
        bld_money_percent: f(&v["bld"]),
        dependees: strs(&v["dep"]),
        filter: strs(&v["fil"]),
        special: u(&v["special"]) != 0,
        instant: u(&v["instant"]) != 0,
        local: u(&v["local"]) != 0,
    }
}

fn check_table(rec: &[Spell], rows: &[&Value], db: &SpellDb, t: &mut Tally) {
    for (sp, row) in rec.iter().zip(rows) {
        let p = db.get(&sp.name).unwrap_or_else(|| panic!("{} not in spells.xml", sp.name));
        let n = &sp.name;
        assert_eq!(p.target.code(), u(&row["target"]), "{n} target");
        assert_eq!(p.area.to_bits(), u(&row["area"]), "{n} area");
        assert_eq!(p.cooldown.to_bits(), u(&row["cd"]), "{n} cooldown");
        assert_eq!(p.cost, sp.cost, "{n} cost");
        assert_eq!(p.strength.to_bits(), u(&row["str"]), "{n} strength");
        assert_eq!(p.channel as u32, u(&row["ch"]), "{n} channel");
        assert_eq!(p.percent.to_bits(), u(&row["pct"]), "{n} percent");
        assert_eq!(p.live_time.to_bits(), u(&row["live"]), "{n} liveTime");
        assert_eq!(p.bld_money_percent.to_bits(), u(&row["bld"]), "{n} bld percent");
        assert_eq!((p.special, p.instant, p.local), (sp.special, sp.instant, sp.local), "{n} flags");
        assert_eq!(p.dependees, sp.dependees, "{n} cost_dependees");
        assert_eq!(p.filter, sp.filter, "{n} fliter");
        assert_eq!(p.invention, sp.invention, "{n} invention");
        t.add("table rows vs spells.xml");
    }
}

#[test]
fn spells_match_recording() {
    let Ok(var) = std::env::var("M2_SPELLS_RECORDING") else { return };
    let db = m2_game::install::vfs().map(|vfs| SpellDb::load(&vfs));
    let mut t = Tally::default();
    let mut cd = Cooldowns::default();
    let mut table: HashMap<String, Spell> = HashMap::new();
    for path in var.split(';').filter(|p| !p.is_empty()) {
        let lines = common::read(path);
        let rows: Vec<&Value> = lines.iter().filter(|v| ev(v) == "spell").collect();
        let rec: Vec<Spell> = rows.iter().map(|v| spell(v)).collect();
        if let Some(db) = &db {
            if table.is_empty() {
                check_table(&rec, &rows, db, &mut t);
            }
        }
        for sp in rec {
            table.insert(sp.name.clone(), sp);
        }
        // Defence of each candidate at the cast (RPG vt+0x20(channel)).
        let mut def: HashMap<String, Option<f32>> = HashMap::new();
        let mut cast: Option<(&Value, Spell)> = None;
        for v in &lines {
            match ev(v) {
                "remain" => {
                    // The clock the cooldowns read is f32 seconds of the ms tick.
                    assert_eq!(game_seconds(v["t"].as_i64().unwrap()).to_bits(), u(&v["now"]), "now at {v}");
                    t.add("remain now = game_seconds(t)");
                }
                "cast" => {
                    let sp = table[s(&v["spell"])].clone();
                    def = arr(&v["cands"]).iter().map(|c| (s(&c["e"]).to_string(), c["def"].as_u64().map(|b| f32::from_bits(b as u32)))).collect();
                    let now = game_seconds(v["t"].as_i64().unwrap());
                    assert_eq!(cd.fraction(&sp, now).to_bits(), u(&v["frac0"]), "{} cooldown fraction before at {v}", sp.name);
                    cd.start(&sp, now);
                    assert_eq!(cd.fraction(&sp, now).to_bits(), u(&v["frac1"]), "{} cooldown fraction after", sp.name);
                    t.add("cooldown fraction before/after the start");
                    if sp.special {
                        let r = arr(&v["sp"]);
                        assert_eq!((cd.special.0.to_bits(), cd.special.1.to_bits()), (u(&r[0]), u(&r[1])), "{} special record", sp.name);
                        t.add("special shared record");
                    }
                    // No dependee building in the cost cache: multiplier 1.
                    if arr(&v["cache"]).is_empty() {
                        assert_eq!(f(&v["mult"]), 1.0, "{} multiplier", sp.name);
                        if let Some(db) = &db {
                            assert_eq!(db.cost_multiplier(None).to_bits(), u(&v["mult"]));
                        }
                        t.add("multiplier without a dependee building");
                    } else if let Some(db) = &db {
                        let pt = arr(&v["pt"]);
                        let (px, py) = (f(&pt[0]) as f64, f(&pt[1]) as f64);
                        let near = arr(&v["cache"])
                            .iter()
                            .map(|b| {
                                let b = arr(b);
                                let (dx, dy) = (px - f(&b[0]) as f64, py - f(&b[1]) as f64);
                                dx * dx + dy * dy
                            })
                            .fold(f64::MAX, f64::min);
                        assert_eq!(db.cost_multiplier(Some(near as f32)).to_bits(), u(&v["mult"]), "{} multiplier at d2 {near}", sp.name);
                        t.add("multiplier from the nearest dependee building");
                    }
                    cast = Some((v, sp));
                }
                "cast_end" => {
                    let (c, sp) = cast.take().expect("cast_end without cast");
                    if sp.percent > f32::EPSILON {
                        t.add("extortion casts (money not checked)");
                        continue;
                    }
                    let price = cast_price(&sp, f(&c["amult"]));
                    let m0 = f(&c["money0"]);
                    assert_eq!(st(m0 as f64 - price as f64).to_bits(), u(&v["money1"]), "{} paid {price} from {m0}", sp.name);
                    t.add("money after the cast = money - price");
                }
                "hchange" => {
                    let (Some(h0), Some(h1)) = (v["h0"].as_array(), v["h1"].as_array()) else {
                        t.add("health change on an entity without Health");
                        continue;
                    };
                    let e = s(&v["e"]);
                    let Some(d) = def.get(e) else {
                        t.add("health change on an entity not among the candidates");
                        continue;
                    };
                    let strength = f(&v["str"]);
                    let change = health_change(strength, *d);
                    let mut h = Health { value: f(&h0[0]), min: 0.0, max: f(&h0[1]), locked: false };
                    let old = h.value;
                    if (st(change as f64 + old as f64) as f64 - old as f64).abs() >= 1e-5 {
                        h.add(change);
                    }
                    assert_eq!(h.value.to_bits(), u(&h1[0]), "{} {strength} def {d:?}: {} -> {}", s(&v["n"]), old, f(&h1[0]));
                    t.add(if d.is_some() { "health change with an RPG defence" } else { "health change without RPG" });
                    if strength < 0.0 && h.value > 0.0 {
                        t.add("unclamped damage");
                    }
                }
                _ => {}
            }
        }
    }
    t.print("spells");
    assert!(t.get("cooldown fraction before/after the start") > 0, "no casts in the recording");
}
