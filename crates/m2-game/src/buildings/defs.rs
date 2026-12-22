//! Loaders for the building components of entity defs: `building` (Game::Building loader
//! 0x548100), `Upgrades` (0x53b800), `visialstatemanager` (construction-stage visuals),
//! and the area components (`zones`, `placer`, `structure`) whose shapes the scene code uses.

use super::sdl;
use super::upgrades::UpgradesDef;
use m2_def::EntityDef;
use m2_sdl::Node;
use m2_vfs::Vfs;

/// Errors of the building loaders.
#[derive(Debug, thiserror::Error)]
pub enum BuildingsError {
    /// Reading or parsing defs failed.
    #[error("defs: {0}")]
    Def(#[from] m2_def::DefError),
}

/// Keys of every `building` node of a def, applied in file order (0x548100).
/// Absent keys keep the constructor values (0x546c90): in_build 1, sos 24.0, piece price -1.0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuildingDef {
    /// `building_value` (+0x24), used by the city value.
    pub building_value: Option<f32>,
    /// `has_static` flag (+0x13c).
    pub has_static: bool,
    /// `stamp` (+0xc8): name of the ground stamp entity spawned with the building (0x546e00).
    pub stamp: Option<String>,
    /// `stampset` (+0xe4): stamp already spawned (save games).
    pub stampset: Option<bool>,
    /// `in_build` (+0x74).
    pub in_build: Option<bool>,
    /// `can_attack` (+0x75).
    pub can_attack: Option<bool>,
    /// `sos` (+0xf8).
    pub sos: Option<f32>,
    /// `sos_counter` (+0xfc).
    pub sos_counter: Option<i64>,
    /// `population_points` (+0x138).
    pub population_points: Option<f32>,
    /// `lastupdatedhealthpercent` (+0xc0).
    pub last_health_percent: Option<f32>,
    /// `onepiecebuildhealthpercentprice` (+0xc4).
    pub one_piece_price: Option<f32>,
    /// `version` (save-format version, e.g. 35).
    pub version: Option<i64>,
    /// `cashmachine` / `castlecashmachine` node present (economy owns the content).
    pub cash_machine: Option<String>,
    /// Keys this loader does not interpret (brownie, force_points, dummy, ownerguild, ...).
    pub other_keys: Vec<String>,
}

fn flag_value(n: &Node) -> bool {
    match sdl::f32_at(n, 0) {
        Some(v) => v != 0.0,
        None => true,
    }
}

impl BuildingDef {
    /// Applies one `building` node.
    pub fn apply(&mut self, n: &Node) {
        for c in n.children() {
            let k = c.name.to_ascii_lowercase();
            match k.as_str() {
                "building_value" => self.building_value = sdl::f32_at(c, 0),
                "has_static" => self.has_static = flag_value(c),
                "stamp" => self.stamp = sdl::str_at(c, 0),
                "stampset" => self.stampset = Some(flag_value(c)),
                "in_build" => self.in_build = Some(flag_value(c)),
                "can_attack" => self.can_attack = Some(flag_value(c)),
                "sos" => self.sos = sdl::f32_at(c, 0),
                "sos_counter" => self.sos_counter = sdl::i64_at(c, 0),
                "population_points" => self.population_points = sdl::f32_at(c, 0),
                "lastupdatedhealthpercent" => self.last_health_percent = sdl::f32_at(c, 0),
                "onepiecebuildhealthpercentprice" => self.one_piece_price = sdl::f32_at(c, 0),
                "version" => self.version = sdl::i64_at(c, 0),
                "cashmachine" | "castlecashmachine" => self.cash_machine = Some(c.name.clone()),
                _ => self.other_keys.push(c.name.clone()),
            }
        }
    }

    /// All `building` nodes of a def merged; `None` when the def has none.
    pub fn from_def(def: &EntityDef) -> Option<Self> {
        let mut b = BuildingDef::default();
        let mut any = false;
        for n in def.components("building") {
            b.apply(n);
            any = true;
        }
        any.then_some(b)
    }
}

