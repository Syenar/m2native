//! Replays a tools/oracle/record_shop.js recording (hero purchases, hire
//! fees, research and service orders, potions, the kingdom income bonus
//! and daily income with it, building upgrade income) against
//! m2_game::{economy, items, targets::purchase}. Set M2_SHOP_RECORDING to
//! the jsonl file (several joined by `;`); without it the test does
//! nothing. With the install found (m2_game::install::vfs) the prices are
//! checked against shops.set, unit_decour.xml and inventions.graphml, and
//! the needs order against each hero's PurchaseManager.

mod common;

use common::{arr, ev, f, s, u, Tally};
use m2_game::buildings::hire::data::load_inventions;
use m2_game::economy::income::income_with_bonus;
use m2_game::economy::kingdom::Kingdom;
use m2_game::economy::prices::pay_order;
use m2_game::economy::trading::{CommodityKind, CommodityType, Shops};
use m2_game::economy::treasure::{Keeper, Treasure};
use m2_game::items::{potion_health, Decour};
use m2_game::targets::purchase::{Purchaser, NONE, TYPES};
use m2_sim::combat::Health;
use m2_sim::num::st;
use serde_json::Value;

fn tr(v: &Value) -> Treasure {
    let pr = u(&v["pr"]);
    Treasure { value: [f(&v["m"]), f(&v["w"])], present: [pr & 0xff != 0, pr >> 8 != 0] }
}

fn want(v: &Value) -> [u32; 2] {
    [u(&v["m"]), u(&v["w"])]
}

/// The commodity name an order was made for (its tag string).
fn tag(v: &Value) -> Option<&str> {
    v["tags"].as_array()?.first()?.as_array()?.get(1)?.as_str()
}

struct Data {
    shops: Shops,
    decour: Decour,
    inventions: m2_game::buildings::hire::research::InventionDb,
    purchasers: std::collections::HashMap<String, Purchaser>,
    /// Every non-zero `money` of a building upgrade slot in the defs.
    upgrade_money: Vec<u32>,
}

fn data() -> Option<Data> {
    let vfs = m2_game::install::vfs()?;
    let defs = m2_def::load_all(&vfs).expect("defs").defs;
    let upgrade_money = defs.iter().filter_map(|d| d.component("Upgrades").map(m2_game::buildings::upgrades::UpgradesDef::from_node)).flat_map(|u| u.slots.into_iter().map(|s| s.money.to_bits())).collect();
    let purchasers = defs.iter().filter_map(|d| Some((d.name.to_ascii_lowercase(), m2_game::targets::data::purchaser(d)?))).collect();
    Some(Data { shops: Shops::load(&vfs).expect("shops.set"), decour: Decour::load(&vfs).expect("decour"), inventions: load_inventions(&vfs).expect("inventions"), purchasers, upgrade_money })
}

/// Every price shops.set (or the item / invention definitions) gives the
/// commodity `name` of type `ty`, over all shops.
fn prices(d: &Data, ty: CommodityType, name: &str) -> Vec<f32> {
    let mut out = Vec::new();
    for shop in &d.shops.shops {
        for c in shop.list(ty) {
            if !c.name.eq_ignore_ascii_case(name) && !c.marked_name.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(name)) {
                continue;
            }
            match &c.kind {
                CommodityKind::Weapon { weapon, .. } => out.extend(d.decour.weapon(weapon.rsplit('/').next().unwrap_or(weapon)).map(|w| w.cost)),
                CommodityKind::Armour { armour, .. } => {
                    if let Some((class, g)) = armour.rsplit_once('/') {
                        out.extend(g.trim().parse().ok().and_then(|g| d.decour.armour(class, g)).map(|a| a.cost));
                    }
                }
                CommodityKind::Invention { invention, .. } => out.extend(d.inventions.find(invention).map(|i| d.inventions.items[i].price)),
                _ => out.push(c.money()),
            }
        }
    }
    out
}

