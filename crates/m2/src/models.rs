//! Unit models: each def's skinned mesh, its clips, and the per-frame
//! geometry of every visible unit (posed on the CPU, placed in world space
//! and drawn with the scene's dynamic geometry).

use std::collections::HashMap;

use glam::{Mat3, Vec3};
use m2_render::gpu::Dynamic;
use m2_render::scene::{Draw, SkinClip};
use m2_render::{LoadOptions, Renderer, Scene, Vertex};
use m2_vfs::Vfs;

use m2_world::pieces::{self, BuildingState, Part, PieceFlags};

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
    /// The clip name behind each of `clips` (frame notifies are keyed by it).
    clip_names: HashMap<Anim, String>,
    /// Renderer texture index of each scene texture.
    tex: Vec<usize>,
    pub height: f32,
}

#[derive(Default)]
pub struct Models {
    sites: HashMap<String, Option<Site>>,
    index: Option<m2_render::scene::DefIndex>,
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
                } else if e.ruined.is_some_and(|t| w.now() - t < crate::world::RUIN_MS) {
                    // The ruin: at 0 % every breakable piece has broken
                    // off (0x53fdb0); what stays stands until the
                    // SoftDeleter takes the building away.
                    self.site_at(vfs, r, &e.def.name, &e.def.dir, e.upgrade.unwrap_or(0) as i32, Some((100.0, 0.0, false)), e.pos, e.z, e.fwd, d);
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

    /// A building put up during the game, assembled from the pieces its
    /// def's `structure` places on the bones of its model, as the map's
    /// buildings are (m2_render::buildings). One raised by a spawn program
    /// stands finished (first quant at full health: static mode). One
    /// bought is built up: its first quant ran at 10 % (pieces mode),
    /// then each rise from the percent its construction started at builds
    /// pieces in order (0x547a30), and completion takes the scaffolds away
    /// (0x544420).
    fn building(&mut self, vfs: &Vfs, r: &mut Renderer, e: &Ent, d: &mut Dynamic) {
        let pct = if e.max_hp > 0.0 { e.hp / e.max_hp * 100.0 } else { 100.0 };
        self.site_at(vfs, r, &e.def.name, &e.def.dir, e.upgrade.unwrap_or(0) as i32, e.site.map(|from| (from, pct, e.in_build)), e.pos, e.z, e.fwd, d);
    }

    /// Draw building `name` (def folder `dir`) at a spot. `site`: the
    /// percent construction started at, the percent now and whether it is
    /// still under construction; `None` for a finished building.
    #[allow(clippy::too_many_arguments)]
    pub fn site_at(&mut self, vfs: &Vfs, r: &mut Renderer, name: &str, dir: &str, upgrade: i32, site: Option<(f32, f32, bool)>, pos: m2_sim::loco::V2, z: f32, fwd: m2_sim::loco::V2, d: &mut Dynamic) {
        let key = name.to_ascii_lowercase();
        if !self.sites.contains_key(&key) {
            let s = self.load_site(vfs, r, &key, dir);
            if s.is_none() {
                eprintln!("no pieces for building {name} ({dir})");
            }
            self.sites.insert(key.clone(), s);
        }
        let Some(s) = self.sites[&key].as_ref() else { return };
        let mut parts: Vec<Part> = s
            .pieces
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut flags = PieceFlags::new(&p.name, p.keys);
                // Lower levels were built before this construction.
                if site.is_some() && flags.level < upgrade {
                    flags.built = true;
                }
                Part { flags, id: i as u32, pos: p.bone.pos }
            })
            .collect();
        let state = match site {
            None => {
                pieces::complete(&mut parts, upgrade);
                BuildingState::first_quant(s.upgrades, s.health, s.has_static, upgrade, 100.0)
            }
            Some((from, pct, in_build)) => {
                let mut st = BuildingState::first_quant(s.upgrades, s.health, s.has_static, upgrade, crate::world::build::START_HEALTH as f64 * 100.0);
                if pct > from {
                    pieces::rise(&mut parts, upgrade, from, pct, &mut -1.0);
                } else if from >= 100.0 {
                    // A finished preview: every piece up.
                    pieces::rise(&mut parts, upgrade, crate::world::build::START_HEALTH * 100.0, 100.0, &mut -1.0);
                }
                if !in_build {
                    pieces::complete(&mut parts, upgrade);
                }
                if pct < from {
                    // Damage (0x5485c0): with no hit point the top breaks
                    // first; at 0 % every breakable piece has gone.
                    pieces::fall(&mut parts, upgrade, from, pct, [0.0, 0.0, 1000.0], &mut -1.0);
                }
                st.set_health(pct as f64);
                st
            }
        };
        let f = glam::Vec3::new(fwd.x, fwd.y, 0.0).normalize_or(glam::Vec3::X);
        let rot = Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z);
        let at = Vec3::new(pos.x, pos.y, z);
        for (p, part) in s.pieces.iter().zip(&parts) {
            if !pieces::drawn(&state, &part.flags) {
                continue;
            }
            let Some(m) = self.cache.get(&format!("{}#piece", p.name)).and_then(Option::as_ref) else { continue };
            // The linked piece's matrix is the bone's with y negated
            // (eLinker::UpdatePosition, see m2_render::scene): in the
            // parent's mirrored model space the bone is M * bone * M.
            let b = p.bone;
            let mir = |v: [f32; 3]| [v[0], -v[1], v[2]];
            let xf = |v: [f32; 3]| mir(b.transform(mir(v)));
            let xd = |v: [f32; 3]| mir(b.rotate(mir(v)));
            place_with(m, &m.scene.vertices, rot, at, &xf, &xd, d);
        }
    }

    fn load_site(&mut self, vfs: &Vfs, r: &mut Renderer, key: &str, dir: &str) -> Option<Site> {
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(vfs));
        let info = m2_render::scene::DefInfo::load(vfs, index.path(key));
        let bdef = info.building?;
        let model = m2_render::scene::Model::load(vfs, dir)?;
        let world = model.skeleton.world();
        let mut pieces = Vec::new();
        for (bone, piece) in &bdef.places {
            let Some(b) = model.skeleton.find(bone) else { continue };
            let pname = piece.to_ascii_lowercase();
            let Some(ppath) = index.path(&pname).map(str::to_owned) else { continue };
            let pinfo = m2_render::scene::DefInfo::load(vfs, Some(&ppath));
            let pkey = format!("{pname}#piece");
            if !self.cache.contains_key(&pkey) {
                let pdir = ppath.rsplit_once('/').map_or("", |p| p.0);
                self.cache.insert(pkey, load_static(vfs, r, pdir));
            }
            pieces.push(SitePiece { name: pname, bone: world[b], keys: pinfo.piece.map(|p| p.keys).unwrap_or_default() });
        }
        Some(Site { has_static: bdef.has_static, upgrades: bdef.upgrades, health: bdef.health, pieces })
    }

    /// The clip a drawn unit shows and the frame it is at, as [`Models::build`]
    /// poses it; None until its model is loaded. World sound fires the
    /// clip's frame notifies from it.
    pub fn unit_clip(&self, e: &Ent) -> Option<(&str, f32)> {
        let m = self.cache.get(&e.def.name)?.as_ref()?;
        if e.unit.is_none() {
            return None;
        }
        let (anim, ms) = anim_of(e);
        let shown = if m.clips.contains_key(&anim) { anim } else { Anim::Idle };
        let c = m.clips.get(&shown)?;
        let n = c.frame_count().max(2) - 1;
        let f = ms as f32 / 1000.0 * c.fps;
        let frame = if anim == Anim::Death { f.min(n as f32) } else { f % n as f32 };
        Some((m.clip_names.get(&shown)?.as_str(), frame))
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
    let mut clip_names = HashMap::new();
    for (a, names) in CLIPS {
        if let Some((n, c)) = names.iter().find_map(|n| skin.load_clip(vfs, dir, n).ok().map(|c| (n, c))) {
            clips.insert(a, c);
            clip_names.insert(a, (*n).to_owned());
        }
    }
    let tex = scene.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
    let height = (scene.max.z - scene.min.z).clamp(0.5, 12.0);
    let _ = def;
    Some(Model { scene, clips, clip_names, tex, height })
}

