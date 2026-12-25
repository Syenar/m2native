//! Writing a save the original game loads (docs/saves.md §7.8).
//!
//! The three scene layers start from a [`Template`]: the original save the
//! world was loaded from, or the map folder's `map` and `.mi` (a mission
//! start). The template's text is kept byte for byte and only what the
//! world holds differently is edited ([`m2_origsave::edit`]):
//!
//! * map layer: `{"quant_control" {quant N}}` (eQuantControl, scene.dll
//!   0x100ca1a0 reads it back);
//! * mission layer: units and buildings the world removed (and the
//!   entities linked under them, their extenders and links, and the
//!   `{unit id}` / `{guildentity id}` lines naming them) are dropped; the
//!   rest get position, health (`value_new {max} {current}`, Health
//!   0x56d2e0), level and experience (Level 0x56a9e0), purse
//!   (`personalcashcard {treasurekeeper "money" N}`), home and items;
//!   units the world added are written as an entity with nationality,
//!   level and health and an extenders block with home, purse and items
//!   (the parts a prototype has are left to the game); kingdom treasuries,
//!   the day counter, quest `launched` and `state`;
//! * state layer: camera, `game_statistic`, the triggers that are on, and
//!   the script threads that stand where a thread of the template stood
//!   (the game's compiled node numbers are only known from such a thread).

use std::collections::{BTreeMap, BTreeSet};

use m2_game::items::{BottleKind, Item};
use m2_origsave::edit::{fmt_f, parse_int, Edits, Span, Tree};
use m2_origsave::{OrigFiles, OrigInfo};

use super::origsave::Template;
use m2_game::economy::trading::{CommodityKind, CommodityType};
use super::{Id, Kind, World};

/// What the caller adds: the view, the statistics and the thumbnail.
pub struct Extra<'a> {
    pub name: String,
    /// 1 quick, 2 named.
    pub method: i64,
    pub systime: [u32; 6],
    /// Camera target x, y, distance and yaw.
    pub camera: Option<[f32; 4]>,
    pub stats: &'a [crate::stats::KingdomStats],
    /// `sshot.dds` bytes.
    pub sshot: Vec<u8>,
}

/// The parts of a building put up in play.
struct Parts {
    places: Vec<(String, String)>,
    unlinked: Vec<String>,
    stamp: Option<String>,
    scale: f32,
}

/// Trade orders the mission layer wrote, for the state layer's
/// `production_manager`.
#[derive(Default)]
struct Orders {
    sellers: BTreeSet<Id>,
    list: Vec<SellerOrder>,
}

struct SellerOrder {
    seller: Id,
    ty: &'static str,
    name: String,
    id: String,
    started: bool,
    payer: String,
}

/// The files and what could not be written.
pub struct Written {
    pub files: OrigFiles,
    pub notes: Vec<String>,
}

fn hex(id: Id) -> String {
    format!("{id:#x}")
}

fn q(s: &str) -> String {
    format!("\"{s}\"")
}

/// The template of a mission start: the map folder's `map` and `.mi`, and
/// the units and buildings a world loaded from them holds.
pub fn template_of_map(w: &World) -> anyhow::Result<Template> {
    let mi = super::mission_file(&w.vfs, &w.dir);
    let map = w.vfs.read(&format!("{}/map", w.dir))?;
    let mission = w.vfs.read(&mi)?;
    let fresh = World::load(w.vfs.clone(), &w.dir, w.water, w.seed)?;
    let name = mi.rsplit('/').next().unwrap_or("").trim_end_matches(".mi").to_owned();
    Ok(Template {
        info: OrigInfo { origin: crate::missions::location(&w.dir, &name), ..Default::default() },
        texts: [map, mission, Vec::new()],
        tracked: fresh.ents.keys().copied().collect(),
        threads: Vec::new(),
        at_load: Template::snapshot(&fresh),
        autofog: fresh.script.autofog_closed.clone(),
        loaded_ms: 0,
    })
}

/// Replace a child `{key ...}` of `s` by `text`, or add it before `s`'s
/// closing brace.
fn set_child(ed: &mut Edits, s: &Span, key: &str, text: String, indent: &str) {
    match s.child(key) {
        Some(c) => ed.replace(c, text),
        None => ed.append_child(s, format!("\t{text}\r\n{indent}")),
    }
}

/// `"money" N` in a span's text: the number after it replaced.
fn money_text(src: &[u8], s: &Span, v: f32) -> Option<Vec<u8>> {
    let t = &src[s.start..=s.end];
    let key = b"\"money\"";
    let p = t.windows(key.len()).position(|w| w == key)? + key.len();
    let mut a = p;
    while a < t.len() && matches!(t[a], b' ' | b'\t' | b'\r' | b'\n') {
        a += 1;
    }
    let mut b = a;
    while b < t.len() && !matches!(t[b], b' ' | b'\t' | b'\r' | b'\n' | b'}' | b'{') {
        b += 1;
    }
    let mut out = t[..a].to_vec();
    out.extend_from_slice(fmt_f(v as f64).as_bytes());
    out.extend_from_slice(&t[b..]);
    Some(out)
}

/// The number after `"money"` in a span's text.
fn money_of(src: &[u8], s: &Span) -> Option<f32> {
    let t = std::str::from_utf8(&src[s.start..=s.end]).ok()?;
    let p = t.find("\"money\"")? + 7;
    t[p..].split(|c: char| c.is_whitespace() || c == '}' || c == '{').find(|w| !w.is_empty())?.parse().ok()
}

/// An item as its writer lays it out (see `origsave::item_of`).
fn item_text(owner: Id, it: &Item) -> String {
    let base = |head: &str| format!("{{{head} {{owner {}}}\r\n\t\t\t\t\t\t{{active 1}}\r\n\t\t\t\t\t\t{{editorname \"\"}}\r\n\t\t\t\t\t}}", hex(owner));
    match it {
        Item::Weapon(n) => format!("{{\"Weapon\"\r\n\t\t\t\t{}\r\n\t\t\t\t{{weapon_name {}}}\r\n\t\t\t}}", base("w_base"), q(n)),
        Item::Armour { class, grade } => format!("{{\"Armour\"\r\n\t\t\t\t{{type {} {grade}}}\r\n\t\t\t\t{}\r\n\t\t\t}}", q(class), base("inventoryitem")),
        Item::Bottle { kind, effect, cost, .. } => {
            let head = if *kind == BottleKind::HealthPotion { "HealthPotion" } else { "ManaPotion" };
            format!(
                "{{\"{head}\"\r\n\t\t\t\t{{bottle_base {}\r\n\t\t\t\t\t{{cost \"money\" {}}}\r\n\t\t\t\t}}\r\n\t\t\t\t{{effect {}}}\r\n\t\t\t}}",
                base("inventory_base"),
                fmt_f(*cost as f64),
                fmt_f(*effect as f64)
            )
        }
        Item::Elixir { kind, perk, .. } => format!(
            "{{\"Elixir\"\r\n\t\t\t\t{{bottle_base {}\r\n\t\t\t\t}}\r\n\t\t\t\t{{perk {}}}\r\n\t\t\t\t{{type {}}}\r\n\t\t\t}}",
            base("inventory_base"),
            q(perk),
            q(m2_game::items::ELIXIR_TYPES.get(*kind as usize).copied().unwrap_or("wisdom"))
        ),
        Item::Artefact { name, perk } => format!("{{\"Artefact\"\r\n\t\t\t\t{}\r\n\t\t\t\t{{name {}}}\r\n\t\t\t\t{{perk {}}}\r\n\t\t\t}}", base("base_inventory"), q(name), q(perk)),
        Item::Enchant { name, kind, perk } => {
            let t = match *kind {
                5 => "enchant_help",
                6 => "enchant_buff",
                7 => "enchant_attack",
                _ => "enchant_static",
            };
            format!("{{\"Enchant\"\r\n\t\t\t\t{}\r\n\t\t\t\t{{name {}}}\r\n\t\t\t\t{{perk {}}}\r\n\t\t\t\t{{type {}}}\r\n\t\t\t}}", base("base_inventory"), q(name), q(perk), q(t))
        }
    }
}

/// A building's `"laboratory"` block (Laboratory store: one
/// `{inventedinvention "X"}` per invented entry, in order) [O, save1].
fn laboratory_text(list: &[String]) -> String {
    let mut s = "{\"laboratory\"".to_string();
    for i in list {
        s += &format!("\r\n\t\t{{inventedinvention {}}}", q(i));
    }
    s + "\r\n\t}"
}

fn allitems_text(owner: Id, items: &[Item]) -> String {
    let mut s = String::from("{allitems");
    for it in items {
        s += "\r\n\t\t\t";
        s += &item_text(owner, it);
    }
    s += "\r\n\t\t}";
    s
}

impl World {
    /// The files of a save the original game loads, from `tpl`.
    pub fn to_original(&self, tpl: &Template, x: &Extra) -> Written {
        let mut notes = Vec::new();
        let map = self.write_map_layer(&tpl.texts[0]);
        let orders = std::cell::RefCell::new(Orders::default());
        let (mission, removed) = self.write_mission_layer(tpl, &mut notes, &orders);
        let state = self.write_state_layer(tpl, x, &mut notes, &orders.into_inner());
        let _ = removed;
        let fog = (0..self.kingdoms.list.len())
            .map(|k| {
                let m = self.fog.as_ref().and_then(|f| f.map(k));
                let n = m2_origsave::fogmap::CELLS;
                (0..n * n).map(|i| m.map(|m| m.is_set(i / n, i % n) as u8).unwrap_or(0)).collect()
            })
            .collect();
        let info = OrigInfo {
            name: x.name.clone(),
            campaign_id: if tpl.info.campaign_id.is_empty() { "{00000000 00000000 00000000 00000000}".into() } else { tpl.info.campaign_id.clone() },
            origin: tpl.info.origin.clone(),
            savemethod: x.method,
            systime: x.systime,
            day: self.days.day as i64,
        };
        Written { files: OrigFiles { info, map, mission, state, fog, sshot: x.sshot.clone() }, notes }
    }

