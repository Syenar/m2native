//! Guards sub-area of buildings: guard points (0x89b4a4), the castle
//! jailer (0x89b1dc), sewers (0x896f50), graves and dead heroes (0x89f57c,
//! 0x89f674), the tavern party builder (0x891de0) and the debug kingdom bot
//! (0x8b0c64). Traced from Majesty2.exe; see docs/gameplay.md, section 6.

pub mod grave;
pub mod guard_point;
pub mod jailer;
pub mod kingdom_ai;
pub mod parts_builder;
pub mod sewers;

use m2_def::EntityDef;
use m2_vfs::Vfs;

/// Entity id as kept in soft-link lists and saves (entity +0xa8, u16).
pub type EntityId = u16;

/// Loading this area's data failed.
#[derive(Debug, thiserror::Error)]
pub enum GuardsError {
    /// `m2_def::load_all` failed.
    #[error("entity defs: {0}")]
    Def(#[from] m2_def::DefError),
}

/// Every node of this area's extenders in the installed defs (names are
/// matched without case, as the extender registry does).
#[derive(Debug, Clone, Default)]
pub struct GuardsData {
    /// Defs with `guard_point`, all their nodes applied in order (0x56e650).
    pub guard_points: Vec<(String, guard_point::GuardPointDef)>,
    /// Number of `guard_point` nodes (logovo_bear has two).
    pub guard_point_nodes: usize,
    /// Defs with a `jailer` node (empty node, no fields).
    pub jailers: Vec<String>,
    /// Defs with `sewers` / `Sewers`, nodes applied in order (0x53d960).
    pub sewers: Vec<(String, sewers::SewersDef)>,
    /// Number of `sewers` nodes.
    pub sewers_nodes: usize,
    /// Defs with a `grave_extender` node (no fields).
    pub grave_extenders: Vec<String>,
    /// `parts_builder` nodes (0x4f6e80), one entry per node.
    pub parts_builders: Vec<(String, parts_builder::PartsBuilderDef)>,
}

impl GuardsData {
    /// Collect the nodes from already loaded defs.
    pub fn from_defs(defs: &[EntityDef]) -> Self {
        let mut d = GuardsData::default();
        for def in defs {
            let mut gp: Option<guard_point::GuardPointDef> = None;
            for n in def.components("guard_point") {
                gp.get_or_insert_with(Default::default).apply_node(n);
                d.guard_point_nodes += 1;
            }
            if let Some(g) = gp {
                d.guard_points.push((def.name.clone(), g));
            }
            let mut sw: Option<sewers::SewersDef> = None;
            for n in def.components("sewers") {
                sw.get_or_insert_with(Default::default).apply_node(n);
                d.sewers_nodes += 1;
            }
            if let Some(s) = sw {
                d.sewers.push((def.name.clone(), s));
            }
            for _ in def.components("jailer") {
                d.jailers.push(def.name.clone());
            }
            for _ in def.components("grave_extender") {
                d.grave_extenders.push(def.name.clone());
            }
            for n in def.components("parts_builder") {
                d.parts_builders.push((def.name.clone(), parts_builder::PartsBuilderDef::from_node(n)));
            }
        }
        d
    }

    /// Load every entity def of the install and collect the nodes.
    pub fn load(vfs: &Vfs) -> Result<Self, GuardsError> {
        let report = m2_def::load_all(vfs)?;
        Ok(Self::from_defs(&report.defs))
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    fn install() -> Option<Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".to_string());
        match Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)) {
            Ok(v) => Some(v),
            Err(e) => {
                println!("install not found at {path} ({e:?}); skipping");
                None
            }
        }
    }

    fn sorted(mut v: Vec<String>) -> Vec<String> {
        v.sort();
        v
    }

    #[test]
    fn every_node_loads_with_known_values() {
        let Some(vfs) = install() else { return };
        let data = GuardsData::load(&vfs).unwrap();

        // guard_point: 42 nodes in 41 defs (with includes expanded), all valid, three radius pairs
        assert_eq!(data.guard_point_nodes, 42);
        assert_eq!(data.guard_points.len(), 41);
        let castle = &data.guard_points.iter().find(|(n, _)| n == "castle").unwrap().1;
        assert_eq!((castle.zone_radius, castle.guard_radius), (15.0, 20.0));
        let mut pairs = std::collections::BTreeMap::new();
        for (name, g) in &data.guard_points {
            assert!(g.warnings.is_empty(), "{name}: {:?}", g.warnings);
            assert_eq!((g.delta_angle, g.start_angle, g.debug_info, g.guards.is_none()), (144.0, 0.0, false, true), "{name}");
            *pairs.entry((g.zone_radius.to_bits(), g.guard_radius.to_bits())).or_insert(0) += 1;
        }
        println!("guard point radius pairs (zone bits, guard bits) -> defs: {pairs:?}");
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs.get(&(20f32.to_bits(), 25f32.to_bits())), Some(&27));
        let odd: Vec<&String> = data.guard_points.iter().filter(|(_, g)| g.zone_radius == 12.0).map(|(n, _)| n).collect();
        println!("zone 12 / guard 18: {odd:?}");
        assert_eq!(odd.len(), 3);

        // jailer: castle, mks_castle and the expansion castles (includes expanded)
        assert_eq!(sorted(data.jailers.clone()), ["castle", "castle_pp1", "castle_pp2_evil", "castle_pp2_graft", "mks_castle"].map(String::from).to_vec());

        // sewers: 9 nodes (7 lowercase + graveyards' "Sewers"), two with levels
        assert_eq!(data.sewers_nodes, 9);
        assert_eq!(data.sewers.len(), 9);
        let lv = |n: &str| data.sewers.iter().find(|(d, _)| d == n).map(|(_, s)| s.levels.clone()).unwrap();
        assert_eq!(lv("sewers"), vec!["".to_string(), "sewers_l1".to_string()]);
        assert_eq!(lv("sewers_king"), vec!["".to_string(), "sewers_king_l1".to_string()]);
        assert!(lv("graveyard").is_empty() && lv("mks_graveyard").is_empty() && lv("sewers_l1").is_empty());
        for (name, s) in &data.sewers {
            assert_eq!((s.current_level, s.terrain_planed, s.guild_entities.len()), (0, false, 0), "{name}");
        }

        // grave_extender: the two graveyards
        assert_eq!(sorted(data.grave_extenders.clone()), vec!["graveyard".to_string(), "mks_graveyard".to_string()]);

        // parts_builder: three taverns, all empty
        let names = sorted(data.parts_builders.iter().map(|(n, _)| n.clone()).collect());
        assert_eq!(names, vec!["mks_tavern".to_string(), "tavern".to_string(), "unique_portal_tavern".to_string()]);
        for (_, p) in &data.parts_builders {
            assert_eq!(p, &parts_builder::PartsBuilderDef::default());
        }
    }
}
