//! `Game::Trading`: the shop and commodity data of `set/trading/shops.set`.
//!
//! The file is one `Game::Trading::ShopsVector` read by the generic DDA vector
//! loader (`xDda::xService::Load`, from `LoadGlobalTradingSettings` 0x587940,
//! path getter 0x57b390, wrapper 0x588070). Each top-level node is one
//! `Game::Trading::Shop` (DDA 0x44d470): `entity_id`, `version`, then one
//! section per commodity type, looked up by name (`xDda::SublevelBegin`), so
//! section order in the file does not matter; the shop keeps 15 price lists
//! (+0x230, one per [`CommodityType`]) and visits them in type order.
//! Commodities keep file order inside a section.

use super::sdl;
use super::treasure::{self, Treasure};
use m2_sdl::{Node, Value};

/// The file the shops come from (0x57b390).
pub const SHOPS_PATH: &str = "set/trading/shops.set";

/// `Game::Trading::CommodityType` (name table 0x89db70, registered at 0x8699a0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CommodityType {
    Units = 0,
    Buildings = 1,
    UnitUpgrade = 2,
    Inventions = 3,
    TemporaryAction = 4,
    Lord = 5,
    Potions = 6,
    Weapon = 7,
    Rest = 8,
    Experience = 9,
    Armour = 10,
    Actions = 11,
    Elixir = 12,
    Artefact = 13,
    Enchant = 14,
}

impl CommodityType {
    /// All 15 types in enum order (the order the shop DDA visits them).
    pub const ALL: [CommodityType; 15] = [
        CommodityType::Units,
        CommodityType::Buildings,
        CommodityType::UnitUpgrade,
        CommodityType::Inventions,
        CommodityType::TemporaryAction,
        CommodityType::Lord,
        CommodityType::Potions,
        CommodityType::Weapon,
        CommodityType::Rest,
        CommodityType::Experience,
        CommodityType::Armour,
        CommodityType::Actions,
        CommodityType::Elixir,
        CommodityType::Artefact,
        CommodityType::Enchant,
    ];

    /// Section name in shops.set (0x89db70 table).
    pub fn name(self) -> &'static str {
        match self {
            CommodityType::Units => "units",
            CommodityType::Buildings => "buildings",
            CommodityType::UnitUpgrade => "unit_upgrade",
            CommodityType::Inventions => "inventions",
            CommodityType::TemporaryAction => "temporary_action",
            CommodityType::Lord => "lord",
            CommodityType::Potions => "potions",
            CommodityType::Weapon => "weapon",
            CommodityType::Rest => "rest",
            CommodityType::Experience => "experience",
            CommodityType::Armour => "armour",
            CommodityType::Actions => "actions",
            CommodityType::Elixir => "elixir",
            CommodityType::Artefact => "artefact",
            CommodityType::Enchant => "enchant",
        }
    }

    /// Section name to type (`xEnumWithNames::Find` by name, 0x58ca20).
    pub fn from_name(s: &str) -> Option<CommodityType> {
        Self::ALL.iter().copied().find(|t| t.name() == s)
    }
}

/// `xIo::xRepository::FolderType`, the content version of a shop or commodity
/// (name table 0x89c2f8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Version {
    #[default]
    Original = 0,
    Expansion1 = 1,
    Expansion2 = 2,
    Expansion3 = 3,
    Paypack1 = 4,
    Paypack2 = 5,
    Paypack3 = 6,
    Paypack4 = 7,
}

impl Version {
    /// The name written in data (`original`, `expansion_1`, ..., `paypack_4`).
    pub fn name(self) -> &'static str {
        match self {
            Version::Original => "original",
            Version::Expansion1 => "expansion_1",
            Version::Expansion2 => "expansion_2",
            Version::Expansion3 => "expansion_3",
            Version::Paypack1 => "paypack_1",
            Version::Paypack2 => "paypack_2",
            Version::Paypack3 => "paypack_3",
            Version::Paypack4 => "paypack_4",
        }
    }

    /// Name to version.
    pub fn from_name(s: &str) -> Option<Version> {
        [
            Version::Original,
            Version::Expansion1,
            Version::Expansion2,
            Version::Expansion3,
            Version::Paypack1,
            Version::Paypack2,
            Version::Paypack3,
            Version::Paypack4,
        ]
        .into_iter()
        .find(|v| v.name() == s)
    }
}