    fn write_map_layer(&self, src: &[u8]) -> Vec<u8> {
        let tree = Tree::parse(src);
        let mut ed = Edits::default();
        let speed = if (self.clock.speed - 1.0).abs() > 1e-6 { format!("\r\n\t{{speed {}}}", fmt_f(self.clock.speed as f64)) } else { String::new() };
        let quant = format!("{{\"quant_control\"\r\n\t{{quant {}}}{speed}\r\n}}", self.clock.time_ms);
        match tree.nodes.iter().find(|n| n.head.eq_ignore_ascii_case("quant_control")) {
            Some(n) => ed.replace(n, quant),
            None => {
                // After the land block, as the game writes it.
                let at = tree.nodes.iter().find(|n| n.head == "land").map(|n| n.end + 1).unwrap_or(0);
                ed.insert(at, format!("\r\n{quant}"));
            }
        }
        ed.apply(src)
    }

    fn write_mission_layer(&self, tpl: &Template, notes: &mut Vec<String>, orders: &std::cell::RefCell<Orders>) -> (Vec<u8>, BTreeSet<Id>) {
        let src = &tpl.texts[1];
        let tree = Tree::parse(src);
        let mut ents: BTreeMap<Id, &Span> = BTreeMap::new();
        let mut exts: BTreeMap<Id, &Span> = BTreeMap::new();
        let mut links: Vec<(Id, Id, &Span)> = Vec::new();
        for n in &tree.nodes {
            match n.head.as_str() {
                "entity" => {
                    if let Some(id) = n.int(1) {
                        ents.insert(id as Id, n);
                    }
                }
                "extenders" => {
                    if let Some(id) = n.int(0) {
                        exts.insert(id as Id, n);
                    }
                }
                "link" => {
                    if let (Some(c), Some(p)) = (n.int(0), n.children.first().and_then(|p| p.head.as_str().pipe_int())) {
                        links.push((c as Id, p as Id, n));
                    }
                }
                _ => {}
            }
        }
        // Removed in play: tracked, and gone or dead; then what hangs under them.
        let gone = |id: &Id| tpl.at_load.get(id).map_or(true, |b| b.alive) && self.ents.get(id).map_or(true, |e| !e.alive && e.kind == Kind::Unit);
        let mut removed: BTreeSet<Id> = tpl.tracked.iter().copied().filter(|id| ents.contains_key(id) && gone(id)).collect();
        // A building's pieces name it (`buildingpiece {ownerbuilding id}`):
        // the game stops loading at a piece whose building is missing
        // ("Building piece ...: missing owner building!", BuildingPiece
        // load 0x540880) [S: a save without a destroyed guild_hunter but
        // with its pieces ends the game].
        let pieces: Vec<(Id, Id)> = exts
            .iter()
            .filter_map(|(id, x)| x.child("buildingpiece").and_then(|b| b.child("ownerbuilding")).and_then(|o| o.int(0)).map(|o| (*id, o as Id)))
            .collect();
        loop {
            let mut more: Vec<Id> = links.iter().filter(|(c, p, _)| removed.contains(p) && !removed.contains(c)).map(|l| l.0).collect();
            more.extend(pieces.iter().filter(|(c, o)| removed.contains(o) && !removed.contains(c)).map(|p| p.0));
            more.sort_unstable();
            more.dedup();
            if more.is_empty() {
                break;
            }
            removed.extend(more);
        }
        let mut ed = Edits::default();
        for id in &removed {
            if let Some(s) = ents.get(id) {
                ed.remove(s, src);
            }
            if let Some(s) = exts.get(id) {
                ed.remove(s, src);
            }
        }
        for (c, p, s) in &links {
            if removed.contains(c) || removed.contains(p) {
                ed.remove(s, src);
            }
        }
        // Lines naming removed units (a home's `{unit id}`, a guild's
        // `{guildentity id}`) in the blocks that stay.
        fn drop_refs(s: &Span, removed: &BTreeSet<Id>, src: &[u8], ed: &mut Edits) {
            for c in &s.children {
                if matches!(c.head.as_str(), "unit" | "guildentity") && c.children.is_empty() && c.values.len() == 1 && c.int(0).is_some_and(|v| removed.contains(&(v as Id))) {
                    ed.remove(c, src);
                } else {
                    drop_refs(c, removed, src, ed);
                }
            }
        }
        for (id, s) in &exts {
            if !removed.contains(id) {
                drop_refs(s, &removed, src, &mut ed);
            }
        }

        // The entities the world holds.
        let mut new_homes: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        let mut added = Vec::new();
        for e in self.ents.values() {
            if removed.contains(&e.id) || (!e.alive && e.kind == Kind::Unit) {
                continue;
            }
            match ents.get(&e.id) {
                Some(s) => {
                    let base = tpl.at_load.get(&e.id);
                    // Dying in the template (a body the game still shows):
                    // as it was.
                    if base.is_some_and(|b| !b.alive) {
                        continue;
                    }
                    if e.kind == Kind::Unit {
                        if let Some(p) = s.child("position") {
                            ed.replace(p, format!("{{position {} {}}}", fmt_f(e.pos.x as f64), fmt_f(e.pos.y as f64)));
                        }
                    }
                    let same = |f: fn(&super::origsave::AtLoad) -> f32, v: f32| base.is_some_and(|b| f(b) == v);
                    let max = (!same(|b| b.max_hp, e.max_hp)).then(|| format!("{{max {}}}", fmt_f(e.max_hp as f64)));
                    let cur = (e.hp < e.max_hp).then(|| format!("{{current {}}}", fmt_f(e.hp.max(0.0) as f64)));
                    match s.child("health").and_then(|h| h.child("value_new")) {
                        Some(v) => {
                            if let Some(m) = v.child("max") {
                                ed.replace(m, format!("{{max {}}}", fmt_f(e.max_hp as f64)));
                            } else if let Some(m) = max {
                                ed.append_child(v, format!("\t{m}\r\n\t\t"));
                            }
                            match (v.child("current"), cur) {
                                (Some(c), Some(t)) => ed.replace(c, t),
                                (Some(c), None) => ed.remove(c, src),
                                (None, Some(t)) => ed.append_child(v, format!("\t{t}\r\n\t\t")),
                                (None, None) => {}
                            }
                        }
                        None if max.is_some() || cur.is_some() => ed.append_child(s, format!("\t{}\r\n", health_text(e.max_hp, e.hp))),
                        None => {}
                    }
                    // A task the unit changed in play: left out, so the
                    // game's behaviour picks one on its next update
                    // (Store 0x4b5c20 writes `current_task` only when there
                    // is one).
                    if let Some(ct) = s.child("behaviour").and_then(|b| b.child("current_task")) {
                        if base.is_some_and(|b| b.task != super::origsave::task_of(e)) {
                            ed.remove(ct, src);
                        }
                    }
                    if e.is_unit() {
                        let lv = &e.fighter.level;
                        let lvl = (!base.is_some_and(|b| b.level == lv.level)).then(|| format!("{{currentlevel {}}}", lv.level));
                        let exp = (!same(|b| b.exp, lv.exp)).then(|| format!("{{currentexperience {}}}", fmt_f(lv.exp as f64)));
                        match s.child("level") {
                            Some(l) => {
                                for (k, v, t) in [("currentlevel", lvl, format!("{{currentlevel {}}}", lv.level)), ("currentexperience", exp, format!("{{currentexperience {}}}", fmt_f(lv.exp as f64)))] {
                                    match l.child(k) {
                                        Some(c) => ed.replace(c, t),
                                        None => {
                                            if let Some(v) = v {
                                                ed.append_child(l, format!("\t{v}\r\n\t"));
                                            }
                                        }
                                    }
                                }
                            }
                            None if lvl.is_some() || exp.is_some() => ed.append_child(s, format!("\t{}\r\n", level_text(e))),
                            None => {}
                        }
                    }
                    // EmotionsManager Store 0x4ed930: `{".emotiocons" {emotion
                    // "name"}}` as the entity's last block, left out when
                    // the emotion is empty (quick save of run 31532) [O][R].
                    if let Some(em) = e.unit.as_ref().and_then(|u| u.emotions.as_ref()) {
                        match (s.child(".emotiocons"), emotion_text(em)) {
                            (Some(b), Some(t)) => ed.replace(b, t),
                            (Some(b), None) => ed.remove(b, src),
                            (None, Some(t)) => ed.append_child(s, format!("\t{t}\r\n")),
                            (None, None) => {}
                        }
                    }
                    if let Some(x) = exts.get(&e.id) {
                        self.patch_extenders(&mut ed, src, x, e, base, &tpl.at_load);
                        self.patch_seller(&mut ed, src, x, e, &mut orders.borrow_mut(), self.now() - tpl.loaded_ms);
                    }
                }
                None => {
                    // A spawner object the port puts down for a script
                    // spawn has no kingdom: the game keeps its own.
                    if e.def.spawner.is_some() || e.def.name == "null_spawner" || (e.kind == Kind::Building && e.kingdom.is_none()) {
                        continue;
                    }
                    if let Some(h) = e.home {
                        new_homes.entry(h).or_default().push(e.id);
                    }
                    added.push(e);
                }
            }
        }
        // A new unit's home lists it.
        for (h, units) in &new_homes {
            let Some(x) = exts.get(h) else { continue };
            let lines: String = units.iter().map(|u| format!("\t\t{{unit {}}}\r\n", hex(*u))).collect();
            match x.child("home") {
                Some(home) => ed.append_child(home, units.iter().map(|u| format!("\t{{unit {}}}\r\n\t", hex(*u))).collect::<String>()),
                None => ed.append_child(x, format!("\t{{\"home\"\r\n{lines}\t}}\r\n")),
            }
            if let Some(b) = x.child("building") {
                let g: String = units.iter().filter(|u| self.ents.get(u).is_some_and(|e| e.has_class("hero"))).map(|u| format!("\t{{guildentity {}}}\r\n\t", hex(*u))).collect();
                if !g.is_empty() {
                    ed.append_child(b, g);
                }
            }
        }
        let last_ent = tree.nodes.iter().filter(|n| n.head == "entity").map(|n| n.end + 1).max().unwrap_or(src.len());
        let last_ext = tree.nodes.iter().filter(|n| n.head == "extenders").map(|n| n.end + 1).max().unwrap_or(src.len());
        // Ids for the parts of new buildings: above every id in use.
        let mut next = tree.nodes.iter().filter(|n| n.head == "entity").filter_map(|n| n.int(1)).max().unwrap_or(0).max(self.ents.keys().copied().max().unwrap_or(0) as i64) + 1;
        let last_link = tree.nodes.iter().filter(|n| n.head == "link").map(|n| n.end + 1).max().unwrap_or(last_ent);
        let mut no_parts = 0;
        for e in &added {
            let parts = if e.kind == Kind::Building { self.building_parts(e) } else { None };
            let mut root = self.entity_text(e);
            if let Some(p) = &parts {
                if !p.unlinked.is_empty() {
                    let st: String = p.unlinked.iter().map(|d| format!("\t\t{{state {} {{unlinked}}}}\r\n", q(d))).collect();
                    root.insert_str(root.len() - 1, &format!("\t{{\"placer\"\r\n{st}\t}}\r\n"));
                }
            }
            ed.insert(last_ent, format!("\r\n{root}"));
            ed.insert(last_ext, format!("\r\n{}", self.extenders_text(e)));
            match parts {
                Some(p) => {
                    let deg = e.fwd.y.atan2(e.fwd.x).to_degrees();
                    if let Some(stamp) = &p.stamp {
                        ed.insert(last_ent, format!("\r\n{{entity {} {}\r\n\t{{position {} {}}}\r\n\t{{xform zl {} scale {}}}\r\n}}", q(stamp), hex(next as Id), fmt_f(e.pos.x as f64), fmt_f(e.pos.y as f64), fmt_f(deg as f64), fmt_f(p.scale as f64)));
                        next += 1;
                    }
                    for (dummy, name) in &p.places {
                        ed.insert(last_ent, format!("\r\n{{entity {} {}\r\n}}", q(name), hex(next as Id)));
                        ed.insert(last_link, format!("\r\n{{link {} {{{} {}}}}}", hex(next as Id), hex(e.id), q(dummy)));
                        next += 1;
                    }
                }
                None if e.kind == Kind::Building => no_parts += 1,
                None => {}
            }
        }
        if next > 0xffff {
            notes.push("entity ids ran past 0xffff: the save is not valid".into());
        }
        if no_parts > 0 {
            notes.push(format!("{no_parts} buildings put up in play have no part list in their .def: written as their root entity only"));
        }

        // Kingdoms, the day counter, quests.
        for n in &tree.nodes {
            match n.head.as_str() {
                "kingdoms" => {
                    for k in n.children.iter().filter(|c| c.head == "kingdom") {
                        let Some(name) = k.path(&["kingdomdescriptor", "kingdomdescriptor"]).and_then(|d| d.values.first()) else { continue };
                        let Some(i) = self.kingdoms.find(name) else { continue };
                        let gold = self.kingdoms.list[i].treasure.get(m2_game::economy::treasure::Kind::Money);
                        if let Some(t) = k.child("kingdomtreasure") {
                            if let Some(txt) = money_text(src, t, gold) {
                                ed.replace(t, txt);
                            }
                        }
                    }
                }
                "days_counter" => {
                    let left = (self.days.deadline - self.now()) as f64 / 1000.0;
                    let timer = if self.days.deadline == 0 { -1.0 } else { left };
                    ed.replace(n, format!("{{\"days_counter\"\r\n\t{{timer {}}}\r\n\t{{days_count {}}}\r\n}}", fmt_f(timer), self.days.day));
                }
                "helper/quests" => {
                    for qn in &n.children {
                        let Some(i) = self.mission.script.quest(&qn.head) else { continue };
                        let run = &self.mission.quests[i];
                        if run.launched && qn.child("launched").is_none() {
                            if let Some(first) = qn.children.first() {
                                ed.insert(first.start, "{launched}\r\n\t\t".to_string());
                            }
                        }
                        if let Some(st) = qn.child("state") {
                            ed.replace(st, format!("{{state {}}}", quest_state(run.state)));
                        }
                    }
                }
                _ => {}
            }
        }
        (ed.apply(src), removed)
    }

