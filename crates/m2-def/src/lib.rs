//! Typed entity definitions.
//!
//! An entity is a `.def` file (`{entity ...}`) whose top-level children name
//! its extenders (components), created by name through
//! `xEntity::eEntity::ExtenderCreate` (see docs/formats.md). The file stem is
//! the entity's type name, and the same name keys its row in
//! `gamedata/units/rpg_params.xml` (`Params type=...`; all 96 rows match a
//! `.def`), which holds the combat stats the `.def` leaves as placeholders.
//!
//! Field names follow what the game reads: the `.def` names come from each
//! extender's loader (`docs/components.md`, checked with REA against each
//! class's `DDA_Handle`); the table names come from `rpg_params.xml`.

use std::collections::HashMap;

use m2_sdl::Node;
use m2_txml::Value;
use m2_vfs::Vfs;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DefError {
    #[error("{0}")]
    Vfs(#[from] m2_vfs::VfsError),
    #[error("{0}")]
    Sdl(#[from] m2_sdl::ParseError),
    #[error("{0}")]
    Txml(#[from] m2_txml::TxmlError),
    #[error("{0}: no {{entity}} node")]
    NoEntity(String),
}

pub type Result<T> = std::result::Result<T, DefError>;

/// `Mover.FootMover`, loaded at 0x4ec230: `speed` holds three floats,
/// `angleSpeed` is in degrees per second and `stepLength` is in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FootMover {
    pub speed: [f32; 3],
    pub angle_speed: f32,
    pub step_length: f32,
}

/// Melee (`h2h`) and ranged (`dst`) reach. `Da` and `De` are kept as the
/// game names them; by their values `Da` is the attack range and `De` the
/// larger engage range (an inference, not yet traced).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reach {
    pub h2h_da: f32,
    pub h2h_de: f32,
    pub dst_da: f32,
    pub dst_de: f32,
}

/// One `Params` row of `gamedata/units/rpg_params.xml`. Absent values are 0.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RpgParams {
    pub max_health: f32,
    pub max_mana: f32,
    pub strength: f32,
    pub agility: f32,
    pub intellect: f32,
    pub stamina: f32,
    pub dps_hth: f32,
    pub dps_range: f32,
    pub dps_magic: f32,
    pub defence_hth: f32,
    pub defence_range: f32,
    pub defence_magic: f32,
    /// Distances, in metres.
    pub distance: Reach,
    /// Angles, in degrees.
    pub angle: Reach,
    /// Every value of the row, including those not typed above.
    pub raw: Vec<(String, f32)>,
}

impl RpgParams {
    pub fn from_node(n: &m2_txml::Node) -> Self {
        let f = |name: &str| n.value(name).and_then(Value::as_f32).unwrap_or(0.0);
        let reach = |name: &str| {
            n.child(name)
                .map(|c| {
                    let g = |k: &str| c.value(k).and_then(Value::as_f32).unwrap_or(0.0);
                    Reach { h2h_da: g("h2hDa"), h2h_de: g("h2hDe"), dst_da: g("dstDa"), dst_de: g("dstDe") }
                })
                .unwrap_or_default()
        };
        RpgParams {
            max_health: f("maxHealth"),
            max_mana: f("maxMana"),
            strength: f("strength"),
            agility: f("agility"),
            intellect: f("intellect"),
            stamina: f("stamina"),
            dps_hth: f("dps_hth"),
            dps_range: f("dps_range"),
            dps_magic: f("dps_magic"),
            defence_hth: f("defence_hth"),
            defence_range: f("defence_range"),
            defence_magic: f("defence_magic"),
            distance: reach("Distance"),
            angle: reach("Angle"),
            raw: n.values.iter().filter_map(|(k, v)| v.as_f32().map(|x| (k.clone(), x))).collect(),
        }
    }
}

/// The `rpg_params.xml` rows, by entity type name. The group each row came
/// from (`Heroes`, `Citizens`, `Monsters`, `Buildings`...) is kept too.
#[derive(Debug, Clone, Default)]
pub struct RpgTable {
    pub rows: HashMap<String, (String, RpgParams)>,
}

impl RpgTable {
    pub const PATH: &'static str = "gamedata/units/rpg_params.xml";

