//! Inventory items: weapons, armour and bottles, the stat block they add to
//! their owner (the RPG *cache* block) and where their numbers come from.
//! Traced from Majesty2.exe with REA; see docs/gameplay.md §7.5.
//!
//! * `Game::M2Inventory` (ctor 0x6489d0) owns the cache block. It handles
//!   ten events (0x6ad09a..0x6ad0c0, handler 0x647e60): str, agi, int, sta,
//!   maxHealth, maxMana and `dps[ch]`, `defence[ch]` are *added*
//!   (`cache = f32(cache + v)`); movement and frequencyFactor are
//!   *multiplied* (`cache = f32(cache * v)`).
//! * Adding an item (M2Inventory::AddItem 0x6483c0) sends the item's
//!   `EffectorParams` through those events (0x646710), one event per
//!   non-zero field in block order; removing it (0x648640) sends the
//!   reverse (0x646bb0).
//! * An item's EffectorParams is an RPGParams block read by the rpg_params
//!   loader 0x451700 (`Params` of `unit_decour.xml`), so the keys are the
//!   rpg_params ones (`dps_hth`, `defence_range`, `maxHealth`...).
//! * The def's `m2inventory {allItems ...}` lists the items a unit starts
//!   with: `{"Weapon" {weapon_name n}}` and `{"Armour" {type class grade}}`.
//!   Guards carry `sitizen_guard_halberd_01` (dps_hth 1) and towers
//!   `tower_bow` (dps_range 8): these are the "guard bonuses".
//! * Buying a weapon (BuyWeaponOrderCallback 0x580e30) removes the worn
//!   `Weapon` and every `Enchant` whose type (+0x11c) is not 8 (static),
//!   then adds a copy of the bought weapon; buying armour (0x585290)
//!   removes the worn `Armour` and adds the new one.
//! * A HealthPotion (use 0x6506e0) leaves the inventory and sets health to
//!   `((cur / max) * 100 + effect) * max * 0.01`.

use std::collections::{BTreeMap, HashMap};

use m2_sim::combat::Stats;
use m2_sim::num::st;
use m2_txml::{Node, Value};
use m2_vfs::Vfs;
use serde::{Deserialize, Serialize};

/// The neutral cache block: nothing added, movement and frequency 1.
pub const NEUTRAL: Stats = Stats { stat: [0.0; 4], max_health: 0.0, max_mana: 0.0, movement: 1.0, dps: [0.0; 3], defence: [0.0; 3], frequency_factor: 1.0 };

/// One weapon of `unit_decour.xml` (`Weapons/WeaponGroup/Weapon`).
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponDef {
    pub name: String,
    pub group: String,
    /// `cost`: the shop price (CommodityWeapon GetCost 0x43fca0) and the
    /// value the purchaser compares (0x4fa9c0).
    pub cost: f32,
    /// `timeDiff`: ComputeHit's divisor is `ff * timeDiff` (1 in every
    /// shipped weapon).
    pub time_diff: f32,
    pub params: Stats,
    /// `gui_name`: the item's icon in panels and shops (e.g.
    /// `img_sell_bows_1`); empty when the data has none.
    pub gui_name: String,
}

/// One armour grade of a unit class (`Units/Unit/Armour/Set`).
#[derive(Debug, Clone, PartialEq)]
pub struct ArmourDef {
    pub grade: i32,
    pub cost: f32,
    pub params: Stats,
    /// `gui_name`: the icon (e.g. `img_sell_leather_4`); may be empty.
    pub gui_name: String,
}

/// A unit class of `unit_decour.xml`: the weapon groups it can use and its
/// armour grades.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnitDecour {
    pub weapon_groups: Vec<String>,
    pub armour: BTreeMap<i32, ArmourDef>,
}

/// `gamedata/units/unit_decour.xml`, every mounted copy merged.
#[derive(Debug, Clone, Default)]
pub struct Decour {
    /// Weapons by lower-case name.
    pub weapons: HashMap<String, WeaponDef>,
    /// Unit classes by lower-case class name.
    pub units: HashMap<String, UnitDecour>,
}