    fn patch_extenders(&self, ed: &mut Edits, src: &[u8], x: &Span, e: &super::Ent, base: Option<&super::origsave::AtLoad>, at_load: &BTreeMap<Id, super::origsave::AtLoad>) {
        if let Some(u) = x.child("unit") {
            if let Some(t) = u.path(&["personalcashcard", "treasurekeeper"]) {
                if let Some(txt) = money_text(src, t, e.gold) {
                    ed.replace(t, txt);
                }
            }
            if let Some(t) = u.path(&["taxcashcard", "treasurekeeper"]) {
                if let Some(txt) = money_text(src, t, e.tax_gold) {
                    ed.replace(t, txt);
                }
            }
            if let Some(h) = e.home {
                if let Some(c) = u.child("owner_building") {
                    ed.replace(c, format!("{{owner_building {}}}", hex(h)));
                }
            }
        }
        // Spawner executors: the units and buildings each one keeps
        // (Lair 0x68b7a0, City 0x68fac0), so the game does not spawn them
        // again.
        if let (Some(sx), Some(sp)) = (x.child("spawner_extender"), e.spawner.as_ref()) {
            use m2_game::buildings::spawn::exec::Executor;
            for c in sx.children.iter().filter(|c| c.head == "sp_executor" || c.head == "sp_global_executor") {
                let list = if c.head == "sp_executor" { &sp.locals } else { &sp.globals };
                let Some(name) = c.values.first().map(|v| v.trim_matches('"')) else { continue };
                let Some(ex) = list.iter().flatten().find(|x| x.program() == name) else { continue };
                let ids: Vec<Id> = match ex {
                    Executor::Lair(l) => l.spawned.clone(),
                    Executor::City(cx) => cx.spawned.clone(),
                };
                let ids: Vec<Id> = ids.into_iter().filter(|i| self.ents.get(i).map_or(true, |x| x.alive) || at_load.get(i).is_some_and(|b| !b.alive)).collect();
                let Some(se) = c.child("spawned_entities") else { continue };
                let old: Vec<Id> = se.child("smart_cont").map(|sc| sc.children.iter().filter(|e| e.head == "entity_id").filter_map(|e| e.int(0)).map(|v| v as Id).collect()).unwrap_or_default();
                if old != ids {
                    let body: String = ids.iter().enumerate().map(|(i, id)| if i == 0 { format!(" {{entity_id {}}}", hex(*id)) } else { format!("\r\n\t\t\t\t\t{{entity_id {}}}", hex(*id)) }).collect();
                    let t = if ids.is_empty() { "{spawned_entities {smart_cont}\r\n\t\t\t}".to_string() } else { format!("{{spawned_entities {{smart_cont{body}\r\n\t\t\t\t}}\r\n\t\t\t}}") };
                    ed.replace(se, t);
                }
                if let (Executor::Lair(l), Some(fe)) = (ex, c.child("first_execute")) {
                    ed.replace(fe, format!("{{first_execute {}}}", l.first_execute as u8));
                }
            }
        }
        // A building's gold is the sum of its accounts: the tax account
        // takes the difference.
        if let Some(acc) = x.path(&["building", "cashmachine", "accounts"]) {
            if let Some(tax) = acc.child("tax") {
                let rest: f32 = acc.children.iter().filter(|c| c.head != "tax").filter_map(|c| money_of(src, c)).sum();
                let was = money_of(src, tax).unwrap_or(0.0) + rest;
                if fmt_f(was as f64) != fmt_f(e.gold as f64) {
                    if let Some(t) = money_text(src, tax, e.gold - rest) {
                        ed.replace(tax, t);
                    }
                }
            }
        }
        if e.kind == Kind::Unit && !e.fighter.items.is_empty() && !base.is_some_and(|b| b.items == e.fighter.items) {
            match x.child("m2inventory").and_then(|i| i.child("allitems")) {
                Some(all) => ed.replace(all, allitems_text(e.id, &e.fighter.items)),
                None => ed.append_child(x, format!("\t{{\"m2inventory\"\r\n\t\t{}\r\n\t}}\r\n", allitems_text(e.id, &e.fighter.items))),
            }
        }
        // The building's own Laboratory list (`laboratory {inventedinvention
        // X}`, the lab's +0x24 vector in research order) [O, save1].
        if e.kind == Kind::Building {
            let mine = self.lab_inventions.get(&e.id).map(Vec::as_slice).unwrap_or(&[]);
            match x.child("laboratory") {
                Some(l) => {
                    let old: Vec<&str> = l.children.iter().filter(|c| c.head.eq_ignore_ascii_case("inventedinvention")).filter_map(|c| c.values.first().map(|v| v.trim_matches('"'))).collect();
                    if old.len() != mine.len() || old.iter().zip(mine).any(|(a, b)| !a.eq_ignore_ascii_case(b)) {
                        ed.replace(l, laboratory_text(mine));
                    }
                }
                None if !mine.is_empty() => ed.append_child(x, format!("\t{}\r\n", laboratory_text(mine))),
                None => {}
            }
        }
        if let Some(d) = x.child("ideath") {
            if let Some(a) = d.child("is_alive") {
                ed.replace(a, format!("{{is_alive {}}}", e.alive as u8));
            }
        }
    }

