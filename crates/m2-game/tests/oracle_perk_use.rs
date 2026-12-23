//! Replays a tools/oracle/record_items.js recording (caravan income, elixir
//! drinking, artefact and enchant activation, weapon perks on hits)
//! against m2_game::{items, behaviour}. Set M2_ITEMS_RECORDING to the
//! jsonl file (several joined by `;`); without it, or without the install,
//! the test does nothing.
//!
//! * `caravan` (0x4e8d70): the money given is, to the bit, the
//!   `set/caravans.set` money for `f32(sqrt(dx² + dy²))` from the caravan
//!   to the first market / castle the game accepted
//!   (`behaviour::data::caravan_income`); a market is preferred.
//! * `elixir` (Use 0x64e0e0): the perk added is the one `unit_elixirs.xml`
//!   gives an elixir of that type (`items::PerkItems`); drunk at a task
//!   start (Task::Start 0x426bf0 calls OnStart) it is the speed elixir
//!   (type 6), from the type-list helper 0x4b3fe0 one of the reflex types
//!   (`ELIXIRS_PERIODIC`, `ELIXIRS_ON_HIT`, `ELIXIRS_MAGIC_THREAT`).
//! * `weapon_perks` (0x4a2010): every weapon perk is appended once to each
//!   effect set of the hit.
//! * `artefact` / `enchant` (Activate 0x64d380 / 0x4f95d0): the item's perk
//!   is the data's, and the perk added (PerkExt::Add 0x66dfc0) is it (none
//!   for help, buff and attack enchants).

mod common;

use common::{ev, s, u, Tally};
use m2_game::behaviour::data::{caravan_income, parse_caravans};
use m2_game::behaviour::ids::{ELIXIRS_MAGIC_THREAT, ELIXIRS_ON_HIT, ELIXIRS_PERIODIC};
use m2_game::items::{Item, PerkItems, ENCHANT_STATIC};
use serde_json::Value;

fn hexu(v: &Value) -> u32 {
    v.as_str().and_then(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok()).unwrap_or(0)
}

#[test]
fn perk_use_matches_recording() {
    let Ok(var) = std::env::var("M2_ITEMS_RECORDING") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let table = parse_caravans(&vfs.read("set/caravans.set").expect("caravans.set")).expect("caravans");
    let items = PerkItems::load(&vfs);
    let reflex: Vec<u8> = ELIXIRS_PERIODIC.iter().chain(ELIXIRS_ON_HIT.iter()).chain(ELIXIRS_MAGIC_THREAT.iter()).map(|t| *t as u8).collect();
    let mut t = Tally::default();
    for path in var.split(';') {
        let text = std::fs::read_to_string(path).expect("recording");
        for (line, l) in text.lines().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            let at = format!("{path}:{}", line + 1);
            match ev(&v) {
                "caravan" => {
                    let Some(money) = v["money"].as_u64() else { continue };
                    let picks = v["picks"].as_array().cloned().unwrap_or_default();
                    let (cx, cy) = (f32::from_bits(u(&v["x"])), f32::from_bits(u(&v["y"])));
                    let want = match picks.first() {
                        Some(p) => {
                            if picks.iter().any(|p| s(&p["tag"]) == "market") {
                                assert_eq!(s(&p["tag"]), "market", "{at}: a market is taken first ({v})");
                            }
                            let (bx, by) = (f32::from_bits(u(&p["x"])), f32::from_bits(u(&p["y"])));
                            let (dx, dy) = (bx as f64 - cx as f64, by as f64 - cy as f64);
                            let d = (dx * dx + dy * dy).sqrt() as f32;
                            caravan_income(&table, d)
                        }
                        None => 0.0,
                    };
                    assert_eq!(money as u32, want.to_bits(), "{at}: caravan money {} vs {want} ({v})", f32::from_bits(money as u32));
                    t.add(if picks.is_empty() { "caravan: no target, 0" } else { "caravan: money matches" });
                }
                "elixir" => {
                    let (ty, perk) = (u(&v["ty"]) as u8, s(&v["perk"]));
                    assert!(items.elixirs.iter().any(|e| e.1 == ty && e.2.eq_ignore_ascii_case(perk)), "{at}: elixir type {ty} perk {perk} not in the data");
                    assert!(v["perks"].as_array().is_some_and(|p| p.iter().any(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(perk)))), "{at}: perk not added ({v})");
                    let from = hexu(&v["from"]);
                    if from == 0x426d88 {
                        assert_eq!(ty, 6, "{at}: a task start drinks the speed elixir");
                        t.add("elixir: speed at a task start");
                    } else if (0x4b3fe0..0x4b407c).contains(&from) {
                        assert!(reflex.contains(&ty), "{at}: type {ty} from the reflex helper");
                        t.add("elixir: reflex type");
                    } else {
                        t.add("elixir: other caller");
                    }
                }
                "artefact" | "enchant" => {
                    let (name, perk) = (s(&v["name"]), s(&v["perk"]));
                    let it = items.item(name);
                    let data_perk = match &it {
                        Some(Item::Artefact { perk, .. }) | Some(Item::Enchant { perk, .. }) => perk.clone(),
                        _ => panic!("{at}: {name} unknown to PerkItems"),
                    };
                    assert!(data_perk.eq_ignore_ascii_case(perk), "{at}: {name}: perk {perk} vs data {data_perk}");
                    let added: Vec<&str> = v["perks"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                    let carried = match &it {
                        Some(Item::Artefact { .. }) => true,
                        Some(Item::Enchant { kind, .. }) => *kind == ENCHANT_STATIC,
                        _ => false,
                    };
                    if carried {
                        assert!(added.iter().any(|a| a.eq_ignore_ascii_case(perk)), "{at}: {name} adds its perk ({v})");
                    } else {
                        assert!(added.is_empty(), "{at}: {name} adds no owner perk ({v})");
                    }
                    t.add(if ev(&v) == "artefact" { "artefact: perk on" } else { "enchant: perk as typed" });
                }
                "weapon_perks" => {
                    // [set count, total effects] before and after: each weapon
                    // perk is appended to every set of the hit.
                    let n = |k: &str, i: usize| v[k][i].as_u64().unwrap_or(0);
                    let perks = v["perks"].as_array().map_or(0, |a| a.len()) as u64;
                    assert_eq!(n("n0", 0), n("n1", 0), "{at}: set count changed");
                    assert_eq!(n("n1", 1) - n("n0", 1), perks * n("n0", 0), "{at}: effects added ({v})");
                    t.add("weapon perks: one effect per set and perk");
                }
                _ => {}
            }
        }
    }
    t.print("perk use");
}