/// An item `Params` block as the rpg_params loader reads it, as a cache
/// delta (absent keys: 0; movement and frequency 1 when absent).
pub fn params_of(n: Option<&Node>) -> Stats {
    let Some(n) = n else { return Stats { movement: 0.0, frequency_factor: 0.0, ..NEUTRAL } };
    let r = m2_def::RpgParams::from_node(n);
    let raw = |k: &str| r.raw.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|v| v.1);
    Stats {
        stat: [r.strength, r.agility, r.intellect, r.stamina],
        max_health: r.max_health,
        max_mana: r.max_mana,
        movement: raw("movement").unwrap_or(1.0),
        dps: [r.dps_hth, r.dps_range, r.dps_magic],
        defence: [r.defence_hth, r.defence_range, r.defence_magic],
        frequency_factor: raw("frequencyFactor").unwrap_or(1.0),
    }
}

fn f(n: &Node, k: &str) -> Option<f32> {
    n.value(k).and_then(Value::as_f32)
}

fn s(n: &Node, k: &str) -> Option<String> {
    n.value(k).and_then(Value::as_str).map(str::to_owned)
}

impl Decour {
    pub const PATH: &'static str = "gamedata/units/unit_decour.xml";

    /// Every copy in mount order. A class seen again reuses its record (the
    /// Unit loader 0x712b20 looks the class up with 0x716220) and an armour
    /// grade seen again replaces the earlier one (Set loader 0x712250, keyed
    /// by `grade`); weapons are keyed by name the same way [inferred]. The
    /// recorded damage on a warrior (grade 0: copy 0 says defence 0, copy 1
    /// says 20) matches only the later copy.
    pub fn load(vfs: &Vfs) -> Result<Decour, m2_txml::TxmlError> {
        let mut d = Decour::default();
        for data in vfs.read_merged(Self::PATH).unwrap_or_default() {
            d.merge(&m2_txml::parse_any(&data)?);
        }
        Ok(d)
    }

    /// Merge one parsed copy.
    pub fn merge(&mut self, root: &Node) {
        for ws in root.children_named("Weapons") {
            for g in ws.children_named("WeaponGroup") {
                let group = s(g, "name").unwrap_or_default();
                for w in g.children_named("Weapon") {
                    let Some(name) = s(w, "name") else { continue };
                    let def = WeaponDef { name: name.clone(), group: group.clone(), cost: f(w, "cost").unwrap_or(0.0), time_diff: f(w, "timeDiff").unwrap_or(1.0), params: params_of(w.child("Params")), gui_name: s(w, "gui_name").unwrap_or_default() };
                    self.weapons.insert(name.to_ascii_lowercase(), def);
                }
            }
        }
        for us in root.children_named("Units") {
            for u in us.children_named("Unit") {
                let Some(class) = s(u, "class") else { continue };
                let rec = self.units.entry(class.to_ascii_lowercase()).or_default();
                for uw in u.children_named("UseableWeapons") {
                    if let Some(g) = s(uw, "weapongroup") {
                        if !rec.weapon_groups.iter().any(|x| x.eq_ignore_ascii_case(&g)) {
                            rec.weapon_groups.push(g);
                        }
                    }
                }
                for a in u.children_named("Armour") {
                    for set in a.children_named("Set") {
                        let grade = f(set, "grade").unwrap_or(0.0) as i32;
                        rec.armour.insert(grade, ArmourDef { grade, cost: f(set, "cost").unwrap_or(0.0), params: params_of(set.child("Params")), gui_name: s(set, "gui_name").unwrap_or_default() });
                    }
                }
            }
        }
    }

    pub fn weapon(&self, name: &str) -> Option<&WeaponDef> {
        self.weapons.get(&name.to_ascii_lowercase())
    }

    pub fn armour(&self, class: &str, grade: i32) -> Option<&ArmourDef> {
        self.units.get(&class.to_ascii_lowercase())?.armour.get(&grade)
    }