    fn kingdom_name(&self, e: &super::Ent) -> Option<&str> {
        e.kingdom.and_then(|k| self.kingdoms.list.get(k)).map(|k| k.name.as_str())
    }

    /// A building's parts as its `.def` places them (`"structure" {place
    /// DUMMY NAME}`, the placer extender), its ground stamp (`building
    /// {stamp}`) and scale (`xform scale`). The last place of a built
    /// building (the scaffold) is not there.
    fn building_parts(&self, e: &super::Ent) -> Option<Parts> {
        let path = self.defs.path(&e.def.name)?;
        let doc = m2_sdl::parse(&self.vfs.read(path).ok()?).ok()?;
        let root = doc.nodes().find(|n| n.name == "entity")?;
        let find = |n: &str| root.children().find(|c| c.name.eq_ignore_ascii_case(n));
        let st = find("structure")?;
        let mut places: Vec<(String, String)> = st
            .children()
            .filter(|c| c.name == "place")
            .filter_map(|c| Some((c.value(0)?.as_str()?.to_owned(), c.value(1)?.as_str()?.to_owned())))
            .collect();
        // Scaffolds of the levels built are taken away (placer `state
        // DUMMY {unlinked}`); the parts of every level stay [S: a level-1
        // warrior guild of the game: l0 and l1 scaffolds unlinked, 219
        // parts linked].
        let level = e.upgrade.unwrap_or(0);
        let gone = |name: &str| -> bool {
            if e.in_build || !name.contains("scaffold") {
                return false;
            }
            let l = name.split('_').find_map(|p| p.strip_prefix('l').and_then(|n| n.parse::<i64>().ok())).unwrap_or(0);
            l <= level
        };
        let unlinked: Vec<String> = places.iter().filter(|p| gone(&p.1)).map(|p| p.0.clone()).collect();
        places.retain(|p| !gone(&p.1));
        let stamp = find("building").and_then(|b| b.child("stamp")).and_then(|s| s.value(0)).and_then(|v| v.as_str()).map(str::to_owned);
        let scale = find("xform")
            .map(|x| {
                let v: Vec<&m2_sdl::Value> = x.values().collect();
                v.windows(2).find(|w| w[0].as_str() == Some("scale")).and_then(|w| w[1].as_f64()).unwrap_or(1.0) as f32
            })
            .unwrap_or(1.0);
        Some(Parts { places, unlinked, stamp, scale })
    }

    fn entity_text(&self, e: &super::Ent) -> String {
        let mut s = format!("{{entity {} {}\r\n\t{{player 255}}\r\n\t{{operatable}}\r\n\t{{position {} {}}}\r\n", q(&e.def.name), hex(e.id), fmt_f(e.pos.x as f64), fmt_f(e.pos.y as f64));
        if e.kind == Kind::Building {
            let deg = e.fwd.y.atan2(e.fwd.x).to_degrees();
            s += &format!("\t{{xform zl {}}}\r\n", fmt_f(deg as f64));
        }
        if let Some(k) = self.kingdom_name(e) {
            s += &format!("\t{{\"entitynationality\"\r\n\t\t{{fatherland {{kingdomdescriptor {}}}\r\n\t\t\t{{humanplayer 0}}\r\n\t\t}}\r\n\t\t{{havefatherland 1}}\r\n\t}}\r\n", q(k));
        }
        if e.is_unit() {
            s += &format!("\t{}\r\n", level_text(e));
        }
        s += &format!("\t{}\r\n", health_text(e.max_hp, e.hp));
        if let Some(t) = e.unit.as_ref().and_then(|u| u.emotions.as_ref()).and_then(emotion_text) {
            s += &format!("\t{t}\r\n");
        }
        s += "}";
        s
    }

    fn extenders_text(&self, e: &super::Ent) -> String {
        let mut s = format!("{{extenders {}\r\n", hex(e.id));
        if e.kind == Kind::Unit {
            s += "\t{\"unit\"\r\n";
            if let Some(h) = e.home {
                s += &format!("\t\t{{building {}}}\r\n\t\t{{owner_building {}}}\r\n", hex(h), hex(h));
            }
            if e.def.has_tax_card {
                s += &format!("\t\t{{taxcashcard\r\n\t\t\t{{treasurekeeper\r\n\t\t\t\t\"money\" {}}}\r\n\t\t}}\r\n", fmt_f(e.tax_gold as f64));
            }
            s += &format!("\t\t{{personalcashcard\r\n\t\t\t{{treasurekeeper\r\n\t\t\t\t\"money\" {}}}\r\n\t\t}}\r\n\t}}\r\n", fmt_f(e.gold as f64));
            if !e.fighter.items.is_empty() {
                s += &format!("\t{{\"m2inventory\"\r\n\t\t{}\r\n\t}}\r\n", allitems_text(e.id, &e.fighter.items));
            }
        } else {
            s += &format!("\t{{\"building\"\r\n\t\t{{in_build {}}}\r\n\t}}\r\n", e.in_build as u8);
            if let Some(l) = self.lab_inventions.get(&e.id).filter(|l| !l.is_empty()) {
                s += &format!("\t{}\r\n", laboratory_text(l));
            }
        }
        s += "}";
        s
    }

    /// The seller's trade orders as the world holds them: hero orders
    /// (`hire`) and research (`magic.labs`), front first. A template order
    /// the world still holds at the same place keeps its text with the new
    /// `Progress`; others are dropped; new ones are written like the game's
    /// (TradeOrder store 0x44b110, seller store 0x589600).
    fn patch_seller(&self, ed: &mut Edits, src: &[u8], x: &Span, e: &super::Ent, out: &mut Orders, since_ms: i64) {
        let Some(sel) = x.child("entity_seller") else { return };
        out.sellers.insert(e.id);
        // Rest orders (BuyRestOrderCallback `{owner id}`) of heroes no
        // longer inside: left out. Heroes that went in during m2's play get
        // no order [U: the game's order text for a new rest is not built].
        fn owner_of(s: &Span) -> Option<i64> {
            s.children.iter().find_map(|c| if c.head == "owner" { c.int(0) } else { owner_of(c) })
        }
        // A rest order kept goes on: its progress is the share of the
        // commodity's resting time spent (CommodityRest 0x442bd0 heals while
        // progress x resting time is below the healing time), so the
        // seconds played since the template was loaded are added [O
        // 0x442bd0; I: the order's progress runs at 1 / resting time a
        // second, as the other trade orders run at 1 / production time],
        // short of 1 (the game ends the order there).
        for c in sel.children.iter().filter(|c| c.head == "tradeorder" && c.values.get(1).map(|v| v.trim_matches('"')) == Some("rest")) {
            if let Some(o) = owner_of(c) {
                if !self.ents.get(&(o as Id)).is_some_and(|u| u.alive && u.inside == Some(e.id)) {
                    ed.remove(c, src);
                } else if let (Some(p), true) = (c.child("Progress"), since_ms > 0) {
                    let name = c.values.first().map(|v| v.trim_matches('"').to_owned()).unwrap_or_default();
                    let rest = self
                        .seller_commodity(e.id, CommodityType::Rest, |k| k.name.eq_ignore_ascii_case(&name))
                        .and_then(|k| match k.kind {
                            CommodityKind::Rest { resting_time, .. } => resting_time,
                            _ => None,
                        })
                        .filter(|t| *t > 1e-3);
                    let old: f64 = p.values.first().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                    if let Some(t) = rest {
                        let new = (old + since_ms as f64 / 1000.0 / t as f64).min(0.999);
                        ed.replace(p, format!("{{Progress {}}}", fmt_f(new)));
                    }
                }
            }
        }
        let text = |s: &Span| String::from_utf8_lossy(&src[s.start..=s.end]).into_owned();
        let tmpl: Vec<(&Span, String, String, Option<String>)> = sel
            .children
            .iter()
            .filter(|c| c.head == "tradeorder" && matches!(c.values.get(1).map(|v| v.trim_matches('"')), Some("units" | "inventions")))
            .map(|c| {
                let v = |i: usize| c.values.get(i).map(|v| v.trim_matches('"').to_owned()).unwrap_or_default();
                let id = c.child("Order id").and_then(|o| o.values.first()).map(|v| v.trim_matches('"').to_owned());
                (c, v(0), v(1), id)
            })
            .collect();
        let payer = tmpl.iter().find_map(|t| t.0.child("Payer ID").and_then(|p| p.values.first()).cloned()).unwrap_or_else(|| "1".into());
        let mut index = sel.child("orderindex").and_then(|o| o.values.first()).and_then(|v| parse_int(v)).unwrap_or(0);
        let prefix = tmpl
            .iter()
            .find_map(|t| t.3.as_ref().and_then(|id| id.rsplit_once('_').map(|p| p.0.to_owned())))
            .unwrap_or_else(|| format!("{}_{}", e.def.name, e.def.name));
        let want: Vec<(&str, &str, f32)> = e
            .hire
            .iter()
            .map(|o| (o.name.as_str(), "units", o.progress))
            .chain(self.magic.labs.get(&e.id).into_iter().flatten().map(|r| (r.invention.as_str(), "inventions", r.progress)))
            .collect();
        let mut used = vec![false; tmpl.len()];
        let mut texts = Vec::new();
        for (ty, _) in [("units", 0), ("inventions", 1)] {
            let mut j = 0;
            let of_ty: Vec<usize> = (0..tmpl.len()).filter(|&i| tmpl[i].2 == ty).collect();
            for (k, (name, _, progress)) in want.iter().filter(|w| w.1 == ty).enumerate() {
                let started = k == 0;
                let (t, id) = match of_ty.get(j).filter(|&&i| tmpl[i].1.eq_ignore_ascii_case(name)) {
                    Some(&i) => {
                        j += 1;
                        used[i] = true;
                        let span = tmpl[i].0;
                        let mut t = text(span);
                        if let Some(p) = span.child("Progress") {
                            let (a, b) = (p.start - span.start, p.end - span.start);
                            t.replace_range(a..=b, &format!("{{Progress {}}}", fmt_f(*progress as f64)));
                        }
                        (t, tmpl[i].3.clone().unwrap_or_default())
                    }
                    None => {
                        let id = format!("{prefix}_{index}");
                        index += 1;
                        let (cb, key) = if ty == "units" { ("RecruitHeroOrderCallback", "guild") } else { ("InventionOrderCallback", "owner") };
                        let t = format!(
                            "{{tradeorder {} {} 1\r\n\t\t\t{{\"callback dda serializing\"\r\n\t\t\t\t{{\"Callback name\" {cb} {}\r\n\t\t\t\t\t{{{{{key} {}}}\r\n\t\t\t\t\t}}\r\n\t\t\t\t}}\r\n\t\t\t}}\r\n\t\t\t{{Progress {}}}\r\n\t\t\t{{\"Payer ID\" {payer}}}\r\n\t\t\t{{\"Order id\" {id}}}\r\n\t\t\t{{\"Commodity type\" {ty}}}\r\n\t\t}}",
                            q(name),
                            q(ty),
                            q(cb),
                            hex(e.id),
                            fmt_f(*progress as f64)
                        );
                        (t, id)
                    }
                };
                texts.push(t);
                out.list.push(SellerOrder { seller: e.id, ty, name: name.to_string(), id, started, payer: payer.clone() });
            }
        }
        let changed = used.iter().any(|u| !u) || texts.len() != tmpl.len() || tmpl.iter().zip(&texts).any(|(t, n)| &text(t.0) != n);
        if !changed {
            return;
        }
        for t in &tmpl {
            ed.remove(t.0, src);
        }
        if let Some(oi) = sel.child("orderindex") {
            ed.replace(oi, format!("{{orderindex {index}}}"));
            if !texts.is_empty() {
                ed.insert(oi.end + 1, texts.iter().map(|t| format!("\r\n\t\t{t}")).collect::<String>());
            }
        }
    }