    /// The copies the game merges ([`Vfs::read_merged`]: `XMLFileMerger`,
    /// rpg_params handler 0x730350, per Heroes/Citizens/Monsters/Buildings
    /// section): rows are read in mount order and a later row of the same
    /// type replaces an earlier one. Some patch copies are partial (the DLC
    /// pak ships two rows in plain XML), so taking only the last copy loses
    /// most units.
    pub fn load(vfs: &Vfs) -> Result<Self> {
        let mut rows = HashMap::new();
        for data in vfs.read_merged(Self::PATH)? {
            let root = m2_txml::parse_any(&data)?;
            for group in &root.children {
                for p in group.children_named("Params") {
                    if let Some(t) = p.value("type").and_then(Value::as_str) {
                        rows.insert(t.to_ascii_lowercase(), (group.name.clone(), RpgParams::from_node(p)));
                    }
                }
            }
        }
        Ok(RpgTable { rows })
    }

    pub fn get(&self, kind: &str) -> Option<&RpgParams> {
        self.rows.get(&kind.to_ascii_lowercase()).map(|r| &r.1)
    }
}

/// An entity definition.
#[derive(Debug, Clone)]
pub struct EntityDef {
    /// Type name: the `.def` file stem, e.g. `mks_guard`.
    pub name: String,
    pub path: String,
    /// Extender nodes in file order. A name can appear more than once (the
    /// guard has two `Unit` nodes); [`EntityDef::component`] returns the first
    /// and [`EntityDef::components`] all of them.
    pub nodes: Vec<Node>,
    /// The `EntityClasses` tags, e.g. `unit`, `citizen`, `guard`.
    pub classes: Vec<String>,
    pub mover: Option<FootMover>,
    pub rpg: Option<RpgParams>,
}

fn f32_of(n: &Node, i: usize) -> Option<f32> {
    n.value(i).and_then(|v| v.as_f64()).map(|v| v as f32)
}

impl EntityDef {
    pub fn parse(path: &str, data: &[u8], table: Option<&RpgTable>) -> Result<Self> {
        let doc = m2_sdl::parse(data)?;
        let entity = doc
            .nodes()
            .find(|n| n.name.eq_ignore_ascii_case("entity"))
            .ok_or_else(|| DefError::NoEntity(path.to_string()))?;
        let nodes: Vec<Node> = entity.children().cloned().collect();
        let name = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".def").to_string();
        let mut def = EntityDef { name, path: path.to_string(), nodes, classes: Vec::new(), mover: None, rpg: None };
        def.classes = def
            .components("EntityClasses")
            .flat_map(|n| n.values().filter_map(|v| v.as_str().map(str::to_string)))
            .collect();
        def.mover = def.component("Mover.FootMover").map(|m| {
            let speed = m.child("speed");
            let s = |i| speed.and_then(|n| f32_of(n, i)).unwrap_or(0.0);
            FootMover {
                speed: [s(0), s(1), s(2)],
                angle_speed: m.child("angleSpeed").and_then(|n| f32_of(n, 0)).unwrap_or(0.0),
                step_length: m.child("stepLength").and_then(|n| f32_of(n, 0)).unwrap_or(0.0),
            }
        });
        def.rpg = table.and_then(|t| t.get(&def.name)).cloned();
        Ok(def)
    }

    /// Reads the def with its `(include "...")` control blocks expanded (see
    /// [`expand_includes`]): most shipped defs come pre-expanded, but some
    /// expansion units (hero_ice_mage, hero_death_knight...) still include
    /// their extenders, classes and inventory.
    pub fn load(vfs: &Vfs, path: &str, table: Option<&RpgTable>) -> Result<Self> {
        Self::parse(path, &expand_includes(vfs, path, &vfs.read(path)?), table)
    }

    pub fn components<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.nodes.iter().filter(move |n| n.name.eq_ignore_ascii_case(name))
    }

    pub fn component(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(name))
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c.eq_ignore_ascii_case(class))
    }
}