    /// Can a unit of `class` wield `weapon`? 0x7129d0 walks the class's
    /// usable weapon groups and their weapons by name.
    pub fn can_use(&self, class: &str, weapon: &str) -> bool {
        let (Some(u), Some(w)) = (self.units.get(&class.to_ascii_lowercase()), self.weapon(weapon)) else { return false };
        u.weapon_groups.iter().any(|g| g.eq_ignore_ascii_case(&w.group))
    }
}

/// Bottle kinds of `set/inventory/bottles.set` (`bottle_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BottleKind {
    HealthPotion,
    ManaPotion,
}

/// One bottle of `set/inventory/bottles.set`.
#[derive(Debug, Clone, PartialEq)]
pub struct BottleDef {
    pub kind: BottleKind,
    /// `editorname`, which shops.set names (`{Bottle healthpotion_0}`).
    pub name: String,
    /// `effect` (HealthPotion +0x110, reader 0x6504b0): health percent
    /// points restored.
    pub effect: f32,
    /// `cost "money" n`: the item's own price, the value the purchaser
    /// counts for an owned bottle (0x4fb020 -> 0x4b1120).
    pub cost: f32,
}

/// `set/inventory/bottles.set`.
#[derive(Debug, Clone, Default)]
pub struct Bottles {
    pub list: Vec<BottleDef>,
}

impl Bottles {
    pub const PATH: &'static str = "set/inventory/bottles.set";

    pub fn load(vfs: &Vfs) -> Bottles {
        let Ok(data) = vfs.read(Self::PATH) else { return Bottles::default() };
        Self::parse(&data)
    }

    pub fn parse(data: &[u8]) -> Bottles {
        let mut list = Vec::new();
        let Ok(doc) = m2_sdl::parse(data) else { return Bottles::default() };
        for w in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("bottle_wrap")) {
            let kind = match w.child("bottle_type").and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str) {
                Some(k) if k.eq_ignore_ascii_case("HealthPotion") => BottleKind::HealthPotion,
                Some(k) if k.eq_ignore_ascii_case("ManaPotion") => BottleKind::ManaPotion,
                _ => continue,
            };
            let Some(cb) = w.child("concrete_bottle") else { continue };
            let name = cb
                .child("bottle_base")
                .and_then(|b| b.child("inventory_base"))
                .and_then(|i| i.child("editorname"))
                .and_then(|e| e.value(0))
                .and_then(m2_sdl::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let effect = cb.child("effect").and_then(|e| e.value(0)).and_then(m2_sdl::Value::as_f64).unwrap_or(0.0) as f32;
            let cost = cb
                .child("bottle_base")
                .and_then(|b| b.child("cost"))
                .and_then(|c| {
                    let v: Vec<&m2_sdl::Value> = c.values().collect();
                    v.chunks(2).find(|p| p[0].as_str().is_some_and(|k| k.eq_ignore_ascii_case("money"))).and_then(|p| p.get(1)).and_then(|x| x.as_f64())
                })
                .unwrap_or(0.0) as f32;
            list.push(BottleDef { kind, name, effect, cost });
        }
        Bottles { list }
    }

    pub fn get(&self, name: &str) -> Option<&BottleDef> {
        self.list.iter().find(|b| b.name.eq_ignore_ascii_case(name))
    }
}

/// An item in an inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Item {
    /// `Game::Weapon` by weapon name.
    Weapon(String),
    /// `Game::Armour`: the unit class and the grade (`{type class grade}`).
    Armour { class: String, grade: i32 },
    /// A bottle: its kind, its shops.set name, its effect and its price.
    Bottle { kind: BottleKind, name: String, effect: f32, cost: f32 },
    /// `Game::Artefact` (vt 0x8ad5b4, ctor 0x64c9d0): name +0x114, perk
    /// +0x118. Activate (vt+0x28, 0x64d380) adds the perk to the owner
    /// (PerkExt::Add 0x66dfc0), Deactivate (0x64d400) removes it.
    Artefact { name: String, perk: String },
    /// `Game::Elixir` (a Bottle, vt 0x8ad88c, ctors 0x64d960 / 0x64dbf0):
    /// perk +0x114, type +0x118 (table 0x8ad800). Use (vt+0x28, 0x64e0e0)
    /// adds the perk, plays `use_elexir` on `head_fx_point` and leaves the
    /// inventory (0x648640).
    Elixir { name: String, kind: u8, perk: String },
    /// `Game::Enchant` (vt 0x89204c, ctor 0x4f8e50): name +0x114, perk
    /// +0x118, type +0x11c (5 help, 6 buff, 7 attack, 8 static; the
    /// Purchaser's need ids). Activate (0x4f95d0): static adds the perk to
    /// the owner, attack hangs it on the worn weapon (+0x184 list,
    /// 0x4f9c90); help and buff do nothing.
    Enchant { name: String, kind: u8, perk: String },
}