    /// A `{thread ...}` standing at command `pc` of the list a template
    /// thread `t` runs, made from `t` (docs/saves.md §7.4b): every
    /// suspending command wraps the ones before it, so the chain of eval
    /// frames of a later command is a prefix of an earlier one's, cut after
    /// its (S - k)-th five-valued frame; the frame count plus the leading
    /// `data error` entries stays the same within a list [S: mission_start
    /// at its 1st, 3rd and 4th suspending commands: 21 + 2, 16 + 7,
    /// 11 + 12]. The deepest frame reads `N 0 1 0 state` (a box -1, a
    /// `delay` the seconds waited, a `delay_days` the days counted) and the
    /// data stack ends with the command's arguments.
    /// The waiting command's frame state and its data stack entries: a
    /// `delay`'s seconds waited and its argument, a `delay_days`' days
    /// counted and its argument, a message box's -1 and its five strings.
    fn thread_state(&self, cmd: &m2_game::mission::Cmd, until: i64) -> Option<(String, Vec<String>)> {
        use m2_game::mission::Cmd;
        let now = self.now();
        Some(match cmd {
            Cmd::Delay(d) => (fmt_f((*d as f64 - (until - now) as f64 / 1000.0).clamp(0.0, *d as f64)), vec![format!("{{data int {}}}", fmt_f(*d as f64))]),
            Cmd::DelayDays(d) => {
                let left = ((until - self.days.deadline) as f64 / (super::LONG_DAY as f64 * 1000.0)).round() as i64 + 1;
                ((*d as i64 - left).max(0).to_string(), vec![format!("{{data int {}}}", d)])
            }
            Cmd::Action(a) => {
                let s = |k: &str| a.props.str(k).unwrap_or_default();
                let quote = |v: String| if v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !v.is_empty() { v } else { q(&v) };
                ("-1".to_string(), [s("title"), s("message"), s("picture"), s("kingdom"), String::new()].into_iter().map(|v| format!("{{data string {}}}", quote(v))).collect())
            }
            _ => return None,
        })
    }

    /// A thread of a trigger's action list made from the compiled script's
    /// node numbers (orignodes.rs), for a list no template thread stands
    /// in. `path` is the command index at each level through `if` / `while`
    /// bodies. Each list level pushes its commands' frames in reverse
    /// before running them (eStack ExecSingleStep 0x10016210: an atom's
    /// arguments are pushed last first with flags 0, then popped one by
    /// one), so the frames are the root and list frames, every command of
    /// the outer list after the one holding the thread (last first), and,
    /// per nested level, the body block (`if + 4` / `while + 1`: the atom
    /// eAtomSingleIf 0x1000ced0 or eAtomWhile 0x10004300 returns, so its
    /// frame has flag 2 and both flags once its commands are pushed) and
    /// the body's commands after the current one; the `if` and `while`
    /// frames themselves are gone (an atom's frame is popped before its
    /// Execute, and the returned atom takes its place). Each frame is
    /// `id base pushed returned [state]` (eStack store 0x100153b0); `base` is
    /// the data stack depth at the push, one value per command finished at
    /// the outer levels. Unstarted frames carry the atom's new state:
    /// `delay` / `delay_days` 0, an `if` -1 (0x1000cf80, the branch index).
    /// Then a `{data error}` per command finished at any level and the
    /// waiting command's data. `params` counts the returned frames, one per
    /// level (+0x88, raised on each push of a returned atom) [O script.dll;
    /// S: the template threads' top level; nested levels I: no game save
    /// has one].
    fn synth_thread(&self, owner: &str, path: &[usize], until: i64) -> Option<String> {
        use m2_game::mission::Cmd;
        let pending = |c: &Cmd| match c {
            Cmd::Delay(_) | Cmd::DelayDays(_) => " 0",
            Cmd::If { .. } => " -1",
            _ => "",
        };
        let script = &self.mission.script;
        let ti = script.triggers.iter().position(|t| t.name == owner)?;
        let root = super::orignodes::trigger_roots(script).get(ti).copied().flatten()?;
        let mut cmds: &[Cmd] = &script.triggers[ti].actions;
        let mut ids = super::orignodes::command_ids(root, cmds)?;
        let (&last, outer) = path.split_last()?;
        let mut evals = vec![format!("{root} 0 1 0"), format!("{} 0 1 1", root + 2)];
        let mut base = 0usize;
        for &i in outer {
            for j in (i + 1..cmds.len()).rev() {
                evals.push(format!("{} {base} 0 0{}", ids[j], pending(&cmds[j])));
            }
            let (block, body, bids) = super::orignodes::body_ids(ids[i], cmds.get(i)?)?;
            base += i;
            evals.push(format!("{block} {base} 1 1"));
            cmds = body;
            ids = bids;
        }
        let (state, data) = self.thread_state(cmds.get(last)?, until)?;
        for j in (last + 1..cmds.len()).rev() {
            evals.push(format!("{} {base} 0 0{}", ids[j], pending(&cmds[j])));
        }
        evals.push(format!("{} {base} 1 0 {state}", ids[last]));
        let mut out = format!("{{thread\r\n\t\t\t{{params {} 0 0}}", path.len());
        for e in &evals {
            out += &format!("\r\n\t\t\t{{eval {e}}}");
        }
        for _ in 0..base + last {
            out += "\r\n\t\t\t{data error}";
        }
        for d in data {
            out += &format!("\r\n\t\t\t{d}");
        }
        out += "\r\n\t\t}";
        Some(out)
    }

