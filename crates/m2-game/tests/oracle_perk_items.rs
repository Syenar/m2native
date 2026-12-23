//! Replays the hero purchase choices of a tools/oracle/record_shop.js
//! recording against the perk-item model (m2_game::items::PerkItems, the
//! action `Units` lists). Set M2_SHOP_RECORDING to the jsonl file (several
//! joined by `;`); without it, or without the install, the test does
//! nothing.
//!
//! For every `choose` the game made (0x4fbf00, `ok` 1) of type Actions
//! (11), Artefact (13) or Enchant (14) the selling building must offer
//! something of that type that the port can turn into an item (an
//! artefact or enchant of unit_artefacts.xml / unit_enchants.xml), or for
//! an action, one whose `Units` names the buying hero (0x70c7b0 /
//! 0x70f500). Every item the game put into an inventory with the
//! Artefact (0x8ad5b4), Enchant (0x89204c) or Elixir (0x8ad88c) vtable is
//! counted.

mod common;

use common::{ev, s, u, Tally};
use m2_game::combat::ActionsDb;
use m2_game::economy::trading::{CommodityKind, CommodityType, Shops};
use m2_game::items::{Item, PerkItems};
use serde_json::Value;

#[test]
fn perk_item_choices_match_recording() {
    let Ok(var) = std::env::var("M2_SHOP_RECORDING") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let shops = Shops::load(&vfs).expect("shops.set");
    let items = PerkItems::load(&vfs);
    let actions = ActionsDb::load(&vfs).expect("actions");
    let mut t = Tally::default();
    for path in var.split(';') {
        let text = std::fs::read_to_string(path).expect("recording");
        for (line, l) in text.lines().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            match ev(&v) {
                "choose" if u(&v["ok"]) == 1 => {
                    let (hero, shop, ty) = (s(&v["hname"]), s(&v["sname"]), u(&v["ty"]));
                    let lists: Vec<_> = shops.shops.iter().filter(|x| x.entity_id.eq_ignore_ascii_case(shop)).collect();
                    match ty {
                        11 => {
                            let ok = lists.iter().flat_map(|x| x.list(CommodityType::Actions)).any(|c| match &c.kind {
                                CommodityKind::Action { action, .. } => actions.actions.get(&action.to_ascii_lowercase()).is_some_and(|a| a.units.iter().any(|n| n.eq_ignore_ascii_case(hero))),
                                _ => false,
                            });
                            assert!(ok, "{path}:{}: {hero} bought an action at {shop}, none of its actions lists the hero", line + 1);
                            t.add("action choices");
                        }
                        13 | 14 => {
                            let ct = if ty == 13 { CommodityType::Artefact } else { CommodityType::Enchant };
                            let made: Vec<Item> = lists
                                .iter()
                                .flat_map(|x| x.list(ct))
                                .filter_map(|c| match &c.kind {
                                    CommodityKind::Artefact { artefact: n, .. } | CommodityKind::Enchant { enchant: n, .. } => items.item(n),
                                    _ => None,
                                })
                                .collect();
                            assert!(!made.is_empty(), "{path}:{}: {hero} bought type {ty} at {shop}, the port has no such item there", line + 1);
                            assert!(made.iter().all(|i| matches!((ty, i), (13, Item::Artefact { .. }) | (14, Item::Enchant { .. }))), "{path}:{}: {made:?}", line + 1);
                            t.add(if ty == 13 { "artefact choices" } else { "enchant choices" });
                        }
                        _ => {}
                    }
                }
                "additem" => match u(&v["ivt"]) {
                    0x8ad5b4 => t.add("artefacts added"),
                    0x89204c => t.add("enchants added"),
                    0x8ad88c => t.add("elixirs added"),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    t.print("perk items");
}