/// Enchant types (`Enchant +0x11c`) = the Purchaser's need ids 5..8.
pub const ENCHANT_HELP: u8 = 5;
pub const ENCHANT_BUFF: u8 = 6;
pub const ENCHANT_ATTACK: u8 = 7;
pub const ENCHANT_STATIC: u8 = 8;

/// The artefacts, elixirs and enchants of `gamedata/units/unit_*.xml`
/// (every mounted copy, a later name replacing an earlier one): each names
/// the perk it gives (perks.xml).
#[derive(Debug, Clone, Default)]
pub struct PerkItems {
    /// Artefact name -> perk.
    pub artefacts: Vec<(String, String)>,
    /// Elixir name -> (type id of table 0x8ad800, perk).
    pub elixirs: Vec<(String, u8, String)>,
    /// Enchant name -> (type 5..8, perk).
    pub enchants: Vec<(String, u8, String)>,
}

/// Elixir type names of table 0x8ad800, index = id.
pub const ELIXIR_TYPES: [&str; 9] =
    ["wisdom", "strength", "accuracy", "melee_prot", "range_prot", "magic_prot", "speed", "antipoison", "regeneration"];

/// Enchant type names (`enchant_help` 5 .. `enchant_static` 8).
pub fn enchant_type(name: &str) -> Option<u8> {
    match name.to_ascii_lowercase().as_str() {
        "enchant_help" => Some(ENCHANT_HELP),
        "enchant_buff" => Some(ENCHANT_BUFF),
        "enchant_attack" => Some(ENCHANT_ATTACK),
        "enchant_static" => Some(ENCHANT_STATIC),
        _ => None,
    }
}