#[test]
fn shop_matches_recording() {
    let Ok(var) = std::env::var("M2_SHOP_RECORDING") else { return };
    let data = data();
    let mut t = Tally::default();
    for path in var.split(';').filter(|p| !p.is_empty()) {
        for (ln, v) in common::read(path).iter().enumerate() {
            let line = ln + 1;
            match ev(v) {
                "order" => {
                    let Some(pv) = v.get("payer") else {
                        t.add("order: payment not logged");
                        continue;
                    };
                    let ty = CommodityType::ALL[u(&v["ty"]) as usize];
                    let mut payer = tr(pv);
                    let price = tr(&v["price"]);
                    let mut acc = v.get("acc").map(tr);
                    // The fifth argument: the buying entity, or null for the
                    // kingdom's own orders (logged since the buyer fix; the
                    // first lines of the first run only had it for heroes).
                    let buyer = match v.get("buyer").and_then(Value::as_str) {
                        Some(b) => b != "0x0",
                        None => {
                            t.add("order: buyer not logged (credit taken from the record)");
                            v.get("acc").is_some()
                        }
                    };
                    pay_order(&mut payer, &price, buyer, acc.as_mut().map(|a| a as &mut dyn Keeper)).expect("recorded orders were paid");
                    assert_eq!(payer.value.map(f32::to_bits), want(&v["payer1"]), "{path}:{line}: payer after ({v})");
                    match &acc {
                        Some(a) => {
                            assert!(buyer, "{path}:{line}: credit without a buyer ({v})");
                            assert_eq!(a.value.map(f32::to_bits), want(&v["acc1"]), "{path}:{line}: seller account after ({v})");
                        }
                        None => assert!(!buyer, "{path}:{line}: a buyer but no seller credit ({v})"),
                    }
                    if let (Some(d), Some(name)) = (&data, tag(v)) {
                        let ps = prices(d, ty, name);
                        assert!(ps.iter().any(|p| p.to_bits() == price.value[0].to_bits()), "{path}:{line}: {ty:?} {name} costs {} in the game, the data gives {ps:?}", price.value[0]);
                    }
                    t.add(match ty {
                        CommodityType::Units => "order: hero hire fee",
                        CommodityType::Inventions => "order: research",
                        CommodityType::Potions => "purchase: potion",
                        CommodityType::Weapon => "purchase: weapon",
                        CommodityType::Armour => "purchase: armour",
                        CommodityType::Actions => "purchase: action",
                        CommodityType::Artefact => "purchase: artefact",
                        CommodityType::Enchant => "purchase: enchant",
                        CommodityType::Elixir => "purchase: elixir",
                        CommodityType::Rest => "order: rest",
                        _ => "order: other",
                    });
                }
                "needs" => {
                    let pairs: Vec<(u32, usize)> = arr(&v["pairs"]).iter().map(|p| (u(&p[0]), u(&p[1]) as usize)).collect();
                    let Some(p) = data.as_ref().and_then(|d| d.purchasers.get(&s(&v["hname"]).to_ascii_lowercase())) else {
                        t.add("needs: no purchaser data");
                        continue;
                    };
                    // The input of the stable sort is the 20 types in index
                    // order, limited types as (0, NONE). Rebuild it from the
                    // recorded output and sort it again with the port's rule.
                    assert_eq!(pairs.len(), TYPES, "{path}:{line}: {v}");
                    let mut input: Vec<(u32, usize)> = Vec::new();
                    let mut nones = pairs.iter().filter(|q| q.1 == NONE).count();
                    for ty in 0..TYPES {
                        match pairs.iter().find(|q| q.1 == ty) {
                            Some(q) => input.push(*q),
                            None => {
                                assert!(nones > 0, "{path}:{line}: type {ty} missing ({v})");
                                nones -= 1;
                                input.push((0, NONE));
                            }
                        }
                    }
                    let sorted = p.sort_needs(input.iter().map(|q| (f32::from_bits(q.0), q.1)).collect());
                    let got: Vec<(u32, usize)> = sorted.iter().map(|q| (q.0.to_bits(), q.1)).collect();
                    assert_eq!(got, pairs, "{path}:{line}: needs order of {} ({v})", v["hname"]);
                    t.add("needs: order");
                }
                "potion" => {
                    let Some(set) = v.get("set") else {
                        t.add("potion: no set call");
                        continue;
                    };
                    let (cur, max) = (f(&set["cur0"]), f(&set["max"]));
                    let arg = potion_health(cur, max, f(&v["eff"]));
                    assert_eq!(arg.to_bits(), u(&set["arg"]), "{path}:{line}: potion value ({v})");
                    if s(&v["kind"]) == "health" {
                        let mut h = Health { value: cur, min: f(&set["min"]), max, locked: false };
                        h.set_value(arg, false);
                        assert_eq!(h.value.to_bits(), u(&set["cur1"]), "{path}:{line}: health after ({v})");
                        t.add("potion: health");
                    } else {
                        assert_eq!(arg.clamp(f(&set["min"]), max).to_bits(), u(&set["cur1"]), "{path}:{line}: mana after ({v})");
                        t.add("potion: mana");
                    }
                }
                "bonus" => {
                    let mut k = Kingdom::new("k", true);
                    k.set_income_bonus(f(&v["a1"]), f(&v["a2"]), u(&v["now"]) as i64);
                    assert_eq!((k.bonus_deadline as u32, k.bonus_percent.to_bits()), (u(&v["b1"]["dl"]), u(&v["b1"]["pc"])), "{path}:{line}: {v}");
                    t.add("bonus: set");
                }
                "incb" => {
                    let Some(adds) = v["adds"].as_array() else {
                        t.add("income: adds not logged");
                        continue;
                    };
                    if adds.is_empty() {
                        t.add("income: nothing paid");
                        continue;
                    }
                    let pct = match v.get("b0") {
                        Some(b0) => {
                            let mut k = Kingdom::new("k", true);
                            k.bonus_deadline = u(&b0["dl"]) as i64;
                            k.bonus_percent = f(&b0["pc"]);
                            let pct = k.income_bonus(u(&v["now"]) as i64);
                            assert_eq!((k.bonus_deadline as u32, k.bonus_percent.to_bits()), (u(&v["b1"]["dl"]), u(&v["b1"]["pc"])), "{path}:{line}: bonus fields after ({v})");
                            pct
                        }
                        None => 0.0,
                    };
                    // The first Add of each kind (the castle's Kingdom::Add
                    // calls the base Add again inside).
                    let first = |kind: u32| adds.iter().find(|a| u(&a[1]) == kind).map(|a| u(&a[2]));
                    let money = st(income_with_bonus(f(&v["m"]), pct));
                    assert_eq!(first(0), Some(money.to_bits()), "{path}:{line}: money with bonus {pct} ({v})");
                    assert_eq!(first(1), Some(u(&v["w"])), "{path}:{line}: wood ({v})");
                    t.add(if pct != 0.0 { "income: with bonus" } else { "income: no bonus" });
                }
                "upg" => {
                    // Generator per-day add 0x724880(kind, f32 amount):
                    // f32(per_day[kind] + amount); the upgrade slot's money.
                    let a = arr(&v["args"]);
                    assert_eq!(u(&a[0]), 0, "{path}:{line}: money kind ({v})");
                    let add = f(&a[1]);
                    if let Some(d) = &data {
                        assert!(d.upgrade_money.contains(&add.to_bits()), "{path}:{line}: {add} is no upgrade slot's money ({v})");
                    }
                    assert_eq!(st(f(&v["m"]) as f64 + add as f64).to_bits(), u(&v["m1"]), "{path}:{line}: {v}");
                    assert_eq!(u(&v["w1"]), u(&v["w"]), "{path}:{line}: wood unchanged ({v})");
                    t.add("upgrade: per-day add");
                }
                _ => {}
            }
        }
    }
    t.print("shop");
}