/// One `desc` of a `visialstatemanager`: what to show in which visual states.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VisualDesc {
    /// `enable` state names (ENTERING_HERO, EXITING_HERO, NO_PEOPLE_INSIDE, PEOPLE_INSIDE, IDLE, BUILDING, BROKING).
    pub enable: Vec<String>,
    /// `ref` dummy or effect name.
    pub reference: Option<String>,
    /// `name` (texture suffix or effect id).
    pub name: Option<String>,
    /// Other flag children (effect, single, looped, texmode_whole, ...).
    pub flags: Vec<String>,
}

/// Reads every `desc` of a `visialstatemanager` node.
pub fn visual_descs(n: &Node) -> Vec<VisualDesc> {
    sdl::children(n, "desc")
        .map(|d| {
            let mut v = VisualDesc::default();
            for c in d.children() {
                match c.name.to_ascii_lowercase().as_str() {
                    "enable" => v.enable.extend(sdl::strings(c)),
                    "ref" => v.reference = sdl::str_at(c, 0),
                    "name" => v.name = sdl::str_at(c, 0),
                    _ => v.flags.push(c.name.clone()),
                }
            }
            v
        })
        .collect()
}

/// Area data a building def gives the scene: obstacle class and shape sources.
/// The passage cost itself comes from the obstacle class (`ObstacleID`), the shape from the
/// model's bodies/volumes named under `body` (see docs/gameplay.md, section 6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AreaDef {
    /// `ObstacleID` values of `zones` nodes (e.g. "fly_over").
    pub obstacle_ids: Vec<String>,
    /// `Collider` values of `zones` nodes (e.g. "can_stir").
    pub colliders: Vec<String>,
    /// `body` children of `zones` nodes as written (e.g. "proper body sensible", "permit body").
    pub bodies: Vec<String>,
    /// A `placer` node exists.
    pub placer: bool,
    /// `structure` places: (dummy, model) pairs.
    pub places: Vec<(String, String)>,
}

/// Reads the area components of a def.
pub fn area_def(def: &EntityDef) -> AreaDef {
    let mut a = AreaDef::default();
    for z in def.components("zones") {
        for c in z.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "obstacleid" => a.obstacle_ids.extend(sdl::strings(c)),
                "collider" => a.colliders.extend(sdl::strings(c)),
                "body" => {
                    for b in c.children() {
                        let mut s = b.name.clone();
                        for v in sdl::strings(b) {
                            s.push(' ');
                            s.push_str(&v);
                        }
                        for bb in b.children() {
                            s.push(' ');
                            s.push_str(&bb.name);
                        }
                        a.bodies.push(s);
                    }
                }
                _ => {}
            }
        }
    }
    a.placer = def.component("placer").is_some();
    for s in def.components("structure") {
        for p in sdl::children(s, "place") {
            if let (Some(d), Some(m)) = (sdl::str_at(p, 0), sdl::str_at(p, 1)) {
                a.places.push((d, m));
            }
        }
    }
    a
}

/// Building data of one def.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingEntry {
    /// Def name.
    pub name: String,
    /// Def path in the VFS.
    pub path: String,
    /// Merged `building` nodes.
    pub building: BuildingDef,
    /// `Upgrades` node, if any.
    pub upgrades: Option<UpgradesDef>,
    /// `visialstatemanager` descs.
    pub visuals: Vec<VisualDesc>,
    /// Area components.
    pub area: AreaDef,
    /// Has the class tag `magic_construction` (self-building, 0x571fe0 at 0x549adf).
    pub magic_construction: bool,
    /// Component names of the def, in file order.
    pub components: Vec<String>,
}

impl BuildingEntry {
    /// Reads a def; `None` when it has no `building` node.
    pub fn from_def(def: &EntityDef) -> Option<Self> {
        let building = BuildingDef::from_def(def)?;
        Some(BuildingEntry {
            name: def.name.clone(),
            path: def.path.clone(),
            building,
            upgrades: def.component("Upgrades").map(UpgradesDef::from_node),
            visuals: def.components("visialstatemanager").flat_map(visual_descs).collect(),
            area: area_def(def),
            magic_construction: def.has_class("magic_construction"),
            components: def.nodes.iter().map(|n| n.name.clone()).collect(),
        })
    }
}