impl PerkItems {
    pub fn load(vfs: &Vfs) -> PerkItems {
        fn put<T>(v: &mut Vec<(String, T)>, name: &str, t: T)
        where
            T: Clone,
        {
            match v.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some(x) => x.1 = t,
                None => v.push((name.to_owned(), t)),
            }
        }
        let s = |n: &m2_txml::Node, k: &str| n.value(k).and_then(Value::as_str).map(str::to_owned);
        let mut art: Vec<(String, String)> = Vec::new();
        let mut eli: Vec<(String, (u8, String))> = Vec::new();
        let mut enc: Vec<(String, (u8, String))> = Vec::new();
        for d in vfs.read_merged("gamedata/units/unit_artefacts.xml").unwrap_or_default() {
            let Ok(r) = m2_txml::parse_any(&d) else { continue };
            for a in r.children_named("Artefact") {
                if let (Some(n), Some(p)) = (s(a, "name"), s(a, "perk")) {
                    put(&mut art, &n, p);
                }
            }
        }
        for d in vfs.read_merged("gamedata/units/unit_elixirs.xml").unwrap_or_default() {
            let Ok(r) = m2_txml::parse_any(&d) else { continue };
            for a in r.children_named("Elixir") {
                let ty = s(a, "type").and_then(|t| ELIXIR_TYPES.iter().position(|x| x.eq_ignore_ascii_case(&t)));
                if let (Some(n), Some(p), Some(t)) = (s(a, "name"), s(a, "perk"), ty) {
                    put(&mut eli, &n, (t as u8, p));
                }
            }
        }
        for d in vfs.read_merged("gamedata/units/unit_enchants.xml").unwrap_or_default() {
            let Ok(r) = m2_txml::parse_any(&d) else { continue };
            for a in r.children_named("Enchant") {
                if let (Some(n), Some(p), Some(t)) = (s(a, "name"), s(a, "perk"), s(a, "type").and_then(|t| enchant_type(&t))) {
                    put(&mut enc, &n, (t, p));
                }
            }
        }
        PerkItems {
            artefacts: art,
            elixirs: eli.into_iter().map(|(n, (t, p))| (n, t, p)).collect(),
            enchants: enc.into_iter().map(|(n, (t, p))| (n, t, p)).collect(),
        }
    }

    /// The item of an artefact, elixir or enchant name, whichever list has it.
    pub fn item(&self, name: &str) -> Option<Item> {
        if let Some((n, p)) = self.artefacts.iter().find(|a| a.0.eq_ignore_ascii_case(name)) {
            return Some(Item::Artefact { name: n.clone(), perk: p.clone() });
        }
        if let Some((n, t, p)) = self.elixirs.iter().find(|a| a.0.eq_ignore_ascii_case(name)) {
            return Some(Item::Elixir { name: n.clone(), kind: *t, perk: p.clone() });
        }
        self.enchants.iter().find(|a| a.0.eq_ignore_ascii_case(name)).map(|(n, t, p)| Item::Enchant { name: n.clone(), kind: *t, perk: p.clone() })
    }

    /// The first elixir of type `kind` (the chest's and the script's lookup
    /// by type).
    pub fn elixir_of(&self, kind: u8) -> Option<Item> {
        self.elixirs.iter().find(|e| e.1 == kind).map(|(n, t, p)| Item::Elixir { name: n.clone(), kind: *t, perk: p.clone() })
    }
}

/// The perks an inventory keeps on its owner while carried: artefacts and
/// static enchants (Activate 0x64d380 / 0x4f95d0 case 8), in order.
pub fn carried_perks(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Artefact { perk, .. } => Some(perk.as_str()),
            Item::Enchant { kind: ENCHANT_STATIC, perk, .. } => Some(perk.as_str()),
            _ => None,
        })
        .collect()
}

/// The perks the worn weapon hands to the targets of harm actions: attack
/// enchants (0x4f9c90 puts them in Weapon +0x184; 0x4a2010, called from
/// 0x4a3820 when the action's alignment is harm, appends each one the
/// action does not already add as an addPerk effect, at most 8 effects).
/// Without a weapon nothing is hung (0x4f95d0 case 7 walks for one).
pub fn weapon_perks(items: &[Item]) -> Vec<&str> {
    if !items.iter().any(|i| matches!(i, Item::Weapon(_))) {
        return Vec::new();
    }
    items
        .iter()
        .filter_map(|i| match i {
            Item::Enchant { kind: ENCHANT_ATTACK, perk, .. } => Some(perk.as_str()),
            _ => None,
        })
        .take(5)
        .collect()
}

impl Item {
    /// The item's EffectorParams. Bottles carry an empty block (bottles.set
    /// `effectorparams {dps "" "" ""} ...`).
    pub fn params(&self, d: &Decour) -> Stats {
        let zero = Stats { movement: 0.0, frequency_factor: 0.0, ..NEUTRAL };
        match self {
            Item::Weapon(n) => d.weapon(n).map_or(zero, |w| w.params),
            Item::Armour { class, grade } => d.armour(class, *grade).map_or(zero, |a| a.params),
            Item::Bottle { .. } | Item::Artefact { .. } | Item::Elixir { .. } | Item::Enchant { .. } => zero,
        }
    }
}

