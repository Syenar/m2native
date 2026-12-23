//! Per-entity data that the gameplay and pathing code share, read from the
//! entity definitions (`m2_def::EntityDef` extender nodes).
//!
//! `zones` (xEntity zones extender) says which of an entity's volumes are
//! its own areas and which obstacle class they are for the pather: the
//! class name indexes `set/obstacles.set`, and each pass-ability profile in
//! `set/pp_profiles.set` gives a cost per class (m2_sim::pather::Profile).
//! These are the areas whose cost the pather adds when a path crosses other
//! entities (xPather::PassageCost over areas, scene.dll 0x100eeb30); see
//! docs/gameplay.md, "Entity areas".

use m2_def::EntityDef;
use m2_sdl::Node;

/// Obstacle class names in id order (`set/obstacles.set`; nothing 0,
/// fly_over 1, destructable 2, no_pass 3 in the shipped file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObstacleClasses(pub Vec<String>);

impl ObstacleClasses {
    pub fn parse(text: &str) -> Result<Self, m2_sdl::ParseError> {
        let doc = m2_sdl::parse(text.as_bytes())?;
        Ok(ObstacleClasses(doc.nodes().map(|n| n.name.clone()).collect()))
    }

    pub fn load(vfs: &m2_vfs::Vfs) -> Result<Self, Box<dyn std::error::Error>> {
        let b = vfs.read("set/obstacles.set")?;
        let t: String = b.iter().map(|&c| c as char).collect();
        Ok(Self::parse(&t)?)
    }

    /// The class id of a name (case-insensitive); None if the file lacks it.
    pub fn id(&self, name: &str) -> Option<u8> {
        self.0.iter().position(|n| n.eq_ignore_ascii_case(name)).map(|i| i as u8)
    }
}

/// One `zones` node of an entity definition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Zones {
    /// `ObstacleID "name"`: the pather obstacle class of the entity's areas.
    pub obstacle: Option<String>,
    /// `Collider "name"` entries (set/colliders.set physics classes).
    pub colliders: Vec<String>,
    /// `body {proper ...}`: the entity's own volumes (e.g. `body sensible`).
    pub proper: Vec<String>,
    /// `body {permit ...}`: volumes the zones accept (e.g. `body`).
    pub permit: Vec<String>,
}

fn words(n: &Node) -> Vec<String> {
    n.values().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

impl Zones {
    pub fn parse(n: &Node) -> Self {
        let mut z = Zones::default();
        for c in n.children() {
            if c.name.eq_ignore_ascii_case("ObstacleID") {
                z.obstacle = words(c).into_iter().next();
            } else if c.name.eq_ignore_ascii_case("Collider") {
                z.colliders.extend(words(c));
            } else if c.name.eq_ignore_ascii_case("body") {
                for b in c.children() {
                    if b.name.eq_ignore_ascii_case("proper") {
                        z.proper.extend(words(b));
                    } else if b.name.eq_ignore_ascii_case("permit") {
                        z.permit.extend(words(b));
                    }
                }
            }
        }
        z
    }
}

/// Every `zones` node of a definition, in file order (most have one; 142
/// shipped buildings add a second with only `Collider "can_stir"`).
pub fn zones(def: &EntityDef) -> Vec<Zones> {
    def.components("zones").map(Zones::parse).collect()
}

/// The entity's obstacle class name: the first `ObstacleID` of its zones.
pub fn obstacle(def: &EntityDef) -> Option<String> {
    zones(def).into_iter().find_map(|z| z.obstacle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn parse_zones() {
        let doc = m2_sdl::parse(br#"{"zones" {ObstacleID "fly_over"} {body {proper body sensible} {permit body}}} {zones {Collider "can_stir"}}"#).unwrap();
        let z: Vec<Zones> = doc.nodes().map(Zones::parse).collect();
        assert_eq!(z[0].obstacle.as_deref(), Some("fly_over"));
        assert_eq!(z[0].proper, ["body", "sensible"]);
        assert_eq!(z[0].permit, ["body"]);
        assert_eq!(z[1].colliders, ["can_stir"]);
        let oc = ObstacleClasses::parse("{\"nothing\"}\n{\"fly_over\"}\n{\"destructable\"}\n{\"no_pass\"}\n;{\"fire\" \"damage\"}\n").unwrap();
        assert_eq!(oc.id("FLY_OVER"), Some(1));
        assert_eq!(oc.id("construction"), None);
    }

    #[test]
    fn install_zones() {
        let Some(vfs) = super::super::install::vfs() else { return };
        let oc = ObstacleClasses::load(&vfs).unwrap();
        assert_eq!(oc.0, ["nothing", "fly_over", "destructable", "no_pass"]);
        assert_eq!(oc.id("destructable"), Some(m2_sim::pather::obstacle::DESTRUCTABLE));
        let r = m2_def::load_all(&vfs).unwrap();
        let mut per_class: BTreeMap<String, usize> = BTreeMap::new();
        let mut nodes = 0;
        for d in &r.defs {
            let z = zones(d);
            nodes += z.len();
            if let Some(o) = obstacle(d) {
                assert!(oc.id(&o).is_some(), "{}: {o}", d.path);
                *per_class.entry(o).or_default() += 1;
            }
        }
        assert_eq!(nodes, 5391 + 2 * 142 + 3 + 8); // +8: defs with (include ...) expanded
        assert_eq!(per_class["destructable"], 5183);
        assert_eq!(per_class["fly_over"], 183);
        assert_eq!(per_class["no_pass"], 1);
    }
}