/// Expands SDL `(include "file" ...)` control blocks in place, the way
/// io.dll `xIo::xSdl::eReader::ProcessControlBlock` (0x10019390) hands an
/// `include` to `eReader::Include` (0x10019320), which pushes a parser over
/// the named file [O REA decompile-all of io.dll]. A path starting with `/`
/// is from the VFS root; any other is relative to the including file's
/// folder (the exporter's `;#line 9: entity/units/heroes/hero_warrior/anim.inc`
/// markers in pre-expanded defs show `(include "anim.inc")` resolved there
/// [O data]), falling back to the def's own folder [I]. Include parameters
/// and the other control blocks (`define`, `mod`) are not interpreted; a
/// file that cannot be read is dropped. Lines are scanned outside comments.
pub fn expand_includes(vfs: &Vfs, path: &str, data: &[u8]) -> Vec<u8> {
    let root_dir = path.rsplit_once('/').map_or("", |p| p.0).to_owned();
    expand_in(vfs, path, &root_dir, data, 0)
}

fn expand_in(vfs: &Vfs, path: &str, root_dir: &str, data: &[u8], depth: u32) -> Vec<u8> {
    if depth > 16 || !data.windows(8).any(|w| w == b"(include") {
        return data.to_vec();
    }
    let dir = path.rsplit_once('/').map_or("", |p| p.0);
    let mut out = Vec::with_capacity(data.len());
    for line in data.split_inclusive(|&b| b == b'\n') {
        let t = line.trim_ascii_start();
        let target = t.strip_prefix(b"(include").and_then(|r| {
            let r = r.trim_ascii_start().strip_prefix(b"\"")?;
            let end = r.iter().position(|&b| b == b'"')?;
            Some(r[..end].iter().map(|&b| b as char).collect::<String>())
        });
        let Some(target) = target else {
            out.extend_from_slice(line);
            continue;
        };
        let candidates = match target.strip_prefix('/') {
            Some(abs) => vec![abs.to_owned()],
            None => vec![format!("{dir}/{target}"), format!("{root_dir}/{target}")],
        };
        if let Some((p, d)) = candidates.iter().find_map(|p| vfs.read(p).ok().map(|d| (p, d))) {
            out.extend_from_slice(&expand_in(vfs, p, root_dir, &d, depth + 1));
            out.push(b'\n');
        }
    }
    out
}

/// What [`load_all`] found.
#[derive(Debug, Default)]
pub struct LoadReport {
    pub defs: Vec<EntityDef>,
    pub failed: Vec<(String, DefError)>,
    /// `.def` files whose root is not `entity`, by root name: `fx` (effects)
    /// and `css` (cut-scene cameras) in the shipped game.
    pub other: std::collections::BTreeMap<String, usize>,
}

/// Every entity definition in the install.
pub fn load_all(vfs: &Vfs) -> Result<LoadReport> {
    let table = RpgTable::load(vfs)?;
    let mut r = LoadReport::default();
    let names: Vec<String> = vfs.names().into_iter().filter(|n| n.starts_with("entity/") && n.ends_with(".def")).map(String::from).collect();
    for n in names {
        let data = match vfs.read(&n) {
            Ok(d) => d,
            Err(e) => {
                r.failed.push((n, e.into()));
                continue;
            }
        };
        match EntityDef::parse(&n, &expand_includes(vfs, &n, &data), Some(&table)) {
            Ok(d) => r.defs.push(d),
            Err(DefError::NoEntity(_)) => {
                let root = m2_sdl::parse(&data).ok().and_then(|d| d.nodes().next().map(|n| n.name.clone())).unwrap_or_default();
                *r.other.entry(root).or_default() += 1;
            }
            Err(e) => r.failed.push((n, e)),
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foot_mover_and_classes() {
        let src = br#"{entity {"Mover.FootMover" {stepLength 2} {speed 2.5 3.0 1.5} {angleSpeed 300}}
            {"EntityClasses" "unit" "guard"} {"Unit"} {"Unit" {x 1}}}"#;
        let d = EntityDef::parse("entity/units/x/mks_guard.def", src, None).unwrap();
        assert_eq!(d.name, "mks_guard");
        assert_eq!(d.mover, Some(FootMover { speed: [2.5, 3.0, 1.5], angle_speed: 300.0, step_length: 2.0 }));
        assert!(d.has_class("guard"));
        assert_eq!(d.components("Unit").count(), 2);
    }
}
