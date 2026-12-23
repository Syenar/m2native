//! Unit models: each def's skinned mesh, its clips, and the per-frame
//! geometry of every visible unit (posed on the CPU, placed in world space
//! and drawn with the scene's dynamic geometry).

use std::collections::HashMap;

use glam::{Mat3, Vec3};
use m2_render::gpu::Dynamic;
use m2_render::scene::{Draw, SkinClip};
use m2_render::{LoadOptions, Renderer, Scene, Vertex};
use m2_vfs::Vfs;

use crate::world::{Ent, World};

/// What a unit is doing, for its clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Anim {
    Idle,
    Walk,
    Attack,
    Sleep,
    Death,
}

const CLIPS: [(Anim, &[&str]); 5] = [
    (Anim::Idle, &["idle"]),
    (Anim::Walk, &["walk", "ag_walk"]),
    (Anim::Attack, &["blow", "blow_01", "blow01", "range_attack", "cast01", "ag_idle"]),
    (Anim::Sleep, &["lazy_idle_lay_down", "lazy_idle", "idle"]),
    (Anim::Death, &["death", "death01", "death_02", "massive_death"]),
];

pub struct Model {
    scene: Scene,
    clips: HashMap<Anim, SkinClip>,
    /// Renderer texture index of each scene texture.
    tex: Vec<usize>,
    pub height: f32,
}

#[derive(Default)]
pub struct Models {
    cache: HashMap<String, Option<Model>>,
    pose: Vec<Vertex>,
}

impl Models {
    fn get(&mut self, vfs: &Vfs, r: &mut Renderer, dir: &str, def: &str) -> Option<&Model> {
        if !self.cache.contains_key(def) {
            let m = load(vfs, r, dir, def);
            if m.is_none() {
                eprintln!("no model for {def} ({dir})");
            }
            self.cache.insert(def.to_owned(), m);
        }
        self.cache.get(def).and_then(Option::as_ref)
    }

    /// Append the geometry of every visible unit, and of every building
    /// raised during the game (the map's own are part of the scene), to `d`;
    /// entities in the player's fog of war are left out.
    pub fn build(&mut self, vfs: &Vfs, r: &mut Renderer, w: &World, d: &mut Dynamic) {
        for e in w.ents.values() {
            // Hidden while its spot is unexplored for the player (VisibleByUser).
            if !w.seen(e) {
                continue;
            }
            if !e.is_unit() {
                if e.spawned && e.alive {
                    self.building(vfs, r, e, d);
                }
                continue;
            }
            if !e.visible() {
                continue;
            }
            let (anim, ms) = anim_of(e);
            let dir = e.def.dir.clone();
            let name = e.def.name.clone();
            if self.get(vfs, r, &dir, &name).is_none() {
                continue;
            }
            let m = self.cache[&name].as_ref().unwrap();
            let skin = m.scene.skin.as_ref();
            let clip = m.clips.get(&anim).or_else(|| m.clips.get(&Anim::Idle));
            self.pose.clear();
            self.pose.extend_from_slice(&m.scene.vertices);
            if let (Some(skin), Some(c)) = (skin, clip) {
                let n = c.frame_count().max(2) - 1;
                let f = ms as f32 / 1000.0 * c.fps;
                let frame = if anim == Anim::Death { f.min(n as f32) } else { f % n as f32 };
                skin.pose_clip(Some(c), frame, &mut self.pose);
            }
            place(m, &self.pose, e, d);
        }
    }

    /// A building put up during the game: its finished first level, the
    /// `NAME_l0` model next to the def (the map's buildings are assembled
    /// from pieces instead; construction is not shown).
    fn building(&mut self, vfs: &Vfs, r: &mut Renderer, e: &Ent, d: &mut Dynamic) {
        let name = &e.def.name;
        let key = format!("{name}#building");
        if !self.cache.contains_key(&key) {
            let l0 = format!("{}/{name}_l0", e.def.dir);
            let dir = if vfs.exists(&format!("{l0}/{name}_l0.mdl")) { l0 } else { e.def.dir.clone() };
            let m = load_static(vfs, r, &dir);
            if m.is_none() {
                eprintln!("no model for building {name} ({dir})");
            }
            self.cache.insert(key.clone(), m);
        }
        if let Some(m) = self.cache[&key].as_ref() {
            place(m, &m.scene.vertices, e, d);
        }
    }

    pub fn height(&self, def: &str) -> f32 {
        self.cache.get(def).and_then(Option::as_ref).map_or(2.0, |m| m.height)
    }
}

/// The clip and the time into it.
fn anim_of(e: &Ent) -> (Anim, u32) {
    let u = e.unit.as_ref().unwrap();
    if !e.alive {
        return (Anim::Death, u.anim_ms);
    }
    if u.anim_moving {
        return (Anim::Walk, u.anim_ms);
    }
    let fighting = u.task.as_ref().is_some_and(|t| t.fight.is_some());
    if fighting {
        return (Anim::Attack, u.anim_ms);
    }
    if u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::Sleep) {
        return (Anim::Sleep, u.anim_ms);
    }
    (Anim::Idle, u.anim_ms)
}

fn load(vfs: &Vfs, r: &mut Renderer, dir: &str, def: &str) -> Option<Model> {
    let opts = LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
    let scene = m2_render::load(vfs, dir, Some("idle"), &opts).or_else(|_| m2_render::load(vfs, dir, None, &opts)).ok()?;
    let skin = scene.skin.as_ref()?;
    let mut clips = HashMap::new();
    for (a, names) in CLIPS {
        if let Some(c) = names.iter().find_map(|n| skin.load_clip(vfs, dir, n).ok()) {
            clips.insert(a, c);
        }
    }
    let tex = scene.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
    let height = (scene.max.z - scene.min.z).clamp(0.5, 12.0);
    let _ = def;
    Some(Model { scene, clips, tex, height })
}

fn load_static(vfs: &Vfs, r: &mut Renderer, dir: &str) -> Option<Model> {
    let opts = LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
    let scene = m2_render::load(vfs, dir, None, &opts).ok()?;
    if scene.indices.is_empty() {
        return None;
    }
    let tex = scene.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
    let height = (scene.max.z - scene.min.z).clamp(0.5, 40.0);
    Some(Model { scene, clips: HashMap::new(), tex, height })
}

/// Posed model-space vertices to world space at the unit, appended to `d`
/// with the model's draws.
fn place(m: &Model, pose: &[Vertex], e: &Ent, d: &mut Dynamic) {
    // The model's x axis points along the unit's facing.
    let f = Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(Vec3::X);
    let rot = Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z);
    let at = Vec3::new(e.pos.x, e.pos.y, e.z);
    let base = d.vertices.len() as u32;
    let first = d.indices.len() as u32;
    for v in pose {
        let mut o = *v;
        o.pos = (rot * Vec3::from(v.pos) + at).into();
        o.normal = (rot * Vec3::from(v.normal)).into();
        let t = rot * Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2]);
        o.tangent = [t.x, t.y, t.z, v.tangent[3]];
        d.vertices.push(o);
    }
    d.indices.extend(m.scene.indices.iter().map(|i| i + base));
    for dr in &m.scene.draws {
        let mut nd: Draw = dr.clone();
        nd.first_index += first;
        let map = |t: Option<usize>| t.map(|i| m.tex.get(i).copied().unwrap_or(0));
        for t in nd.material.textures.iter_mut() {
            *t = map(*t);
        }
        nd.material.cube = map(nd.material.cube);
        nd.material.volume = map(nd.material.volume);
        nd.center = (rot * Vec3::from(dr.center) + at).into();
        d.draws.push(nd);
    }
}
