//! What the world needs from an entity definition, read once per def.

use std::collections::HashMap;
use std::rc::Rc;

use m2_def::{EntityDef, RpgTable};
use m2_game::behaviour::data::EntityBehaviour;
use m2_game::economy::income::TreasuresGenerator;
use m2_sdl::{Node, Value};
use m2_sim::loco::V2;
use m2_vfs::Vfs;
use m2_world::Skeleton;

use super::nav::Outline;

/// One definition, as the world uses it.
pub struct DefData {
    pub name: String,
    /// Folder of the def (the model folder).
    pub dir: String,
    pub classes: Vec<String>,
    pub mover: Option<m2_def::FootMover>,
    pub max_health: f32,
    pub dps: f32,
    /// Attack reach in metres (melee or ranged).
    pub reach: f32,
    pub behaviour: Option<EntityBehaviour>,
    /// `spawner_extender`: (`spawn_progs`, `global_spawn_progs`).
    pub spawner: Option<(String, String)>,
    pub generator: Option<TreasuresGenerator>,
    /// Obstacle outlines from the model's `zones` (model space).
    pub obstacles: Vec<Outline>,
    /// The `door_p` bone (model space).
    pub door: Option<[f32; 3]>,
    /// Bounding radius of the obstacles (selection and spacing).
    pub radius: f32,
    /// What the def (and its model) says about the fog of war: its FogVisor.
    pub fog: m2_render::fog::FogDef,
}

impl DefData {
    pub fn has_class(&self, c: &str) -> bool {
        self.classes.iter().any(|x| x.eq_ignore_ascii_case(c))
    }
    pub fn is_building(&self) -> bool {
        self.has_class("building")
    }
    pub fn is_unit(&self) -> bool {
        self.mover.is_some()
    }
}

pub struct Defs {
    index: m2_render::scene::DefIndex,
    rpg: Option<RpgTable>,
    cache: HashMap<String, Option<Rc<DefData>>>,
}

fn floats(n: &Node) -> Vec<f32> {
    n.values().filter_map(Value::as_f64).map(|v| v as f32).collect()
}

/// `{"zones" ... {obstacle "name" {polygon2 {radius r} {vertex x y}...} | {obb2 {center}{extent}{axis}}}}`.
fn zone_obstacles(doc: &m2_sdl::Document) -> Vec<Outline> {
    let mut out = Vec::new();
    for z in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("zones")) {
        for o in z.children().filter(|c| c.name.eq_ignore_ascii_case("obstacle")) {
            let name = o.value(0).and_then(Value::as_str).unwrap_or("").to_owned();
            if let Some(p) = o.child("polygon2") {
                let radius = p.child("radius").and_then(|r| r.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let verts: Vec<V2> = p
                    .children()
                    .filter(|c| c.name.eq_ignore_ascii_case("vertex"))
                    .filter_map(|c| {
                        let f = floats(c);
                        (f.len() >= 2).then(|| V2::new(f[0], f[1]))
                    })
                    .collect();
                if verts.len() >= 3 {
                    out.push(Outline { name, radius, verts });
                }
            } else if let Some(b) = o.child("obb2") {
                let get = |k: &str| b.child(k).map(floats).unwrap_or_default();
                let (c, e, a) = (get("center"), get("extent"), get("axis"));
                if c.len() >= 2 && e.len() >= 2 && a.len() >= 2 {
                    let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-6);
                    let (ax, ay) = (a[0] / l, a[1] / l);
                    let (px, py) = (-ay, ax);
                    let corner = |sx: f32, sy: f32| V2::new(c[0] + sx * e[0] * ax + sy * e[1] * px, c[1] + sx * e[0] * ay + sy * e[1] * py);
                    out.push(Outline { name, radius: 0.0, verts: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)] });
                }
            }
        }
    }
    out
}

impl Defs {
    pub fn new(vfs: &Vfs) -> Defs {
        Defs { index: m2_render::scene::DefIndex::new(vfs), rpg: RpgTable::load(vfs).ok(), cache: HashMap::new() }
    }

    pub fn get(&mut self, vfs: &Vfs, name: &str) -> Option<Rc<DefData>> {
        let key = name.to_ascii_lowercase();
        if let Some(d) = self.cache.get(&key) {
            return d.clone();
        }
        let d = self.load(vfs, &key).map(Rc::new);
        self.cache.insert(key, d.clone());
        d
    }

    fn load(&self, vfs: &Vfs, name: &str) -> Option<DefData> {
        let path = self.index.path(name)?.to_owned();
        let def = EntityDef::load(vfs, &path, self.rpg.as_ref()).ok()?;
        let dir = path.rsplit_once('/').map_or("", |p| p.0).to_owned();
        let stem = path.rsplit('/').next().unwrap_or("").trim_end_matches(".def").to_owned();
        let mdl = vfs.read(&format!("{dir}/{stem}.mdl")).ok().and_then(|d| m2_sdl::parse(&d).ok());
        let (obstacles, door) = match &mdl {
            Some(doc) => {
                let sk = Skeleton::parse(doc);
                let door = sk.find("door_p").map(|b| sk.world()[b].pos);
                (zone_obstacles(doc), door)
            }
            None => (Vec::new(), None),
        };
        let radius = obstacles.iter().flat_map(|o| o.verts.iter()).map(|v| (v.x * v.x + v.y * v.y).sqrt()).fold(0.0f32, f32::max);
        let spawner = def.component("spawner_extender").map(|n| {
            let s = |k: &str| n.child(k).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_owned();
            (s("spawn_progs"), s("global_spawn_progs"))
        });
        let generator = def.component("TreasuresGenerator").map(|n| {
            let mut g = TreasuresGenerator::default();
            g.load(n);
            g
        });
        let rpg = def.rpg.as_ref();
        Some(DefData {
            name: def.name.clone(),
            dir,
            classes: def.classes.clone(),
            mover: def.mover,
            max_health: rpg.map_or(100.0, |r| max_health(r, def.classes.iter().any(|c| c.eq_ignore_ascii_case("hero")), 1)).max(1.0),
            dps: rpg.map_or(5.0, |r| r.dps_hth.max(r.dps_range).max(r.dps_magic)),
            reach: rpg.map_or(1.5, |r| r.distance.h2h_da.max(r.distance.dst_da)).clamp(1.0, 25.0),
            behaviour: EntityBehaviour::from_def(&def),
            spawner,
            generator,
            obstacles,
            door,
            radius,
            fog: m2_render::fog::FogDef::load(vfs, Some(&path)),
        })
    }
}

/// Level factor of a hero's health (Majesty2.exe, a static initialiser
/// stores 1.2 at 0xad0510).
const HERO_HEALTH_FACTOR: f32 = 1.2;

/// A unit's maximum health from its `rpg_params` row, as the unit class
/// computes it (Majesty2.exe 0x66ca40, slot 4 of the RPG unit-class
/// interface): stamina plus maxHealth, times (level + 2) * 1.2 for units of
/// class `hero` (the tag at 0xacb734) and times 1 for everyone else. Perk,
/// item and spell bonuses, added on top in the game, are not modelled.
pub fn max_health(r: &m2_def::RpgParams, hero: bool, level: i64) -> f32 {
    let base = r.stamina + r.max_health;
    if hero {
        base * (level as f32 + 2.0) * HERO_HEALTH_FACTOR
    } else {
        base
    }
}