/// `Prerequesities` of a commodity (building, action, item and enchant
/// commodities) or one level of `"Upgrades prerequsity"`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Prerequisites {
    /// `{gold N}` (kingdom gold needed; 0 everywhere in the shipped file).
    pub gold: Option<f32>,
    /// `{"heroes count" N}` (0 everywhere in the shipped file).
    pub heroes_count: Option<i64>,
    /// `{buildings "a b"}`: building entity names, split at spaces
    /// (`castle_3`, `guild_warrior_1`: name with an upgrade-level suffix).
    pub buildings: Vec<String>,
    /// `{invention X}`: inventions that must be researched.
    pub inventions: Vec<String>,
    /// The mission's `quest_helper {quest_id {value Q}}` (never in
    /// shops.set): CommodityQuestHelper::IsAllowed (0x43d420, one of the
    /// checks of 0x4ce5c0) passes only when quest Q's state (+0xc) is 1,
    /// Victory; a quest it cannot find fails too; empty or " " passes [O].
    pub quest: Option<String>,
}

impl Prerequisites {
    fn load(n: &Node) -> Prerequisites {
        let mut p = Prerequisites::default();
        for c in n.children() {
            let key = c.name.to_ascii_lowercase();
            match key.as_str() {
                "gold" => p.gold = sdl::f32_at(c, 0),
                "heroes count" => p.heroes_count = sdl::i64_at(c, 0),
                "buildings" => {
                    for s in sdl::strings(c) {
                        p.buildings.extend(s.split_whitespace().map(str::to_string));
                    }
                }
                "invention" => p.inventions.extend(sdl::strings(c)),
                _ => {}
            }
        }
        p
    }
}

/// An invention's `prerequsity {"Buildings count" {building B} {count N}}`
/// (`Game::Trading::CommodityBuildingCountHelper`, vtable 0x8855d0).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildingsCount {
    /// `{building B}`; absent in 161 of 164 entries ([I] the shop's own building).
    pub building: Option<String>,
    /// `{count N}`.
    pub count: i64,
}