fn load_static(vfs: &Vfs, r: &mut Renderer, dir: &str) -> Option<Model> {
    let opts = LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
    let scene = m2_render::load(vfs, dir, None, &opts).ok()?;
    if scene.indices.is_empty() {
        return None;
    }
    let tex = scene.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
    let height = (scene.max.z - scene.min.z).clamp(0.5, 40.0);
    Some(Model { scene, clips: HashMap::new(), clip_names: HashMap::new(), tex, height })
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

/// What drawing a building's pieces needs from its def and model.
struct Site {
    has_static: bool,
    upgrades: bool,
    health: bool,
    pieces: Vec<SitePiece>,
}

struct SitePiece {
    /// Piece def (lower case).
    name: String,
    /// The bone's world matrix in the building model.
    bone: m2_world::Matrix34,
    keys: m2_world::pieces::PieceKeys,
}

/// [`place`] with a model-space transform applied first.
fn place_with(m: &Model, pose: &[Vertex], rot: Mat3, at: Vec3, xf: &dyn Fn([f32; 3]) -> [f32; 3], xd: &dyn Fn([f32; 3]) -> [f32; 3], d: &mut Dynamic) {
    let base = d.vertices.len() as u32;
    let first = d.indices.len() as u32;
    for v in pose {
        let mut o = *v;
        o.pos = (rot * Vec3::from(xf(v.pos)) + at).into();
        o.normal = (rot * Vec3::from(xd(v.normal))).into();
        let t = rot * Vec3::from(xd([v.tangent[0], v.tangent[1], v.tangent[2]]));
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
        nd.center = (rot * Vec3::from(xf(dr.center)) + at).into();
        d.draws.push(nd);
    }
}