    fn thread_text(&self, t: &super::origsave::SavedThread, pc: usize, until: i64, days_since: i64) -> Option<String> {
        use m2_game::mission::Cmd;
        let cmds = self
            .mission
            .script
            .triggers
            .iter()
            .find(|x| x.name == t.owner)
            .map(|x| &x.actions)
            .or_else(|| self.mission.script.quests.iter().find(|q| q.name == t.owner).map(|q| &q.on_victory))?;
        let at: Vec<usize> = cmds.iter().enumerate().filter(|(_, c)| super::origsave::suspends(c)).map(|(i, _)| i).collect();
        let (k, kt) = (at.iter().position(|&i| i == pc)?, at.iter().position(|&i| i == t.index)?);
        let text = String::from_utf8_lossy(&t.text).into_owned();
        let tree = Tree::parse(text.as_bytes());
        let node = tree.nodes.first()?;
        let evals: Vec<&Span> = node.children.iter().filter(|c| c.head == "eval").collect();
        let errors = node.children.iter().filter(|c| c.head == "data" && c.values.first().map(String::as_str) == Some("error")).count();
        let total = evals.len() + errors;
        let want5 = at.len() - k;
        let mut seen = 0;
        let mut cut = evals.len();
        for (i, e) in evals.iter().enumerate() {
            if e.values.len() >= 5 {
                seen += 1;
                if seen == want5 {
                    cut = i + 1;
                    break;
                }
            }
        }
        if seen != want5 || (k == kt && cut != evals.len()) {
            return None;
        }
        let (state, data) = self.thread_state(&cmds[pc], until)?;
        let mut out = String::from("{thread");
        for c in node.children.iter().filter(|c| c.head == "params") {
            out += &format!("\r\n\t\t\t{}", &text[c.start..=c.end]);
        }
        // The five-valued frames outside, outermost first, are the list's
        // last suspending commands. A `delay_days` frame's counter
        // (DaysScriptCounter 0x707570) is started by its load (0x707420
        // calls Start before reading the count), and every day event
        // (0x6ad085, 0x707460) adds one to a started counter, so the game
        // counts the days since the save was loaded in every pending
        // `delay_days` of a loaded thread [O; S: 2 in the two saves the game
        // wrote two days after loading m2's]: the template's count plus the
        // days played since.
        let outer: Vec<usize> = at[k + 1..].iter().rev().copied().collect();
        let mut o = 0;
        for (i, e) in evals[..cut].iter().enumerate() {
            if i + 1 == cut {
                out += &format!("\r\n\t\t\t{{eval {} 0 1 0 {state}}}", e.values[0]);
            } else if e.values.len() >= 5 {
                let ci = outer.get(o).copied();
                o += 1;
                let v: i64 = e.values[4].parse().unwrap_or(0);
                let v = match ci.map(|c| &cmds[c]) {
                    Some(Cmd::DelayDays(_)) if days_since > 0 => v + days_since,
                    _ => v,
                };
                out += &format!("\r\n\t\t\t{{eval {} {} {} {} {v}}}", e.values[0], e.values[1], e.values[2], e.values[3]);
            } else {
                out += &format!("\r\n\t\t\t{}", &text[e.start..=e.end]);
            }
        }
        for _ in 0..total.saturating_sub(cut) {
            out += "\r\n\t\t\t{data error}";
        }
        for d in data {
            out += &format!("\r\n\t\t\t{d}");
        }
        out += "\r\n\t\t}";
        Some(out)
    }

    fn write_state_layer(&self, tpl: &Template, x: &Extra, notes: &mut Vec<String>, orders: &Orders) -> Vec<u8> {
        let src = &tpl.texts[2];
        let tree = Tree::parse(src);
        let block = |h: &str| tree.nodes.iter().find(|n| n.head.eq_ignore_ascii_case(h));
        let mut ed = Edits::default();
        let mut tail = String::new();
        let mut put = |ed: &mut Edits, head: &str, text: String| match block(head) {
            Some(n) => ed.replace(n, text),
            None => {
                tail += &text;
                tail += "\r\n";
            }
        };
        if let Some([cx, cy, d, yaw]) = x.camera {
            let text = match block("camera_serializer").and_then(|c| c.child("camera")) {
                Some(cam) => {
                    // Keep fov, heights and view; set position, distance, yaw.
                    let mut e2 = Edits::default();
                    let base = cam.start;
                    let sub = &src[cam.start..=cam.end];
                    let rel = |s: &Span| Span { start: s.start - base, end: s.end - base, ..s.clone() };
                    let z = cam.child("pos").and_then(|p| p.values.get(2).cloned()).unwrap_or_else(|| "0".into());
                    if let Some(p) = cam.child("pos") {
                        e2.replace(&rel(p), format!("{{pos {} {} {z}}}", fmt_f(cx as f64), fmt_f(cy as f64)));
                    }
                    if let Some(p) = cam.child("distance") {
                        e2.replace(&rel(p), format!("{{distance {}}}", fmt_f(d as f64)));
                    }
                    if let Some(p) = cam.child("yaw") {
                        e2.replace(&rel(p), format!("{{yaw {}}}", fmt_f(yaw as f64)));
                    }
                    format!("{{\"camera_serializer\"\r\n\t{}\r\n}}", String::from_utf8_lossy(&e2.apply(sub)))
                }
                None => format!(
                    "{{\"camera_serializer\"\r\n\t{{camera {{pos {} {} 0}}\r\n\t\t{{distance {}}}\r\n\t\t{{yaw {}}}\r\n\t}}\r\n}}",
                    fmt_f(cx as f64),
                    fmt_f(cy as f64),
                    fmt_f(d as f64),
                    fmt_f(yaw as f64)
                ),
            };
            put(&mut ed, "camera_serializer", text);
        }
        if self.script.autofog_closed != tpl.autofog || block("autofog_zones").is_none() {
            let names: String = self.script.autofog_closed.iter().map(|n| format!(" {}", q(n))).collect();
            put(&mut ed, "autofog_zones", format!("{{\"autofog_zones\"\r\n\t{{not_opened{names}}}\r\n}}"));
        }
        // `musicstorer`: the mission music and the ambience the scripts
        // asked for last (songs without `.mp3`, after an empty first
        // entry, as the game writes them); the other playlists (message,
        // log voices) as the template has them.
        if let Some(ms) = block("musicstorer") {
            let strip = |t: &str| t.strip_suffix(".mp3").unwrap_or(t).to_owned();
            let songs_of = |p: &Span| -> Vec<String> { p.child("songs").map(|s| s.values.iter().map(|v| v.trim_matches('"').to_owned()).filter(|v| !v.is_empty()).collect()).unwrap_or_default() };
            let list = |name: &str| ms.children.iter().find(|c| c.head == "playlist" && c.values.first().map(|v| v.trim_matches('"')) == Some(name));
            let songs_text = |songs: &[String]| songs.iter().fold(String::from("\"\""), |a, s| format!("{a} {}", q(&strip(s))));
            let mut e2 = Edits::default();
            let base = ms.start;
            let rel = |s: &Span| Span { start: s.start - base, end: s.end - base, ..s.clone() };
            let mut changed = false;
            if let (Some((tracks, a, b)), Some(p)) = (&self.script.music_now, list("main_music")) {
                let want: Vec<String> = tracks.iter().map(|t| strip(t)).collect();
                if songs_of(p) != want || p.child("pausemin").and_then(|c| c.values.first()).map(String::as_str) != Some(&fmt_f(*a as f64)) || p.child("pausemax").and_then(|c| c.values.first()).map(String::as_str) != Some(&fmt_f(*b as f64)) {
                    e2.replace(&rel(p), format!("{{playlist \"main_music\" {{pausemin {}}}\r\n\t\t{{pausemax {}}}\r\n\t\t{{playposi 1}}\r\n\t\t{{songs {}}}\r\n\t}}", fmt_f(*a as f64), fmt_f(*b as f64), songs_text(tracks)));
                    changed = true;
                }
            }
            if let (Some(amb), Some(p)) = (&self.script.ambient_now, list("ambience")) {
                if songs_of(p) != [strip(amb)] {
                    e2.replace(&rel(p), format!("{{playlist \"ambience\" {{playposi 1}}\r\n\t\t{{songs {}}}\r\n\t}}", songs_text(std::slice::from_ref(amb))));
                    changed = true;
                }
            }
            if changed {
                let text = String::from_utf8_lossy(&e2.apply(&src[ms.start..=ms.end])).into_owned();
                put(&mut ed, "musicstorer", text);
            }
        }
        if block("fog").is_none() {
            put(&mut ed, "fog", "{\"fog\"\r\n\t1\r\n}".into());
        }
        // Statistics of the kingdoms with a record (the player's).
        let mut st = String::from("{\"game_statistic\"");
        for (k, s) in x.stats.iter().enumerate() {
            let Some(kd) = self.kingdoms.list.get(k) else { continue };
            if !kd.human && Some(k) != self.player {
                continue;
            }
            st += &format!(
                "\r\n\t{{stat_record {{kingdom {{kingdomdescriptor {}}}\r\n\t\t\t{{humanplayer 1}}\r\n\t\t}}\r\n\t\t{{days_count {}}}\r\n\t\t{{money_count {}}}\r\n\t\t{{player_heroes {}}}\r\n\t\t{{enemy_heroes {}}}\r\n\t\t{{player_buildings {}}}\r\n\t\t{{enemy_buildings {}}}\r\n\t\t{{monsters {}}}\r\n\t\t{{loseFlag 0}}\r\n\t}}",
                q(&kd.name),
                s.days,
                fmt_f(s.money as f64),
                s.own_heroes,
                s.enemy_heroes,
                s.own_buildings,
                s.enemy_buildings,
                s.monsters
            );
        }
        st += "\r\n}";
        put(&mut ed, "game_statistic", st);
        // Triggers that are on.
        let mut tr = String::from("{\"helper/triggers\"");
        for (i, t) in self.mission.triggers.iter().enumerate() {
            if t.on {
                tr += &format!("\r\n\t{}", q(&self.mission.script.triggers[i].name));
            }
        }
        tr += "\r\n}";
        put(&mut ed, "helper/triggers", tr);
        // ProductionManager: an order per trade order, the seller lists'
        // order; the template's text is kept where its `trade_order` id
        // still stands.
        if let Some(pm) = block("production_manager") {
            let old: Vec<&Span> = pm.children.iter().filter(|c| c.head == "order").collect();
            let id_of = |c: &Span| c.child("trade_order").and_then(|t| t.values.first()).map(|v| v.trim_matches('"').to_owned());
            let mut body = String::new();
            for c in &old {
                let seller = c.int(0).map(|v| v as Id);
                if !seller.is_some_and(|s| orders.sellers.contains(&s)) {
                    body += "\r\n\t";
                    body += &String::from_utf8_lossy(&src[c.start..=c.end]);
                }
            }
            let mut uid = 0u32;
            for o in &orders.list {
                body += "\r\n\t";
                match old.iter().find(|c| id_of(c).as_deref() == Some(o.id.as_str())) {
                    Some(c) => {
                        let mut t = String::from_utf8_lossy(&src[c.start..=c.end]).into_owned();
                        if let Some(st) = c.child("started") {
                            t.replace_range(st.start - c.start..=st.end - c.start, &format!("{{started {}}}", o.started as u8));
                        }
                        body += &t;
                    }
                    None => {
                        uid += 1;
                        let kind = if o.ty == "units" { "recruit" } else { "invent" };
                        body += &format!(
                            "{{order {s} {{type {}}}\r\n\t\t{{started {}}}\r\n\t\t{{seller {s}}}\r\n\t\t{{commodity_type {}}}\r\n\t\t{{commodity_id {}}}\r\n\t\t{{purse {}}}\r\n\t\t{{trade_order {}}}\r\n\t\t{{uid \"{:08x}-6d32-6e61-7469-{:012x}\"}}\r\n\t}}",
                            q(kind),
                            o.started as u8,
                            q(o.ty),
                            q(&o.name),
                            o.payer,
                            q(&o.id),
                            self.clock.time_ms as u32,
                            (o.seller as u64) << 16 | uid as u64,
                            s = hex(o.seller)
                        );
                    }
                }
            }
            let new = format!("{{\"production_manager\"{body}\r\n}}");
            if new.as_bytes() != &src[pm.start..=pm.end] {
                ed.replace(pm, new);
            }
        } else if !orders.list.is_empty() {
            notes.push("the template has no production_manager: the orders are in the seller lists only".into());
        }
        // Threads: those that stand where a template thread stood.
        let mut th = String::new();
        let mut lost = Vec::new();
        for (owner, path, waiting, until) in self.mission.thread_paths() {
            let made = path.as_deref().and_then(|path| {
                // The template thread of the same list standing at or before
                // this command: its frames, cut to this command's depth.
                let top = match path {
                    [pc] => tpl.threads.iter().filter(|t| t.owner == owner && t.index <= *pc).max_by_key(|t| t.index).and_then(|t| self.thread_text(t, *pc, until, self.days.day as i64 - tpl.info.day)),
                    _ => None,
                };
                top.or_else(|| self.synth_thread(&owner, path, until))
            });
            match made {
                Some(text) => {
                    th += if th.is_empty() { " " } else { "\r\n\t\t" };
                    th += &text;
                }
                None => lost.push(format!("{owner}@{path:?}{}", if waiting { " (box)" } else { "" })),
            }
        }
        if !lost.is_empty() {
            notes.push(format!("script threads not written (a command or term without a known node count, or inside an entity.for_each): {lost:?}"));
        }
        match block("trigger.script_threads").and_then(|b| b.child("inherited")) {
            Some(inh) => ed.replace(inh, format!("{{inherited{th}\r\n\t}}")),
            None => put(&mut ed, "trigger.script_threads", format!("{{\"trigger.script_threads\"\r\n\t{{inherited{th}\r\n\t}}\r\n}}")),
        }
        let mut out = ed.apply(src);
        out.extend_from_slice(tail.as_bytes());
        out
    }
}