/// The items a def starts with (`m2inventory {allItems ...}`), in order.
pub fn initial_items(def: &m2_def::EntityDef) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(inv) = def.component("m2inventory") else { return out };
    for all in inv.children().filter(|c| c.name.eq_ignore_ascii_case("allItems")) {
        for it in all.children() {
            if it.name.eq_ignore_ascii_case("Weapon") {
                if let Some(n) = it.child("weapon_name").and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str) {
                    out.push(Item::Weapon(n.to_owned()));
                }
            } else if it.name.eq_ignore_ascii_case("Armour") {
                if let Some(t) = it.child("type") {
                    let class = t.value(0).and_then(m2_sdl::Value::as_str).unwrap_or_default().to_owned();
                    let grade = t.value(1).and_then(m2_sdl::Value::as_f64).unwrap_or(0.0) as i32;
                    out.push(Item::Armour { class, grade });
                }
            }
        }
    }
    out
}

/// Send one EffectorParams block to a cache (0x646710 -> 0x647e60): each
/// non-zero field, in block order; `sign` -1 removes it (0x646bb0: the
/// additive fields as `-v`, the multiplicative ones as `f32(1 / v)`).
pub fn apply(cache: &mut Stats, p: &Stats, sign: f32) {
    let add = |c: &mut f32, v: f32| {
        if v != 0.0 {
            *c = st(*c as f64 + (sign * v) as f64);
        }
    };
    let mul = |c: &mut f32, v: f32| {
        if v != 0.0 {
            // 0x646bb0 sends `f32(1 / v)` for the multiplicative fields.
            let m = if sign > 0.0 { v } else { st(1.0 / v as f64) };
            *c = st(*c as f64 * m as f64);
        }
    };
    for i in 0..4 {
        add(&mut cache.stat[i], p.stat[i]);
    }
    add(&mut cache.max_health, p.max_health);
    add(&mut cache.max_mana, p.max_mana);
    mul(&mut cache.movement, p.movement);
    for i in 0..3 {
        add(&mut cache.dps[i], p.dps[i]);
    }
    for i in 0..3 {
        add(&mut cache.defence[i], p.defence[i]);
    }
    mul(&mut cache.frequency_factor, p.frequency_factor);
}

/// The cache block of an inventory: the neutral block with every item's
/// params added in inventory order.
pub fn cache_of(items: &[Item], d: &Decour) -> Stats {
    let mut c = NEUTRAL;
    for it in items {
        apply(&mut c, &it.params(d), 1.0);
    }
    c
}

/// The weapon's `timeDiff` (1 without a weapon).
pub fn time_diff(items: &[Item], d: &Decour) -> f32 {
    items.iter().find_map(|i| if let Item::Weapon(n) = i { d.weapon(n).map(|w| w.time_diff) } else { None }).unwrap_or(1.0)
}

/// The worn weapon's price (purchaser slot 2, 0x4fa9c0); 0 without one.
pub fn weapon_value(items: &[Item], d: &Decour) -> f32 {
    items.iter().find_map(|i| if let Item::Weapon(n) = i { d.weapon(n).map(|w| w.cost) } else { None }).unwrap_or(0.0)
}

/// The worn armour's value (purchaser slot 1, 0x4fb2b0) [inferred: its
/// grade's cost]; 0 without one.
pub fn armour_value(items: &[Item], d: &Decour) -> f32 {
    items.iter().find_map(|i| if let Item::Armour { class, grade } = i { d.armour(class, *grade).map(|a| a.cost) } else { None }).unwrap_or(0.0)
}

/// BuyWeaponOrderCallback 0x580e30 / BuyArmourOrderCallback 0x585290: the
/// worn item of the same kind leaves, the new one is appended (AddItem
/// appends to the per-type list, 0x6483c0).
pub fn equip(items: &mut Vec<Item>, new: Item) {
    match &new {
        Item::Weapon(_) => {
            if let Some(i) = items.iter().position(|x| matches!(x, Item::Weapon(_))) {
                items.remove(i);
            }
            // 0x580e30: every enchant that is not static leaves with it.
            items.retain(|x| !matches!(x, Item::Enchant { kind, .. } if *kind != ENCHANT_STATIC));
        }
        Item::Armour { .. } => {
            if let Some(i) = items.iter().position(|x| matches!(x, Item::Armour { .. })) {
                items.remove(i);
            }
        }
        Item::Bottle { .. } | Item::Artefact { .. } | Item::Elixir { .. } | Item::Enchant { .. } => {}
    }
    items.push(new);
}