/// The type-specific part of a commodity.
#[derive(Debug, Clone, PartialEq)]
pub enum CommodityKind {
    /// `Game::Trading::CommodityBuilding` (DDA 0x4cf510, GetCost 0x4ce130).
    Building {
        /// `{Entity e}`.
        entity: String,
        /// `{"Max count" n}` (how many the kingdom may own).
        max_count: Option<i64>,
        /// `{"Max upgrade" n}` (applied to the building class, 0x4cf510 logs
        /// "changing max upgrade level limitation for building").
        max_upgrade: Option<i64>,
        prerequisites: Prerequisites,
        /// `{"Upgrades prerequsity" {"1" {buildings x}} ...}`: per upgrade level.
        upgrade_prerequisites: Vec<(i64, Prerequisites)>,
    },
    /// `Game::Trading::CommodityUnit` (DDA 0x4414f0): hero recruiting.
    Unit {
        entity: String,
        max_count: Option<i64>,
        /// `{"Need population points"}` flag (present in 6 entries, twice in some).
        need_population_points: bool,
        /// `{buildings b}`: extra building requirement (3 entries).
        buildings: Option<String>,
    },
    /// `Game::Trading::CommodityUnitUpgrade` (DDA 0x4cd730, GetCost 0x4cd430).
    UnitUpgrade { base_entity: String, target_entity: String },
    /// `Game::Trading::CommodityInvention` (DDA 0x4459b0, GetCost 0x444bf0: the
    /// cost comes from the invention definition, not from shops.set).
    Invention { invention: String, buildings_count: Vec<BuildingsCount>, buildings: Vec<String> },
    /// `Game::Trading::CommodityTemporaryAction` (DDA 0x442000).
    TemporaryAction { action: String, work_time: Option<f32>, pets_cast_count: Option<i64>, fx_name: Option<String> },
    /// `Game::Trading::CommodityAction` (DDA 0x449340).
    Action { action: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityPotion` (DDA 0x443b30): `{Bottle b}`.
    Potion { bottle: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityWeapon` (DDA 0x440350, GetCost 0x43fca0: price
    /// from the weapon definition).
    Weapon { weapon: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityArmour` (DDA 0x448a50, GetCost 0x4484d0).
    Armour { armour: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityElixir` (DDA 0x447780).
    Elixir { elixir: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityArtefact` (DDA 0x447f40).
    Artefact { artefact: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityEnchant` (DDA 0x446f70).
    Enchant { enchant: String, prerequisites: Prerequisites },
    /// `Game::Trading::CommodityRest` (DDA 0x442ca0).
    Rest { healing_time: Option<f32>, resting_time: Option<f32> },
    /// `Game::Trading::CommodityLord` (DDA 0x444770, GetCost 0x444000); no
    /// shipped shop sells one. The raw node is kept.
    Lord { raw: Node },
    /// `Game::Trading::CommodityExperience`; no shipped shop sells one.
    Experience { raw: Node },
}

/// One commodity of a shop section (`Game::Trading::Commodity`, vtable 0x89dbfc).
#[derive(Debug, Clone, PartialEq)]
pub struct Commodity {
    /// The node head (the commodity id). Seven shipped entries are written
    /// `{## "name" ...}`: their head is `##` ([U] whether io.dll treats this
    /// as a disabled entry); the following string is in `marked_name`.
    pub name: String,
    /// For `{## "name" ...}` entries: the quoted name after `##`.
    pub marked_name: Option<String>,
    /// `{version v}` (Commodity +4, DDA 0x58cf10).
    pub version: Version,
    /// `{Cost {money} {"count money" n}}` (Commodity +0x5c, a TreasureKeeper read
    /// by the DDA sublevel 0x4b19a0); `None` when the entry has no Cost block
    /// (the game then keeps the default-constructed keeper).
    pub cost: Option<Treasure>,
    /// `{"Production time" t}` (Commodity +0xa4, getter slot 5 0x58c610).
    pub production_time: Option<f32>,
    pub kind: CommodityKind,
    /// `is_enabled` (Commodity +0xe0, the bool at +0x104): 0x58c8b0, the
    /// commodity's own visibility test, needs it with the commodity's and
    /// the shop's versions [O]. shops.set never sets it (true); a mission
    /// file can ([`Shops::apply_mission`]).
    pub enabled: bool,
}

impl Commodity {
    /// The cost as the base getter returns it (slot 6 0x58c620: a copy of +0x5c);
    /// a missing Cost block reads as an empty keeper (no kind present, 0).
    pub fn base_cost(&self) -> Treasure {
        self.cost.unwrap_or(Treasure::empty())
    }

    /// The commodity's money price from shops.set (0 when absent).
    pub fn money(&self) -> f32 {
        self.base_cost().get(treasure::Kind::Money)
    }
}

/// One shop (`Game::Trading::Shop`, DDA 0x44d470).
#[derive(Debug, Clone, PartialEq)]
pub struct Shop {
    /// The node head.
    pub name: String,
    /// `{entity_id e}` (Shop +0x26c): the building entity that sells.
    pub entity_id: String,
    /// `{version v}` (Shop +0xc).
    pub version: Version,
    /// The 15 price lists (Shop +0x230), indexed by [`CommodityType`].
    pub lists: Vec<Vec<Commodity>>,
}

impl Shop {
    /// The price list of one commodity type.
    pub fn list(&self, t: CommodityType) -> &[Commodity] {
        &self.lists[t as usize]
    }

    /// Find a commodity by id in one list (exact name).
    pub fn find(&self, t: CommodityType, name: &str) -> Option<&Commodity> {
        self.list(t).iter().find(|c| c.name == name)
    }
}

/// Every shop of shops.set (`Game::Trading::ShopsVector` vtable 0x89c5ac).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shops {
    pub shops: Vec<Shop>,
}

/// Loading errors.
#[derive(Debug, thiserror::Error)]
pub enum ShopsError {
    #[error("vfs: {0}")]
    Vfs(#[from] m2_vfs::VfsError),
    #[error("sdl: {0}")]
    Sdl(#[from] m2_sdl::ParseError),
    #[error("shop {shop}: unknown version {version}")]
    Version { shop: String, version: String },
    #[error("shop {shop}: {msg}")]
    Bad { shop: String, msg: String },
}

fn version_of(n: &Node, shop: &str) -> Result<Version, ShopsError> {
    match sdl::str_of(n, "version") {
        None => Ok(Version::Original),
        Some(v) => Version::from_name(&v).ok_or(ShopsError::Version { shop: shop.to_string(), version: v }),
    }
}

fn s_of(n: &Node, key: &str) -> String {
    sdl::str_of(n, key).unwrap_or_default()
}

fn load_commodity(t: CommodityType, n: &Node, shop: &str) -> Result<Commodity, ShopsError> {
    let marked_name = if n.name == "##" { n.value(0).and_then(Value::as_str).map(str::to_string) } else { None };
    let version = version_of(n, shop)?;
    let cost = match sdl::child(n, "Cost") {
        Some(c) => {
            let mut t = Treasure::empty();
            treasure::load_dda_cost(&mut t, c)
                .map_err(|e| ShopsError::Bad { shop: shop.to_string(), msg: format!("{}: {e}", n.name) })?;
            Some(t)
        }
        None => None,
    };
    let production_time = sdl::f32_of(n, "Production time");
    let prereq = || sdl::child(n, "Prerequesities").map(Prerequisites::load).unwrap_or_default();
    let kind = match t {
        CommodityType::Buildings => CommodityKind::Building {
            entity: s_of(n, "Entity"),
            max_count: sdl::i64_of(n, "Max count"),
            max_upgrade: sdl::i64_of(n, "Max upgrade"),
            prerequisites: prereq(),
            upgrade_prerequisites: sdl::child(n, "Upgrades prerequsity")
                .map(|u| {
                    u.children()
                        .filter_map(|l| l.name.trim().parse::<i64>().ok().map(|lv| (lv, Prerequisites::load(l))))
                        .collect()
                })
                .unwrap_or_default(),
        },
        CommodityType::Units => CommodityKind::Unit {
            entity: s_of(n, "Entity"),
            max_count: sdl::i64_of(n, "Max count"),
            need_population_points: sdl::flag(n, "Need population points"),
            buildings: sdl::str_of(n, "buildings"),
        },
        CommodityType::UnitUpgrade => CommodityKind::UnitUpgrade {
            base_entity: s_of(n, "Base entity"),
            target_entity: s_of(n, "Target entity"),
        },
        CommodityType::Inventions => {
            let mut buildings_count = Vec::new();
            let mut buildings = Vec::new();
            if let Some(p) = sdl::child(n, "prerequsity") {
                for c in p.children() {
                    if c.name.eq_ignore_ascii_case("Buildings count") {
                        buildings_count.push(BuildingsCount {
                            building: sdl::str_of(c, "building"),
                            count: sdl::i64_of(c, "count").unwrap_or(0),
                        });
                    } else if c.name.eq_ignore_ascii_case("buildings") {
                        for s in sdl::strings(c) {
                            buildings.extend(s.split_whitespace().map(str::to_string));
                        }
                    }
                }
            }
            CommodityKind::Invention { invention: s_of(n, "invention"), buildings_count, buildings }
        }
        CommodityType::TemporaryAction => CommodityKind::TemporaryAction {
            action: s_of(n, "Action"),
            work_time: sdl::f32_of(n, "Work time"),
            pets_cast_count: sdl::i64_of(n, "Pets cast count"),
            fx_name: sdl::str_of(n, "FXName"),
        },
        CommodityType::Actions => CommodityKind::Action { action: s_of(n, "Action"), prerequisites: prereq() },
        CommodityType::Potions => CommodityKind::Potion { bottle: s_of(n, "Bottle"), prerequisites: prereq() },
        CommodityType::Weapon => CommodityKind::Weapon { weapon: s_of(n, "Weapon"), prerequisites: prereq() },
        CommodityType::Armour => CommodityKind::Armour { armour: s_of(n, "Armour"), prerequisites: prereq() },
        CommodityType::Elixir => CommodityKind::Elixir { elixir: s_of(n, "Elixir"), prerequisites: prereq() },
        CommodityType::Artefact => CommodityKind::Artefact { artefact: s_of(n, "Artefact"), prerequisites: prereq() },
        CommodityType::Enchant => CommodityKind::Enchant { enchant: s_of(n, "Enchant"), prerequisites: prereq() },
        CommodityType::Rest => CommodityKind::Rest {
            healing_time: sdl::f32_of(n, "Healing time"),
            resting_time: sdl::f32_of(n, "Resting time"),
        },
        CommodityType::Lord => CommodityKind::Lord { raw: n.clone() },
        CommodityType::Experience => CommodityKind::Experience { raw: n.clone() },
    };
    Ok(Commodity { name: n.name.clone(), marked_name, version, cost, production_time, kind, enabled: true })
}

impl Shops {
    /// Parse shops.set text.
    pub fn parse(data: &[u8]) -> Result<Shops, ShopsError> {
        let nodes = sdl::parse(data)?;
        let mut shops = Vec::with_capacity(nodes.len());
        for n in &nodes {
            let version = version_of(n, &n.name)?;
            let mut lists: Vec<Vec<Commodity>> = vec![Vec::new(); CommodityType::ALL.len()];
            for t in CommodityType::ALL {
                if let Some(sec) = sdl::child(n, t.name()) {
                    for c in sec.children() {
                        lists[t as usize].push(load_commodity(t, c, &n.name)?);
                    }
                }
            }
            shops.push(Shop { name: n.name.clone(), entity_id: s_of(n, "entity_id"), version, lists });
        }
        Ok(Shops { shops })
    }

    /// Load `set/trading/shops.set` from the mounted install.
    pub fn load(vfs: &m2_vfs::Vfs) -> Result<Shops, ShopsError> {
        Self::parse(&vfs.read(SHOPS_PATH)?)
    }

    /// The mission file's `shops` section (`{type "Mission"}`, "mission
    /// trading settings"): the Shop reader 0x44c410 sends each
    /// `{price_list "TYPE" ...}` to 0x44bf30, which finds every
    /// `{commodity "NAME" ...}` by its tag in that list of the shop and lets
    /// the commodity read the block over its shops.set values (vt+0x4c;
    /// unknown names are only warned about) [O, REA decompile-all]. Each
    /// field holds its value only when written with one; a bare field
    /// (`{is_enabled}`, `{max_upgrade}`, `{quest_id}`, `{buildings}`) keeps
    /// what shops.set gave [I: the writer 0x58cac0 writes these holders
    /// through their own vtables]. Read here:
    ///
    /// * `is_enabled {value}` / `{value 0}` → [`Commodity::enabled`]
    ///   (0x58cc60 at +0xe0). A bare `{value}` is true: 12_trade_posts
    ///   marks tavern and guild_rogue so and guild_mage `{value 0}`, and the
    ///   real castle's building list there held the first two and not the
    ///   mage guild [R, round G Frida walk of the list].
    /// * `max_upgrade {value N}` (building reader 0x4cfb20, +0x3e4) → the
    ///   building's `max_upgrade`, as shops.set's `Max upgrade`.
    /// * `upgrade_prerequsity I {building_prerequsity {buildings "..."}}`
    ///   (0x4cfb20, a StackArray<3> at +0x414): entry I is the upgrade to
    ///   level I + 1 (shops.set's key `"I+1"`; the market's 0 and 1 are
    ///   castle_2 and castle_3 in both files); a written string, empty or
    ///   not, replaces that level's buildings.
    /// * `quest_helper {quest_id {value Q}}` (0x43d5d0) →
    ///   [`Prerequisites::quest`].
    ///
    /// The other helpers (money, heroes, invention) and the base fields
    /// (cost, production time, max count, id) carry no value in any
    /// shipped mission except one `{count {value 0}}` and are not read.
    pub fn apply_mission(&mut self, section: &Node) {
        // The value a holder was written with: `{field {value v...}}` (also
        // the plain `{buildings "..."}` form). `None` for a bare field.
        fn held(n: &Node) -> Option<&Node> {
            match sdl::child(n, "value") {
                Some(v) => Some(v),
                None if n.values().count() > 0 => Some(n),
                None => None,
            }
        }
        fn find<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
            n.children().find_map(|c| if c.name.eq_ignore_ascii_case(name) { Some(c) } else { find(c, name) })
        }
        for sh in sdl::children(section, "shop") {
            let Some(shop_name) = sdl::str_at(sh, 0) else { continue };
            let Some(shop) = self.shops.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&shop_name)) else { continue };
            for pl in sdl::children(sh, "price_list") {
                let Some(t) = sdl::str_at(pl, 0).and_then(|s| CommodityType::from_name(&s.to_ascii_lowercase())) else { continue };
                for cn in sdl::children(pl, "commodity") {
                    let Some(name) = sdl::str_at(cn, 0) else { continue };
                    let Some(c) = shop.lists[t as usize].iter_mut().find(|c| c.name.eq_ignore_ascii_case(&name)) else { continue };
                    if let Some(v) = find(cn, "is_enabled").and_then(|e| sdl::child(e, "value")) {
                        c.enabled = sdl::i64_at(v, 0).is_none_or(|b| b != 0);
                    }
                    let quest = find(cn, "quest_helper").and_then(|q| sdl::child(q, "quest_id")).and_then(held).and_then(|v| sdl::str_at(v, 0));
                    let max = sdl::child(cn, "max_upgrade").and_then(held).and_then(|v| sdl::i64_at(v, 0));
                    let ups: Vec<(i64, Vec<String>)> = sdl::children(cn, "upgrade_prerequsity")
                        .filter_map(|u| {
                            let i = sdl::i64_at(u, 0)?;
                            let b = find(u, "buildings").and_then(held)?;
                            Some((i, sdl::strings(b).iter().flat_map(|s| s.split_whitespace().map(str::to_string)).collect()))
                        })
                        .collect();
                    if let CommodityKind::Building { max_upgrade, prerequisites, upgrade_prerequisites, .. } = &mut c.kind {
                        if quest.is_some() {
                            prerequisites.quest = quest;
                        }
                        if max.is_some() {
                            *max_upgrade = max;
                        }
                        for (i, b) in ups {
                            let level = i + 1;
                            match upgrade_prerequisites.iter_mut().find(|(l, _)| *l == level) {
                                Some((_, p)) => p.buildings = b,
                                None => upgrade_prerequisites.push((level, Prerequisites { buildings: b, ..Default::default() })),
                            }
                        }
                    }
                }
            }
        }
    }

    /// The shop whose `entity_id` is this building entity (first match).
    pub fn by_entity(&self, entity: &str) -> Option<&Shop> {
        self.shops.iter().find(|s| s.entity_id == entity)
    }

    /// The shop with this node name.
    pub fn by_name(&self, name: &str) -> Option<&Shop> {
        self.shops.iter().find(|s| s.name == name)
    }

    /// Every commodity of one type over all shops, with its shop.
    pub fn all(&self, t: CommodityType) -> impl Iterator<Item = (&Shop, &Commodity)> {
        self.shops.iter().flat_map(move |s| s.list(t).iter().map(move |c| (s, c)))
    }

    /// The recruit cost of a unit entity: the first `units` commodity in any
    /// shop whose entity matches (search 0x449670 walks the mission's shops in
    /// order and calls the commodity's GetCost), else the zero keeper.
    pub fn unit_cost(&self, entity: &str) -> Treasure {
        for (_, c) in self.all(CommodityType::Units) {
            if let CommodityKind::Unit { entity: e, .. } = &c.kind {
                if e == entity {
                    return c.base_cost();
                }
            }
        }
        Treasure::zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = br#"
{"castle"
    {entity_id castle}
    {version original}
    {buildings
        {"tavern"
            {version original}
            {Cost {money} {"count money" 250}}
            {Entity tavern}
            {"Max count" 2147483647}
            {"Max upgrade" 3}
            {Prerequesities {gold 0} {"heroes count" 0}}
            {"Upgrades prerequsity" {"1" {buildings castle_2}}}
        }
        {"guild_paladin"
            {version original}
            {Cost {money} {"count money" 3000}}
            {Entity guild_paladin}
            {"Max count" 3}
            {"Max upgrade" 1}
            {Prerequesities {buildings "castle_3 guild_warrior_1"} {gold 0} {"heroes count" 0}}
        }
    }
    {rest {"rest" {version original} {"Healing time" 5} {"Resting time" 10}}}
}
{"smithy" {entity_id smithy} {version expansion_3}
    {weapon {## "x_weapon_2" {version paypack_1} {Weapon "a/b"} {"Production time" 0} {Prerequesities {invention swords_2}}}}
    {inventions {"swords_1" {version original} {invention swords_1} {prerequsity {"Buildings count" {count 1}}}}}
}
"#;

    /// The mission's trading settings (as 12_tradepost.mi writes them)
    /// change only the fields written with a value.
    #[test]
    fn mission_settings_override_written_fields() {
        let mut s = Shops::parse(SAMPLE).unwrap();
        let mi = &sdl::parse(
            br#"{"shops" {type "Mission"}
    {shop "castle"
        {price_list "buildings"
            {commodity "tavern"
                {building_base {entity_base {cost} {is_enabled {value 0}} {version "original"}}}
                {building_helper {buildings}}
                {quest_helper {quest_id {value supportcaravan}}}
                {max_upgrade {value 2}}
                {upgrade_prerequsity 0 {building_prerequsity {buildings ""}}}
                {upgrade_prerequsity 1 {building_prerequsity {buildings "castle_3"}}}
            }
            {commodity "guild_paladin"
                {building_base {entity_base {is_enabled {value}}}}
                {quest_helper {quest_id}}
                {max_upgrade}
                {upgrade_prerequsity 0 {building_prerequsity {buildings}}}
            }
            {commodity "nothing_here"}
        }
    }
}"#,
        )
        .unwrap()[0];
        s.apply_mission(mi);
        let c = &s.shops[0];
        let t = c.find(CommodityType::Buildings, "tavern").unwrap();
        assert!(!t.enabled);
        assert_eq!(t.money(), 250.0);
        match &t.kind {
            CommodityKind::Building { max_upgrade, prerequisites, upgrade_prerequisites, .. } => {
                assert_eq!(*max_upgrade, Some(2));
                assert_eq!(prerequisites.quest.as_deref(), Some("supportcaravan"));
                assert_eq!(upgrade_prerequisites.iter().find(|(l, _)| *l == 1).unwrap().1.buildings, Vec::<String>::new());
                assert_eq!(upgrade_prerequisites.iter().find(|(l, _)| *l == 2).unwrap().1.buildings, vec!["castle_3"]);
            }
            _ => panic!(),
        }
        let p = c.find(CommodityType::Buildings, "guild_paladin").unwrap();
        assert!(p.enabled);
        match &p.kind {
            CommodityKind::Building { max_upgrade, prerequisites, upgrade_prerequisites, .. } => {
                assert_eq!(*max_upgrade, Some(1));
                assert_eq!(prerequisites.quest, None);
                assert_eq!(prerequisites.buildings, vec!["castle_3", "guild_warrior_1"]);
                assert!(upgrade_prerequisites.is_empty());
            }
            _ => panic!(),
        }
    }

    #[test]
    fn parses_sample() {
        let s = Shops::parse(SAMPLE).unwrap();
        assert_eq!(s.shops.len(), 2);
        let c = &s.shops[0];
        assert_eq!(c.entity_id, "castle");
        let t = c.find(CommodityType::Buildings, "tavern").unwrap();
        assert_eq!(t.money(), 250.0);
        match &t.kind {
            CommodityKind::Building { max_count, upgrade_prerequisites, .. } => {
                assert_eq!(*max_count, Some(2147483647));
                assert_eq!(upgrade_prerequisites[0].0, 1);
                assert_eq!(upgrade_prerequisites[0].1.buildings, vec!["castle_2"]);
            }
            _ => panic!(),
        }
        match &c.find(CommodityType::Buildings, "guild_paladin").unwrap().kind {
            CommodityKind::Building { prerequisites, .. } => {
                assert_eq!(prerequisites.buildings, vec!["castle_3", "guild_warrior_1"]);
                assert_eq!(prerequisites.gold, Some(0.0));
            }
            _ => panic!(),
        }
        let r = &c.list(CommodityType::Rest)[0];
        assert_eq!(r.cost, None);
        assert_eq!(r.base_cost(), Treasure::empty());
        let w = &s.shops[1].list(CommodityType::Weapon)[0];
        assert_eq!(w.name, "##");
        assert_eq!(w.marked_name.as_deref(), Some("x_weapon_2"));
        assert_eq!(w.version, Version::Paypack1);
        assert_eq!(s.shops[1].version, Version::Expansion3);
        match &s.shops[1].list(CommodityType::Inventions)[0].kind {
            CommodityKind::Invention { buildings_count, .. } => assert_eq!(buildings_count[0].count, 1),
            _ => panic!(),
        }
    }

    #[test]
    fn enum_tables() {
        assert_eq!(CommodityType::from_name("unit_upgrade"), Some(CommodityType::UnitUpgrade));
        assert_eq!(CommodityType::Enchant as usize, 14);
        assert_eq!(Version::from_name("paypack_3"), Some(Version::Paypack3));
        assert_eq!(Version::Paypack3 as u8, 6);
    }

    fn install() -> Option<m2_vfs::Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        if !std::path::Path::new(&path).exists() {
            eprintln!("install not found at {path}; skipping");
            return None;
        }
        Some(m2_vfs::Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)).expect("mount"))
    }

    #[test]
    fn install_shops() {
        let Some(vfs) = install() else { return };
        let all = vfs.read_all(SHOPS_PATH).unwrap();
        eprintln!("{SHOPS_PATH}: {} copies in the mounted paks", all.len());
        for (i, a) in all.iter().enumerate() {
            let p = Shops::parse(a).unwrap();
            let n: usize = p.shops.iter().map(|s| s.lists.iter().map(Vec::len).sum::<usize>()).sum();
            eprintln!("  copy {i}: {} bytes, {} shops, {} commodities, same as effective: {}", a.len(), p.shops.len(), n, *a == vfs.read(SHOPS_PATH).unwrap());
        }
        let s = Shops::load(&vfs).unwrap();
        assert_eq!(s.shops.len(), 65);
        let count = |t| s.all(t).count();
        assert_eq!(count(CommodityType::Buildings), 42);
        assert_eq!(count(CommodityType::Units), 26);
        assert_eq!(count(CommodityType::UnitUpgrade), 11);
        assert_eq!(count(CommodityType::Inventions), 164);
        assert_eq!(count(CommodityType::TemporaryAction), 3);
        assert_eq!(count(CommodityType::Lord), 0);
        assert_eq!(count(CommodityType::Potions), 4);
        assert_eq!(count(CommodityType::Weapon), 93);
        assert_eq!(count(CommodityType::Rest), 34);
        assert_eq!(count(CommodityType::Experience), 0);
        assert_eq!(count(CommodityType::Armour), 93);
        assert_eq!(count(CommodityType::Actions), 56);
        assert_eq!(count(CommodityType::Elixir), 15);
        assert_eq!(count(CommodityType::Artefact), 6);
        assert_eq!(count(CommodityType::Enchant), 2);
        // Seven `{## "..."}` entries (ice mage staff 2, fatherfrost weapons and armour).
        let marked: usize = CommodityType::ALL
            .iter()
            .map(|&t| s.all(t).filter(|(_, c)| c.marked_name.is_some()).count())
            .sum();
        assert_eq!(marked, 7);
        // Shop versions.
        let v = |ver| s.shops.iter().filter(|x| x.version == ver).count();
        assert_eq!(v(Version::Original), 37);
        assert_eq!(v(Version::Expansion3), 18);
        assert_eq!(v(Version::Paypack2), 4);
        assert_eq!(v(Version::Paypack1) + v(Version::Expansion2) + v(Version::Expansion1) + v(Version::Paypack3), 6);
        // Known values.
        let castle = s.by_entity("castle").unwrap();
        let gw = castle.find(CommodityType::Buildings, "guild_warrior").unwrap();
        assert_eq!(gw.money(), 550.0);
        match &gw.kind {
            CommodityKind::Building { entity, max_count, max_upgrade, .. } => {
                assert_eq!(entity, "guild_warrior");
                assert_eq!((*max_count, *max_upgrade), (Some(3), Some(3)));
            }
            _ => panic!(),
        }
        let tg = castle.find(CommodityType::Buildings, "tower_guard").unwrap();
        assert_eq!(tg.money(), 150.0);
        // Every Cost block in the file has {money}; every building has Max count/upgrade.
        for t in CommodityType::ALL {
            for (shop, c) in s.all(t) {
                if let Some(cost) = c.cost {
                    assert!(cost.has(treasure::Kind::Money), "{} {}", shop.name, c.name);
                }
                if let CommodityKind::Building { max_count, max_upgrade, entity, .. } = &c.kind {
                    assert!(max_count.is_some() && max_upgrade.is_some() && !entity.is_empty());
                }
            }
        }
        // Rest without a Cost block: 6 of 34.
        assert_eq!(s.all(CommodityType::Rest).filter(|(_, c)| c.cost.is_none()).count(), 6);
        // A hero's recruit price comes from its guild's units list.
        assert!(s.unit_cost("hero_warrior").get(treasure::Kind::Money) > 0.0);
        assert_eq!(s.unit_cost("no_such_unit"), Treasure::zero());
        // Temporary actions carry work time and pet counts.
        for (_, c) in s.all(CommodityType::TemporaryAction) {
            match &c.kind {
                CommodityKind::TemporaryAction { work_time, pets_cast_count, .. } => {
                    assert!(work_time.is_some() && pets_cast_count.is_some())
                }
                _ => panic!(),
            }
        }
    }
}