fn health_text(max: f32, cur: f32) -> String {
    let mut s = format!("{{\"health\"\r\n\t\t{{value_new\r\n\t\t\t{{max {}}}", fmt_f(max as f64));
    if cur < max {
        s += &format!("\r\n\t\t\t{{current {}}}", fmt_f(cur.max(0.0) as f64));
    }
    s += "\r\n\t\t}\r\n\t}";
    s
}

fn level_text(e: &super::Ent) -> String {
    format!(
        "{{\"level\"\r\n\t\t{{currentlevel {}}}\r\n\t\t{{currentexperience {}}}\r\n\t}}",
        e.fighter.level.level,
        fmt_f(e.fighter.level.exp as f64)
    )
}

fn quest_state(s: m2_game::mission::QuestState) -> &'static str {
    match s {
        m2_game::mission::QuestState::Active => "Active",
        m2_game::mission::QuestState::Victory => "Victory",
        m2_game::mission::QuestState::Defeat => "Defeat",
    }
}

trait PipeInt {
    fn pipe_int(&self) -> Option<i64>;
}

impl PipeInt for &str {
    fn pipe_int(&self) -> Option<i64> {
        parse_int(self)
    }
}

/// The thumbnail: the map's mission picture as `sshot.dds` (the game grabs
/// the screen instead).
pub fn sshot_of(w: &World) -> Vec<u8> {
    use m2_origsave::sshot::{resize, write, SIZE};
    let rgba = w
        .vfs
        .read(&format!("{}/mission_image.dds", w.dir))
        .ok()
        .and_then(|b| m2_render::texture::decode_dds("mission_image", &b).ok())
        .map(|t| t.decompressed())
        .map(|t| resize(t.width as usize, t.height as usize, &t.mips[0]))
        .unwrap_or_else(|| vec![64; SIZE * SIZE * 4]);
    write(&rgba)
}

/// The thumbnail from a rendered frame: the middle square, scaled to
/// 256 x 256 (the game's grab of its screen, 0x613740).
pub fn sshot_of_frame(w: usize, h: usize, px: &[u8]) -> Vec<u8> {
    use m2_origsave::sshot::{resize, write};
    let side = w.min(h);
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    let mut sq = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        let r = ((y0 + y) * w + x0) * 4;
        sq.extend_from_slice(&px[r..r + side * 4]);
    }
    write(&resize(side, side, &sq))
}