/// HealthPotion use (0x6506e0): the new health value,
/// `((cur / max) * 100 + effect) * max * 0.01`, worked in the x87 register
/// and stored once to f32 as Health::SetValue's argument. Both constants
/// are f32 in memory (`fmul [0x880a30]` = 100.0, `fmul [0x881a90]` =
/// f32(0.01), asm ev_16942860b21ae3ec7dd384b289d98e9c949ee59d7ecdf2c4538898c4074130d9),
/// so the last factor is 0.009999999776, not 0.01.
pub fn potion_health(cur: f32, max: f32, effect: f32) -> f32 {
    let (c, m) = (cur as f64, max as f64);
    st(((c / m) * 100.0 + effect as f64) * m * (0.01f32 as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, values: &[(&str, Value)], children: Vec<Node>) -> Node {
        Node { name: name.into(), attributes: vec![], values: values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), children }
    }

    fn sample(def0: f32) -> Node {
        let params = |k: &str, v: f32| node("Params", &[(k, Value::Float(v))], vec![]);
        let w = node("Weapon", &[("name", Value::Str("sword_1".into())), ("cost", Value::Int(10)), ("timeDiff", Value::Int(1))], vec![params("dps_hth", 4.0)]);
        let g = node("WeaponGroup", &[("name", Value::Str("swords".into()))], vec![w]);
        let set = node("Set", &[("grade", Value::Int(0)), ("cost", Value::Int(10))], vec![params("defence_hth", def0)]);
        let unit = node("Unit", &[("class", Value::Str("hero_x".into()))], vec![node("UseableWeapons", &[("weapongroup", Value::Str("swords".into()))], vec![]), node("Armour", &[], vec![set])]);
        node("UnitDecour", &[], vec![node("Weapons", &[], vec![g]), node("Units", &[], vec![unit])])
    }

    #[test]
    fn later_copy_replaces_grade() {
        let mut d = Decour::default();
        d.merge(&sample(0.0));
        d.merge(&sample(20.0));
        assert_eq!(d.armour("HERO_X", 0).unwrap().params.defence[0], 20.0);
        assert_eq!(d.units["hero_x"].weapon_groups, vec!["swords".to_string()]);
        assert!(d.can_use("hero_x", "SWORD_1"));
        assert!(!d.can_use("hero_y", "sword_1"));
    }

    #[test]
    fn cache_adds_and_removes() {
        let mut d = Decour::default();
        d.merge(&sample(20.0));
        let mut items = vec![Item::Weapon("sword_1".into()), Item::Armour { class: "hero_x".into(), grade: 0 }];
        let c = cache_of(&items, &d);
        assert_eq!((c.dps, c.defence, c.movement, c.frequency_factor), ([4.0, 0.0, 0.0], [20.0, 0.0, 0.0], 1.0, 1.0));
        let mut c2 = c;
        apply(&mut c2, &items[0].params(&d), -1.0);
        assert_eq!(c2.dps, [0.0; 3]);
        equip(&mut items, Item::Weapon("sword_1".into()));
        assert_eq!(items.iter().filter(|i| matches!(i, Item::Weapon(_))).count(), 1);
        assert_eq!(weapon_value(&items, &d), 10.0);
        assert_eq!(armour_value(&items, &d), 10.0);
    }

    #[test]
    fn potion_restores_percent_points() {
        assert_eq!(potion_health(100.0, 400.0, 50.0), 300.0);
        assert_eq!(potion_health(390.0, 400.0, 50.0), 590.0); // Health clamps it to max
    }

    #[test]
    fn bottles_parse() {
        let b = Bottles::parse(br#"{bottle_wrap {bottle_type "HealthPotion"} {concrete_bottle {bottle_base {inventory_base {active 0} {editorname "healthpotion_0"}} {cost "money" 5 "wood" 0}} {effect 50}}}"#);
        assert_eq!(b.list, vec![BottleDef { kind: BottleKind::HealthPotion, name: "healthpotion_0".into(), effect: 50.0, cost: 5.0 }]);
    }
}