/// Every building def of the install.
#[derive(Debug, Clone, Default)]
pub struct BuildingsData {
    /// One entry per def with a `building` node.
    pub entries: Vec<BuildingEntry>,
}

impl BuildingsData {
    /// Building entries of already loaded defs.
    pub fn from_defs(defs: &[EntityDef]) -> Self {
        BuildingsData { entries: defs.iter().filter_map(BuildingEntry::from_def).collect() }
    }

    /// Loads every def (m2_def::load_all) and keeps the buildings.
    pub fn load(vfs: &Vfs) -> Result<Self, BuildingsError> {
        let report = m2_def::load_all(vfs)?;
        Ok(Self::from_defs(&report.defs))
    }

    /// Entry by def name, ignoring case.
    pub fn get(&self, name: &str) -> Option<&BuildingEntry> {
        self.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
pub(crate) mod install {
    use m2_vfs::Vfs;

    /// Mounts the player's install (env M2_GAME or the default Steam path); `None` when absent.
    pub fn vfs() -> Option<Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".to_string());
        if !std::path::Path::new(&path).exists() {
            eprintln!("install not found at {path}; skipping");
            return None;
        }
        Some(Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)).expect("mount install"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn install_building_defs() {
        let Some(vfs) = install::vfs() else { return };
        let report = m2_def::load_all(&vfs).expect("load_all");
        let data = BuildingsData::from_defs(&report.defs);
        assert!(data.entries.len() > 100, "only {} building defs", data.entries.len());

        let castle = data.get("castle").expect("castle");
        assert!(castle.building.has_static);
        assert_eq!(castle.building.building_value, Some(1.0));
        assert_eq!(castle.building.stamp.as_deref(), Some("bg_castle"));
        assert_eq!(castle.building.version, Some(35));
        let up = castle.upgrades.as_ref().expect("castle upgrades");
        assert_eq!(up.slots.len(), 2);
        assert_eq!((up.slots[0].money, up.slots[0].health), (75.0, 1000.0));
        assert_eq!((up.slots[1].money, up.slots[1].health), (150.0, 1500.0));
        assert_eq!(up.slots[1].cost, vec![("money".to_string(), 4000.0)]);
        assert!(castle.area.obstacle_ids.iter().any(|o| o == "fly_over"));
        assert!(castle.area.placer);
        assert!(castle.visuals.iter().any(|v| v.enable.iter().any(|e| e == "BUILDING")));

        let mut obstacle: BTreeMap<String, usize> = BTreeMap::new();
        let mut bodies: BTreeMap<String, usize> = BTreeMap::new();
        let mut slots: BTreeMap<usize, usize> = BTreeMap::new();
        let mut values: BTreeMap<String, usize> = BTreeMap::new();
        let mut magic = Vec::new();
        let mut zero = Vec::new();
        let mut actions = 0;
        let mut dropped = 0;
        for e in &data.entries {
            for o in &e.area.obstacle_ids {
                *obstacle.entry(o.clone()).or_default() += 1;
            }
            for b in &e.area.bodies {
                *bodies.entry(b.clone()).or_default() += 1;
            }
            if let Some(u) = &e.upgrades {
                if u.slots.is_empty() && zero.len() < 6 {
                    zero.push(e.name.clone());
                }
                *slots.entry(u.slots.len()).or_default() += 1;
                dropped += u.dropped_slots;
                actions += u.slots.iter().map(|s| s.add_action.len() + s.remove_action.len()).sum::<usize>();
            }
            *values.entry(format!("{:?}", e.building.building_value)).or_default() += 1;
            if e.magic_construction {
                magic.push(e.name.clone());
            }
        }
        assert_eq!(dropped, 0, "a def has more than 5 upgrade slots");
        eprintln!("building defs: {} (of {} defs)", data.entries.len(), report.defs.len());
        eprintln!("upgrade slot counts: {slots:?}; actions in slots: {actions}");
        eprintln!("building_value: {values:?}");
        eprintln!("ObstacleID: {obstacle:?}");
        eprintln!("zones bodies: {bodies:?}");
        eprintln!("Upgrades without slots, e.g. {zero:?}");
        eprintln!("magic_construction: {} {:?}", magic.len(), &magic[..magic.len().min(12)]);
    }
}