/// `m2 --headless [--map NAME | --orig-load DIR] --ticks N --orig-save OUT`:
/// play a world without a screen and write it as an original save.
pub fn headless(vfs: std::sync::Arc<m2_vfs::Vfs>, map: Option<&str>, load: Option<&std::path::Path>, ticks: u32, seed: u32, out: &std::path::Path, build: Option<&str>) -> anyhow::Result<()> {
    let key = crate::game::orig_key(&vfs)?;
    let water_of = |dir: &str| -> anyhow::Result<f32> {
        Ok(m2_render::load(&vfs, dir, None, &m2_render::LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() })?.water_altitude)
    };
    let (mut w, tpl) = match load {
        Some(d) => {
            let save = m2_origsave::OrigSave::open(d, &key)?;
            let dir = super::origsave::map_dir(&vfs, &save)?;
            let l = World::from_original(vfs.clone(), &save, water_of(&dir)?, seed)?;
            for n in &l.notes {
                eprintln!("load: {n}");
            }
            (l.world, l.template)
        }
        None => {
            let dir = crate::game::map_dir(&vfs, map.unwrap_or("single_01"))?;
            let w = World::load(vfs.clone(), &dir, water_of(&dir)?, seed)?;
            let t = template_of_map(&w)?;
            (w, t)
        }
    };
    if w.stats.kingdoms.len() < w.kingdoms.list.len() {
        w.stats.kingdoms.resize(w.kingdoms.list.len(), crate::stats::KingdomStats { days: 1, ..Default::default() });
    }
    // `--build RAW`: the player buys this building next to the castle
    // first (a free spot on rings around it), so the save holds a building
    // put up in play.
    if let Some(raw) = build {
        let castle = w.ents.values().find(|e| e.kingdom == w.player && e.has_class("castle")).map(|e| e.id);
        if let Some(c) = castle {
            let cpos = w.ents[&c].pos;
            let spot = (3..40).flat_map(|ring| (0..16).map(move |k| (ring, k))).find_map(|(ring, k)| {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                let q = m2_sim::loco::V2::new(cpos.x + a.cos() * ring as f32 * 2.0, cpos.y + a.sin() * ring as f32 * 2.0);
                w.can_place(raw, q).then_some(q)
            });
            let built = spot.and_then(|q| w.build(c, raw, q, m2_sim::loco::V2::new(1.0, 0.0)));
            eprintln!("build {raw}: {built:?} at {spot:?}");
        }
    }
    for _ in 0..ticks {
        w.quant(super::TICK_MS);
    }
    let x = Extra { name: format!("m2native-{}", out.file_name().and_then(|n| n.to_str()).unwrap_or("save")), method: 2, systime: crate::saves::now(), camera: None, stats: &w.stats.kingdoms.clone(), sshot: sshot_of(&w) };
    let wr = w.to_original(&tpl, &x);
    m2_origsave::write_save(out, &key, &wr.files)?;
    for n in &wr.notes {
        eprintln!("write: {n}");
    }
    println!("{}: day {}, {} ms, {} entities -> {}", w.dir, w.days.day, w.now(), w.ents.len(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_origsave::OrigSave;
    use std::sync::Arc;

    /// What a world holds that a written save must give back.
    fn summary(w: &World) -> Vec<String> {
        let mut v: Vec<String> = w
            .ents
            .values()
            .filter(|e| e.alive && e.hp > 0.0 && e.def.name != "null_spawner")
            .map(|e| {
                let g = |v: f32| fmt_f(v as f64);
                format!("{:#x} {} hp {} / {} exp {} gold {} home {:?} items {} emotion {:?}", e.id, e.def.name, g(e.hp), g(e.max_hp), g(e.fighter.level.exp), g(e.gold), e.home, e.fighter.items.len(), e.unit.as_ref().and_then(|u| u.emotions.as_ref()).and_then(|m| m.cur))
            })
            .collect();
        for k in &w.kingdoms.list {
            v.push(format!("{} {}", k.name, fmt_f(k.treasure.get(m2_game::economy::treasure::Kind::Money) as f64)));
        }
        v.push(format!("day {} clock {} triggers {:?}", w.days.day, w.clock.time_ms, w.mission.triggers.iter().map(|t| t.on).collect::<Vec<_>>()));
        v
    }

    /// Real saves (`M2_ORIG_SAVE`): load, play, write, read back: the world
    /// read from the written save is the world that wrote it (entities,
    /// health, experience, purses, homes, items, emotions, treasuries, day,
    /// clock, triggers, threads); a mission start written and read back too.
    #[test]
    fn original_save_written_reads_back() {
        let Ok(dirs) = std::env::var("M2_ORIG_SAVE") else {
            eprintln!("M2_ORIG_SAVE not set: skipping");
            return;
        };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let key = crate::game::orig_key(&vfs).unwrap();
        let tmp = std::env::temp_dir().join(format!("m2-origwrite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (i, dir) in dirs.split(';').filter(|d| !d.is_empty()).enumerate() {
            let save = OrigSave::open(std::path::Path::new(dir), &key).unwrap();
            let l = World::from_original(vfs.clone(), &save, 0.0, 7).unwrap();
            let mut w = l.world;
            for _ in 0..100 {
                w.quant(super::super::TICK_MS);
            }
            // A research done in m2: a lab list that grew, and one new.
            let own: Vec<Id> = w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == w.player).map(|e| e.id).collect();
            for b in own.iter().take(2) {
                w.invent_at(*b, "health potion");
            }
            let stats = w.stats.kingdoms.clone();
            let x = Extra { name: "t".into(), method: 2, systime: [2026, 1, 1, 0, 0, 0], camera: Some([1.0, 2.0, 40.0, 0.5]), stats: &stats, sshot: m2_origsave::sshot::write(&vec![0; 256 * 256 * 4]) };
            let wr = w.to_original(&l.template, &x);
            let out = tmp.join(format!("s{i}"));
            m2_origsave::write_save(&out, &key, &wr.files).unwrap();
            let back = OrigSave::open(&out, &key).unwrap();
            let l2 = World::from_original(vfs.clone(), &back, 0.0, 7).unwrap();
            assert_eq!(l2.world.lab_inventions, w.lab_inventions, "{dir}: laboratory lists");
            assert!(!w.lab_inventions.is_empty());
            let (a, b) = (summary(&w), summary(&l2.world));
            let diff: Vec<_> = a.iter().filter(|x| !b.contains(x)).chain(b.iter().filter(|x| !a.contains(x))).collect();
            assert!(diff.is_empty(), "{dir}: differs: {diff:#?}");
            let p = w.player.unwrap();
            let (sa, sb) = (&stats[p], &l2.world.stats.kingdoms[p]);
            assert_eq!((sa.days, fmt_f(sa.money as f64), sa.own_heroes, sa.enemy_heroes, sa.monsters, sa.own_buildings, sa.enemy_buildings), (sb.days, fmt_f(sb.money as f64), sb.own_heroes, sb.enemy_heroes, sb.monsters, sb.own_buildings, sb.enemy_buildings), "{dir}: statistics");
            // Threads at a template thread's command, and those made from
            // the node numbers (orignodes.rs), read back where they stood.
            let pos: Vec<(String, Option<usize>)> = w.mission.thread_positions().into_iter().map(|t| (t.0, t.1)).collect();
            let back: Vec<(String, Option<usize>)> = l2.world.mission.thread_positions().into_iter().map(|t| (t.0, t.1)).collect();
            assert!(back.iter().all(|t| pos.contains(t)), "{dir}: threads {back:?} not among {pos:?}");
            let at_tpl = l.template.threads.len().min(pos.iter().filter(|t| l.template.threads.iter().any(|s| s.owner == t.0 && Some(s.index) == t.1)).count());
            assert!(back.len() >= at_tpl, "{dir}: {} threads read back, {at_tpl} at template threads", back.len());
            eprintln!("{dir}: threads {pos:?} -> {back:?}");
            eprintln!("{dir}: {} lines equal, notes {:?}", a.len(), wr.notes);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod thread_tests {
    use super::*;
    use std::sync::Arc;

    /// `M2_THREAD_PAIR=A;B`: B is the game's own save of a game loaded from
    /// A and played on. Every thread of B whose list has a thread in A at
    /// or before it is made from A's and equals B's but for the deepest
    /// frame's state.
    /// `{eval N a b c v}` → `{eval N a b c}`.
    fn regex_lite_outer(s: &str) -> String {
        s.split("{eval ")
            .enumerate()
            .map(|(i, p)| {
                if i == 0 {
                    return p.to_owned();
                }
                let j = p.find('}').unwrap();
                let v: Vec<&str> = p[..j].split(' ').collect();
                format!("{{eval {}{}", v[..v.len().min(4)].join(" "), &p[j..])
            })
            .collect()
    }

    /// Threads written from the atom numbers: single_01's randomizer at
    /// its `delay_days` (top level), and, with a `delay` put into its first
    /// `if` body, inside that body (orignodes.rs; script.dll eStack
    /// 0x10016210, store 0x100153b0) [O; the nested layout I: no game save
    /// has one].
    #[test]
    fn synth_threads_top_level_and_nested() {
        use m2_game::mission::Cmd;
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = World::load(Arc::new(vfs), "map/single_missions/single_01", 0.0, 1).unwrap();
        // Waiting until the next day: 4 of its 5 days counted.
        let top = w.synth_thread("randomizer", &[1], w.now() + 1000).unwrap();
        let evals: Vec<&str> = top.lines().map(str::trim).filter(|l| l.starts_with("{eval") || l.starts_with("{params") || l.starts_with("{data")).collect();
        assert_eq!(evals, ["{params 1 0 0}", "{eval 351 0 1 0}", "{eval 353 0 1 1}", "{eval 384 0 0 0 -1}", "{eval 370 0 0 0 -1}", "{eval 365 0 0 0}", "{eval 363 0 1 0 4}", "{data error}", "{data int 5}"], "{top}");
        // A `delay 3` before the first `if` body's command: the body's
        // atoms do not move (the delay is the last atoms counted), the
        // thread waits at [3, 0].
        let mut script = (*w.mission.script).clone();
        let t = script.triggers.iter_mut().find(|t| t.name == "randomizer").unwrap();
        if let Cmd::If { body, .. } = &mut t.actions[3] {
            body.insert(0, Cmd::Delay(3.0));
        }
        w.mission.script = Arc::new(script);
        let nested = w.synth_thread("randomizer", &[3, 0], w.now() + 1000).unwrap();
        let evals: Vec<&str> = nested.lines().map(str::trim).filter(|l| l.starts_with("{eval") || l.starts_with("{params") || l.starts_with("{data")).collect();
        // The `if` (370) now takes 16 atoms: the next at 386; its body
        // block 374, the term 375..378, the delay 379, the command 381.
        assert_eq!(evals, ["{params 2 0 0}", "{eval 351 0 1 0}", "{eval 353 0 1 1}", "{eval 386 0 0 0 -1}", "{eval 374 3 1 1}", "{eval 381 3 0 0}", "{eval 379 3 1 0 2}", "{data error}", "{data error}", "{data error}", "{data int 3}"], "{nested}");
    }

    #[test]
    fn threads_made_from_an_earlier_position() {
        let Ok(pair) = std::env::var("M2_THREAD_PAIR") else { return };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let key = crate::game::orig_key(&vfs).unwrap();
        let (a, b) = pair.split_once(';').unwrap();
        let la = World::from_original(vfs.clone(), &m2_origsave::OrigSave::open(std::path::Path::new(a), &key).unwrap(), 0.0, 7).unwrap();
        let lb = World::from_original(vfs.clone(), &m2_origsave::OrigSave::open(std::path::Path::new(b), &key).unwrap(), 0.0, 7).unwrap();
        let strip = |s: &str| -> String {
            // Drop the deepest frame's state and whitespace.
            let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
            let i = s.rfind("{eval").unwrap();
            let j = i + s[i..].find('}').unwrap();
            let head: Vec<&str> = s[i..j].split(' ').take(5).collect();
            format!("{}{}{}", &s[..i], head.join(" "), &s[j..])
        };
        let mut made = 0;
        for tb in &lb.template.threads {
            let Some(ta) = la.template.threads.iter().filter(|t| t.owner == tb.owner && t.index <= tb.index).max_by_key(|t| t.index) else { continue };
            let text = la.world.thread_text(ta, tb.index, la.world.now() + 1000, lb.template.info.day - la.template.info.day).unwrap_or_else(|| panic!("{} {} from {}", tb.owner, tb.index, ta.index));
            // Outer `delay_days` counters are [U]: compared without them.
            let norm = |s: String| -> String { regex_lite_outer(&s) };
            assert_eq!(norm(strip(&text).replace("\"", "")), norm(strip(&String::from_utf8_lossy(&tb.text)).replace("\"", "")), "{} {} from {}", tb.owner, tb.index, ta.index);
            made += 1;
        }
        eprintln!("{made} threads made");
        assert!(made > 0);
    }
}

/// The `.emotiocons` block of an entity (EmotionsManager Store 0x4ed930):
/// none for the empty emotion.
fn emotion_text(em: &super::emotion::Emotions) -> Option<String> {
    let name = super::emotion::NAMES[em.cur? as usize];
    Some(format!("{{\".emotiocons\" {{emotion {}}}\r\n\t}}", q(name)))
}
