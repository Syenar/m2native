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
        loop {
            let more: Vec<Id> = links.iter().filter(|(c, p, _)| removed.contains(p) && !removed.contains(c)).map(|l| l.0).collect();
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
                    if let Some(x) = exts.get(&e.id) {
                        self.patch_extenders(&mut ed, src, x, e, base);
                        self.patch_seller(&mut ed, src, x, e, &mut orders.borrow_mut());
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
        let mut buildings = 0;
        for e in &added {
            ed.insert(last_ent, format!("\r\n{}", self.entity_text(e)));
            ed.insert(last_ext, format!("\r\n{}", self.extenders_text(e)));
            if e.kind == Kind::Building {
                buildings += 1;
            }
        }
        if buildings > 0 {
            notes.push(format!("{buildings} buildings put up in play are written as their root entity only (the game adds a prototype's parts itself [U])"));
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

    fn patch_extenders(&self, ed: &mut Edits, src: &[u8], x: &Span, e: &super::Ent, base: Option<&super::origsave::AtLoad>) {
        if let Some(u) = x.child("unit") {
            if let Some(t) = u.path(&["personalcashcard", "treasurekeeper"]) {
                if let Some(txt) = money_text(src, t, e.gold) {
                    ed.replace(t, txt);
                }
            }
            if let Some(h) = e.home {
                if let Some(c) = u.child("owner_building") {
                    ed.replace(c, format!("{{owner_building {}}}", hex(h)));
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
        if let Some(d) = x.child("ideath") {
            if let Some(a) = d.child("is_alive") {
                ed.replace(a, format!("{{is_alive {}}}", e.alive as u8));
            }
        }
    }

    fn kingdom_name(&self, e: &super::Ent) -> Option<&str> {
        e.kingdom.and_then(|k| self.kingdoms.list.get(k)).map(|k| k.name.as_str())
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
        s += &format!("\t{}\r\n}}", health_text(e.max_hp, e.hp));
        s
    }

    fn extenders_text(&self, e: &super::Ent) -> String {
        let mut s = format!("{{extenders {}\r\n", hex(e.id));
        if e.kind == Kind::Unit {
            s += "\t{\"unit\"\r\n";
            if let Some(h) = e.home {
                s += &format!("\t\t{{building {}}}\r\n\t\t{{owner_building {}}}\r\n", hex(h), hex(h));
            }
            s += &format!("\t\t{{personalcashcard\r\n\t\t\t{{treasurekeeper\r\n\t\t\t\t\"money\" {}}}\r\n\t\t}}\r\n\t}}\r\n", fmt_f(e.gold as f64));
            if !e.fighter.items.is_empty() {
                s += &format!("\t{{\"m2inventory\"\r\n\t\t{}\r\n\t}}\r\n", allitems_text(e.id, &e.fighter.items));
            }
        } else {
            s += &format!("\t{{\"building\"\r\n\t\t{{in_build {}}}\r\n\t}}\r\n", e.in_build as u8);
        }
        s += "}";
        s
    }

    /// The seller's trade orders as the world holds them: hero orders
    /// (`hire`) and research (`magic.labs`), front first. A template order
    /// the world still holds at the same place keeps its text with the new
    /// `Progress`; others are dropped; new ones are written like the game's
    /// (TradeOrder store 0x44b110, seller store 0x589600).
    fn patch_seller(&self, ed: &mut Edits, src: &[u8], x: &Span, e: &super::Ent, out: &mut Orders) {
        let Some(sel) = x.child("entity_seller") else { return };
        out.sellers.insert(e.id);
        let text = |s: &Span| String::from_utf8_lossy(&src[s.start..=s.end]).into_owned();
        let tmpl: Vec<(&Span, String, String, Option<String>)> = sel
            .children
            .iter()
            .filter(|c| c.head == "tradeorder")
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
        for (owner, pc, waiting, _) in self.mission.thread_positions() {
            match tpl.threads.iter().find(|t| t.owner == owner && Some(t.index) == pc) {
                Some(t) => {
                    th += if th.is_empty() { " " } else { "\r\n\t\t" };
                    th += &String::from_utf8_lossy(&t.text);
                }
                None => lost.push(format!("{owner}@{pc:?}{}", if waiting { " (box)" } else { "" })),
            }
        }
        if !lost.is_empty() {
            notes.push(format!("script threads the game's node numbers are not known for, not written: {lost:?}"));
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

/// `m2 --headless [--map NAME | --orig-load DIR] --ticks N --orig-save OUT`:
/// play a world without a screen and write it as an original save.
pub fn headless(vfs: std::sync::Arc<m2_vfs::Vfs>, map: Option<&str>, load: Option<&std::path::Path>, ticks: u32, seed: u32, out: &std::path::Path) -> anyhow::Result<()> {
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
                format!("{:#x} {} hp {} / {} exp {} gold {} home {:?} items {}", e.id, e.def.name, g(e.hp), g(e.max_hp), g(e.fighter.level.exp), g(e.gold), e.home, e.fighter.items.len())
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
    /// health, experience, purses, homes, items, treasuries, day, clock,
    /// triggers, threads); a mission start written and read back too.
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
            let stats = w.stats.kingdoms.clone();
            let x = Extra { name: "t".into(), method: 2, systime: [2026, 1, 1, 0, 0, 0], camera: Some([1.0, 2.0, 40.0, 0.5]), stats: &stats, sshot: m2_origsave::sshot::write(&vec![0; 256 * 256 * 4]) };
            let wr = w.to_original(&l.template, &x);
            let out = tmp.join(format!("s{i}"));
            m2_origsave::write_save(&out, &key, &wr.files).unwrap();
            let back = OrigSave::open(&out, &key).unwrap();
            let l2 = World::from_original(vfs.clone(), &back, 0.0, 7).unwrap();
            let (a, b) = (summary(&w), summary(&l2.world));
            let diff: Vec<_> = a.iter().filter(|x| !b.contains(x)).chain(b.iter().filter(|x| !a.contains(x))).collect();
            assert!(diff.is_empty(), "{dir}: differs: {diff:#?}");
            let p = w.player.unwrap();
            let (sa, sb) = (&stats[p], &l2.world.stats.kingdoms[p]);
            assert_eq!((sa.days, fmt_f(sa.money as f64), sa.own_heroes, sa.enemy_heroes, sa.monsters, sa.own_buildings, sa.enemy_buildings), (sb.days, fmt_f(sb.money as f64), sb.own_heroes, sb.enemy_heroes, sb.monsters, sb.own_buildings, sb.enemy_buildings), "{dir}: statistics");
            assert_eq!(l2.world.mission.threads.len(), l.template.threads.len().min(w.mission.thread_positions().iter().filter(|t| l.template.threads.iter().any(|s| s.owner == t.0 && Some(s.index) == t.1)).count()));
            eprintln!("{dir}: {} lines equal, notes {:?}", a.len(), wr.notes);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
