//! Unit models: each def's skinned mesh, its clips, and the per-frame
//! geometry of every visible unit (posed on the CPU, placed in world space
//! and drawn with the scene's dynamic geometry).

use std::collections::HashMap;

use glam::{Mat3, Vec3};
use m2_render::gpu::Dynamic;
use m2_render::material::Blend;
use m2_render::scene::{Draw, Layer, SkinClip};
use m2_render::{LoadOptions, Renderer, Scene, Vertex};
use m2_vfs::Vfs;

use m2_world::pieces::{self, BuildingState, Part, PieceFlags};

use crate::visuals::{FireBones, Visuals};
use crate::world::{Ent, Id, World};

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
    /// Draws whose diffuse texture is a texture-modifier slot
    /// (`name#value.dds`): (draw index, path).
    variants: Vec<(usize, String)>,
}

/// Where a unit was drawn last frame, for the effects riding on its bones.
struct Posed {
    def: String,
    rot: Mat3,
    at: Vec3,
    bones: Vec<m2_world::Matrix34>,
}

/// One `{effect}` desc of a VisialStateManager: the states it shows in
/// (upper case), the effect def and its bone in model space.
#[derive(Clone, Debug)]
pub struct StateFx {
    pub enable: Vec<String>,
    pub fx: String,
    pub bone: m2_world::Matrix34,
}

pub type StateFxs = Vec<StateFx>;

#[derive(Default)]
pub struct Models {
    sites: HashMap<String, Option<Site>>,
    index: Option<m2_render::scene::DefIndex>,
    cache: HashMap<String, Option<Model>>,
    pose: Vec<Vertex>,
    posed: HashMap<Id, Posed>,
    /// Renderer index of each texture variant loaded (None: missing).
    variant_tex: HashMap<String, Option<usize>>,
    /// Number of `prefix#N` texture variants shipped, by prefix.
    variant_count: HashMap<String, u32>,
    /// Fire bones of each building model.
    fires: HashMap<String, Option<FireBones>>,
    /// Visual state effects of each building def.
    state_fx: HashMap<String, Option<StateFxs>>,
    /// `{xform scale S}` of each def, by lower-case name.
    scales: HashMap<String, f32>,
    /// For each draw the last `site_at` added: whether it is of a
    /// `*nati_*` piece.
    site_nati: Vec<bool>,
    /// Fog fades (EntityOpacityHelper 0x59d000): opacity and whether the
    /// entity is in sight, by entity.
    fades: HashMap<Id, (f32, bool)>,
    /// World time of the last build, for the fades' step.
    last_ms: Option<i64>,
    /// The building `site_at` draws for, while `build` runs (piece fades).
    piece_owner: Option<Id>,
    /// Piece fades (BuildingPiece quant 0x540f60) by (building, piece):
    /// when the piece came up and when it went.
    piece_fades: HashMap<(Id, u32), PieceFade>,
    /// The pieces the world broke off the building `site_at` draws for
    /// (`World::piece_memo`), while `build` runs.
    piece_memo: Option<crate::world::build::PieceMemo>,
    /// The building's broken pieces' rigid-body motion since they broke
    /// (`world::piecebody::PieceBody::motion`), by piece index.
    piece_motions: HashMap<u32, ([[f32; 3]; 3], [f32; 3], [f32; 3])>,
    /// Buildings whose pieces have been drawn once (their first pieces
    /// show at once).
    piece_seen: std::collections::HashSet<Id>,
    /// Per unit: the clip shown, its last bone locals and the pose blend
    /// running into it (from locals, start ms, seconds).
    blends: HashMap<Id, UnitBlend>,
    /// Blend seconds into each clip, by def (pose states of `fsm.inc`).
    blend_times: HashMap<String, HashMap<String, f32>>,
}

struct UnitBlend {
    anim: Anim,
    last: Vec<m2_world::Matrix34>,
    from: Option<(Vec<m2_world::Matrix34>, i64, f32)>,
}

/// The most common pose-state blend time in the shipped `fsm.inc` files
/// (544 of 1,121 `{pose}` states), for clips without one.
pub const DEFAULT_BLEND_S: f32 = 0.25;

/// Blend seconds into each clip of a unit: `anim.inc` names the pose blends
/// (`{blend "pose_to_walk" {pose "walk" begin}}`), `fsm.inc`'s pose states
/// give their time (`{StateWork .. {pose} {AnimName "pose_to_walk" {speed
/// 0.25}}}`: for pose states `speed` is the blend duration, 0x4c8930). The
/// first state found for a clip wins [I: the FSM picks the state by path].
pub fn blend_times(vfs: &Vfs, dir: &str) -> HashMap<String, f32> {
    fn walk<'a>(items: &'a [m2_sdl::Item], name: &str, out: &mut Vec<&'a m2_sdl::Node>) {
        for it in items {
            if let m2_sdl::Item::Node(n) = it {
                if n.name.eq_ignore_ascii_case(name) {
                    out.push(n);
                }
                walk(&n.items, name, out);
            }
        }
    }
    let doc = |f: &str| vfs.read(&format!("{dir}/{f}")).ok().and_then(|b| m2_sdl::parse(&b).ok());
    let mut into: HashMap<String, String> = HashMap::new();
    if let Some(d) = doc("anim.inc") {
        let mut v = Vec::new();
        walk(&d.items, "blend", &mut v);
        for n in v {
            let Some(name) = n.value(0).and_then(m2_sdl::Value::as_str) else { continue };
            let Some(pose) = n.child("pose") else { continue };
            let begin = pose.values().nth(1).and_then(m2_sdl::Value::as_str).is_none_or(|w| w.eq_ignore_ascii_case("begin"));
            if let (Some(clip), true) = (pose.value(0).and_then(m2_sdl::Value::as_str), begin) {
                into.insert(name.to_ascii_lowercase(), clip.to_ascii_lowercase());
            }
        }
    }
    let mut out = HashMap::new();
    if let Some(d) = doc("fsm.inc") {
        let mut v = Vec::new();
        walk(&d.items, "StateWork", &mut v);
        for n in v {
            if n.child("pose").is_none() {
                continue;
            }
            for a in n.children().filter(|c| c.name.eq_ignore_ascii_case("AnimName")) {
                let Some(blend) = a.value(0).and_then(m2_sdl::Value::as_str) else { continue };
                let Some(clip) = into.get(&blend.to_ascii_lowercase()) else { continue };
                let speed = a.child("speed").and_then(|s| s.value(0)).and_then(m2_sdl::Value::as_f64).unwrap_or(DEFAULT_BLEND_S as f64) as f32;
                out.entry(clip.clone()).or_insert(speed);
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PieceFade {
    since: i64,
    gone: Option<i64>,
    /// A piece broken off a damaged building falls `drop` metres first
    /// (the original's rigid body, see [`DEBRIS_FADE_S`]).
    drop: f32,
    /// It falls as the world's rigid body: it stands
    /// `piecebody::WAIT_MS` from the break, then fades over `FADE_MS`.
    body: bool,
}

/// Gravity of the scripted fall [I: the original's piece is an
/// eRigidBody of the physics engine, not traced].
pub const DEBRIS_G: f32 = crate::world::build::PIECE_G;
/// A broken piece that came to rest fades by delta/6 a second and is
/// deleted at 0 (0x540f60, flag +0x3a after the rest test on its velocity
/// and angular velocity, 0x540100 × 6); at rest it spawns
/// `building_broken_parts` with a chance of one half (bit 8 of the synced
/// randomizer) [O].
pub const DEBRIS_FADE_S: f32 = 6.0;

/// Seconds a piece takes to fall `drop` metres.
fn fall_time(drop: f32) -> f32 {
    (2.0 * drop.max(0.0) / DEBRIS_G).sqrt()
}

/// A piece coming up fades in by delta·0.25 a second, set solid once past
/// 0.99 − delta·0.5 (0x540f60, flag +0x66) [I: from 0].
pub const PIECE_FADE_IN_S: f32 = 4.0;
/// A broken-off piece fades by delta/3 a second and is deleted at 0
/// (0x540f60, flag +0x64: 0x53f750, then 0x53f8b0). The port draws it
/// where it stood (no rigid-body fall).
pub const PIECE_FADE_OUT_S: f32 = 3.0;

/// The opacity of a piece fade at `now` (ms), None once it is gone.
fn piece_opacity(f: &PieceFade, now: i64) -> Option<f32> {
    let up = ((now - f.since) as f32 / 1000.0 / PIECE_FADE_IN_S).clamp(0.0, 1.0);
    match f.gone {
        None => Some(up),
        Some(g) if f.body => {
            use crate::world::piecebody::{FADE_MS, WAIT_MS};
            let o = 1.0 - (now - g - WAIT_MS).max(0) as f32 / FADE_MS as f32;
            (o > 0.0).then_some(o.min(up.max(0.0)))
        }
        Some(g) if f.drop > 0.0 => {
            let t = (now - g) as f32 / 1000.0 - fall_time(f.drop);
            let o = 1.0 - t.max(0.0) / DEBRIS_FADE_S;
            (o > 0.0).then_some(o.min(up.max(0.0)))
        }
        Some(g) => {
            let o = 1.0 - (now - g) as f32 / 1000.0 / PIECE_FADE_OUT_S;
            (o > 0.0).then_some(o.min(up.max(0.0)).max(0.0))
        }
    }
}

/// UnitDeath `long_phases` `unit_putrefaction` (every shipped
/// `extenders/death.inc`: 1.5 s): phase 2 lowers the corpse's opacity by
/// delta / this (0x553e90) from the end of its death clip (notify 0x37
/// with `FINAL_DEATH`, 0x553730 -> 0x553090(2)) until phase 7 takes it.
pub const PUTREFACTION_S: f32 = 1.5;

/// Draw `d.draws[first..]` at `opacity` the way eScene::Paint
/// (scene.dll 0x1009faf0) does below 1: the entity's operations go to
/// L_ALPHAZWRITE with the alpha of its colour scaled (round(o·255)); a
/// primitive under alpha 0x33 casts no shadow (AddPrimitive).
pub fn fade_draws(d: &mut Dynamic, first: usize, opacity: f32) {
    if opacity >= 1.0 {
        return;
    }
    for dr in &mut d.draws[first..] {
        // Opacities multiply (a piece's fade inside its building's).
        let a = (dr.material.opacity * opacity.clamp(0.0, 1.0) * 255.0).round() / 255.0;
        dr.material.opacity = a;
        if dr.layer < Layer::Alpha {
            dr.layer = Layer::AlphaZWrite;
        }
        if matches!(dr.material.blend, Blend::None | Blend::Invalid | Blend::Test | Blend::TestEqual) {
            dr.material.set_blend(Blend::Blend, 0);
        }
        if a < 0x33 as f32 / 255.0 {
            dr.material.flags &= !m2_render::scene::flags::CAST;
        }
    }
}

/// The fog fade step (0x59d000): towards 1 while in sight, towards 0
/// out of it, `dt` seconds a unit.
/// A ruin's opacity with `left_ms` of its 6 s to go (SoftDeleter 0x744ca0).
pub fn ruin_opacity(left_ms: i64) -> f32 {
    (left_ms as f32 / crate::world::RUIN_MS as f32).clamp(0.01, 1.0)
}

pub fn fog_step(o: f32, shown: bool, dt: f32) -> f32 {
    (if shown { o + dt } else { o - dt }).clamp(0.0, 1.0)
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
    pub fn build(&mut self, vfs: &Vfs, r: &mut Renderer, w: &World, vis: &Visuals, d: &mut Dynamic) {
        self.posed.clear();
        let now = w.now();
        let dt = self.last_ms.map_or(0.0, |l| ((now - l) as f32 / 1000.0).clamp(0.0, 1.0));
        self.last_ms = Some(now);
        self.fades.retain(|id, _| w.ents.contains_key(id));
        self.piece_fades.retain(|k, _| w.ents.contains_key(&k.0));
        self.piece_seen.retain(|id| w.ents.contains_key(id));
        self.blends.retain(|id, _| w.ents.contains_key(id));
        for e in w.ents.values() {
            // Hidden while its spot is unexplored for the player
            // (VisibleByUser); a change fades over a second (0x59d000).
            let shown = w.seen(e);
            let fade = self.fades.entry(e.id).or_insert((if shown { 1.0 } else { 0.0 }, shown));
            fade.0 = fog_step(fade.0, shown, dt);
            fade.1 = shown;
            let fog = fade.0;
            if fog <= 0.0 {
                continue;
            }
            let first = d.draws.len();
            self.piece_owner = Some(e.id);
            self.piece_memo = w.piece_memo.get(&e.id).cloned();
            self.piece_motions = w.piece_bodies.iter().filter(|p| p.owner == e.id as u64).filter_map(|p| p.motion().map(|m| (p.index, m))).collect();
            self.entity(vfs, r, w, vis, e, d);
            self.piece_owner = None;
            self.piece_memo = None;
            self.piece_motions.clear();
            let corpse = self.corpse_opacity(e);
            // An opened chest fades out over its last second (LootPickup
            // 0x725e30 lowers the opacity by the quant delta) [O].
            let loot = w.heroes.loot.get(&e.id).map_or(1.0, |l| l.opacity.clamp(0.0, 1.0));
            fade_draws(d, first, fog * corpse * loot);
        }
        self.extras(vfs, r, vis, d);
    }

    /// A dead unit's opacity: 1 through its death clip, then down over
    /// [`PUTREFACTION_S`].
    fn corpse_opacity(&self, e: &Ent) -> f32 {
        let Some(u) = e.unit.as_ref().filter(|_| !e.alive) else { return 1.0 };
        let clip = self.cache.get(&e.def.name).and_then(Option::as_ref).and_then(|m| m.clips.get(&Anim::Death));
        let len = clip.map_or(0.0, |c| (c.frame_count().max(2) - 1) as f32 / c.fps.max(1e-3));
        let t = u.anim_ms as f32 / 1000.0 - len;
        (1.0 - t.max(0.0) / PUTREFACTION_S).clamp(0.0, 1.0)
    }

    fn entity(&mut self, vfs: &Vfs, r: &mut Renderer, w: &World, vis: &Visuals, e: &Ent, d: &mut Dynamic) {
        {
            if !e.is_unit() {
                if (e.spawned || w.upgraded_map_building(e)) && e.alive {
                    let first = d.draws.len();
                    self.building(vfs, r, e, d);
                    // `*nati_*` pieces in the kingdom's colour (0x65c8a0).
                    if let Some(k) = e.kingdom.and_then(|k| w.kingdoms.list.get(k)) {
                        let c = k.color;
                        let rgb = [((c >> 16) & 0xff) as f32 / 255.0, ((c >> 8) & 0xff) as f32 / 255.0, (c & 0xff) as f32 / 255.0];
                        for (dr, nati) in d.draws[first..].iter_mut().zip(&self.site_nati) {
                            if *nati {
                                dr.material.tfactor = [rgb[0], rgb[1], rgb[2], dr.material.tfactor[3]];
                            }
                        }
                    }
                } else if e.ruined.is_some_and(|t| w.now() - t < crate::world::RUIN_MS) {
                    // The ruin: at 0 % every breakable piece has broken
                    // off (0x53fdb0); what stays stands until the
                    // SoftDeleter takes the building away.
                    let first = d.draws.len();
                    self.site_at(vfs, r, &e.def.name, &e.def.dir, e.upgrade.unwrap_or(0) as i32, Some((100.0, 0.0, false)), e.pos, e.z, e.fwd, d);
                    // SoftDeleter (0x745080 → quant 0x744ca0): the opacity
                    // is the time left over the 6 s, at least 0.01.
                    let left = crate::world::RUIN_MS - (w.now() - e.ruined.unwrap_or(0));
                    fade_draws(d, first, ruin_opacity(left));
                }
                return;
            }
            if !e.visible() {
                return;
            }
            let (anim, ms) = anim_of(e);
            let dir = e.def.dir.clone();
            let name = e.def.name.clone();
            let k = self.def_scale(vfs, &name);
            if self.get(vfs, r, &dir, &name).is_none() {
                return;
            }
            // Texture modifiers (M2TexModManager 0x7258e0, Armour
            // `texture`): the variant each modded draw shows.
            let over = {
                let m = self.cache[&name].as_ref().unwrap();
                let variants = m.variants.clone();
                let armour = vis.looks.armour_texture(&e.fighter.items).map(str::to_owned);
                let mut over = Vec::new();
                for (di, path) in variants {
                    let Some(p) = self.variant_path(vfs, &path, e.id, armour.as_deref()) else { continue };
                    if let Some(t) = variant_texture(vfs, r, &mut self.variant_tex, &p) {
                        over.push((di, t));
                    }
                }
                over
            };
            let m = self.cache[&name].as_ref().unwrap();
            let skin = m.scene.skin.as_ref();
            let clip = m.clips.get(&anim).or_else(|| m.clips.get(&Anim::Idle));
            self.pose.clear();
            self.pose.extend_from_slice(&m.scene.vertices);
            let mut bones = Vec::new();
            if let (Some(skin), Some(c)) = (skin, clip) {
                let n = c.frame_count().max(2) - 1;
                let f = ms as f32 / 1000.0 * c.fps;
                let frame = if anim == Anim::Death { f.min(n as f32) } else { f % n as f32 };
                let target = skin.locals(Some(c), frame);
                // A clip change blends from the pose shown (the blend
                // animator: linear weight over the pose state's time).
                let now = self.last_ms.unwrap_or(0);
                let times = self.blend_times.entry(name.clone()).or_insert_with(|| blend_times(vfs, &dir));
                let clip_name = m.clip_names.get(&anim).cloned().unwrap_or_default();
                let ub = self.blends.entry(e.id).or_insert_with(|| UnitBlend { anim, last: target.clone(), from: None });
                if ub.anim != anim {
                    let dur = times.get(&clip_name).copied().unwrap_or(DEFAULT_BLEND_S);
                    ub.from = (dur > 0.001 && ub.last.len() == target.len()).then(|| (ub.last.clone(), now, dur));
                    ub.anim = anim;
                }
                let locals = match &ub.from {
                    Some((from, t0, dur)) => {
                        let w = ((now - t0) as f32 / 1000.0 / dur).clamp(0.0, 1.0);
                        if w >= 1.0 {
                            ub.from = None;
                            target
                        } else {
                            m2_render::scene::blend_locals(from, &target, w)
                        }
                    }
                    None => target,
                };
                skin.pose_locals(&locals, &mut self.pose);
                bones = skin.bones_locals(&locals);
                ub.last = locals;
            } else if let Some(skin) = skin {
                bones = skin.bones(None, 0.0);
            }
            let (rot, at) = placement(e);
            let rot = rot * k;
            place(m, &self.pose, rot, at, d, &over);
            self.posed.insert(e.id, Posed { def: name.clone(), rot, at, bones });
            // Equipment on the hero's bones (ItemsAttachment, unit_decour
            // `Upgrades` and the weapon).
            if e.alive {
                let level = e.fighter.level.level;
                for (item, bone) in vis.looks.attachments(&e.def.name, level, &e.fighter.items) {
                    let Some(bw) = self.bone_world(e.id, &bone) else { continue };
                    self.attach(vfs, r, &item, bw, d);
                }
            }
        }
    }

    /// Missiles in flight.
    fn extras(&mut self, vfs: &Vfs, r: &mut Renderer, vis: &Visuals, d: &mut Dynamic) {
        // Missiles in flight.
        for f in &vis.flights {
            if f.hidden || f.model.is_empty() || f.model == "empty" {
                continue;
            }
            self.attach(vfs, r, &format!("missile:{}", f.model), crate::visuals::flight_matrix(f), d);
        }
    }

    /// The texture a modded draw of unit `id` shows: tracery variants are
    /// picked at random once per unit (the game uses `rand()`; here a hash
    /// of the id), armour slots take the hero's armour grade `texture`.
    fn variant_path(&mut self, vfs: &Vfs, path: &str, id: Id, armour: Option<&str>) -> Option<String> {
        let (head, tail) = path.rsplit_once('#')?;
        let ext = tail.rsplit_once('.').map_or("dds", |t| t.1);
        if head.to_ascii_lowercase().contains("tracery_") {
            let n = *self.variant_count.entry(head.to_owned()).or_insert_with(|| (0..16).take_while(|k| vfs.exists(&format!("{head}#{k}.{ext}"))).count() as u32);
            if n <= 1 {
                return None;
            }
            let h = id.wrapping_mul(0x9e37_79b9).rotate_left(13);
            return Some(format!("{head}#{}.{ext}", h % n));
        }
        if tail.to_ascii_lowercase().starts_with("armour") {
            let a = armour?;
            let p = format!("{head}#{a}.{ext}");
            return (p != path).then_some(p);
        }
        None
    }

    /// Draw item model `name` (an `entity/items/**/<name>` model; with a
    /// `missile:` prefix, `entity/items/missile/<name>`) at a world matrix.
    fn attach(&mut self, vfs: &Vfs, r: &mut Renderer, name: &str, m: [[f32; 3]; 4], d: &mut Dynamic) {
        let key = format!("{}#item", name.to_ascii_lowercase());
        if !self.cache.contains_key(&key) {
            let dir = match name.strip_prefix("missile:") {
                Some(n) => Some(format!("entity/items/missile/{n}")),
                None => {
                    let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(vfs));
                    index.path(&name.to_ascii_lowercase()).and_then(|p| p.rsplit_once('/')).map(|p| p.0.to_owned())
                }
            };
            let model = dir.and_then(|dir| load_static(vfs, r, &dir));
            if model.is_none() {
                eprintln!("no item model {name}");
            }
            self.cache.insert(key.clone(), model);
        }
        let Some(model) = self.cache.get(&key).and_then(Option::as_ref) else { return };
        let rot = Mat3::from_cols(m[0].into(), m[1].into(), m[2].into());
        place_with(model, &model.scene.vertices, rot, Vec3::from(m[3]), &|v| v, &|v| v, d);
    }

    /// The matrix of an entity linked to a bone of unit `id` as drawn last
    /// frame (rows x, y, z, translation): the bone's world matrix with row 1
    /// negated (eLinker::UpdatePosition, scene.dll 0x1008b9f0), which
    /// cancels the y mirror at the root of the linked model.
    pub fn bone_world(&self, id: Id, bone: &str) -> Option<[[f32; 3]; 4]> {
        let p = self.posed.get(&id)?;
        let skin = self.cache.get(&p.def)?.as_ref()?.scene.skin.as_ref()?;
        let b = p.bones.get(skin.bone_index(bone)?)?;
        let r = |v: [f32; 3]| (p.rot * Vec3::from(v)).into();
        let y: Vec3 = -(p.rot * Vec3::from(b.rows[1]));
        Some([r(b.rows[0]), y.into(), r(b.rows[2]), (p.rot * Vec3::from(b.pos) + p.at).into()])
    }

    /// Unit `id`'s bone `bone` as drawn last frame, in model space, with the
    /// placement (`rot` carries the def's scale) taking model space to the
    /// world: `rot * p + at`.
    pub fn posed_bone(&self, id: Id, bone: &str) -> Option<(m2_world::Matrix34, Mat3, Vec3)> {
        let p = self.posed.get(&id)?;
        let skin = self.cache.get(&p.def)?.as_ref()?.scene.skin.as_ref()?;
        Some((*p.bones.get(skin.bone_index(bone)?)?, p.rot, p.at))
    }

    /// The def's `{xform scale S}` (1 without one): eEntity::LoadIt
    /// (scene.dll 0x10002730) keeps it at entity+0x60 and the entity's world
    /// matrix carries it, so the model, the bones linked items hang on and the
    /// fire points all scale with it (heroes 1.0 to 1.45, the castle 0.6).
    pub fn def_scale(&mut self, vfs: &Vfs, name: &str) -> f32 {
        let key = name.to_ascii_lowercase();
        if let Some(&k) = self.scales.get(&key) {
            return k;
        }
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(vfs));
        let k = index
            .path(&key)
            .and_then(|p| vfs.read(p).ok())
            .and_then(|d| m2_sdl::parse(&d).ok())
            .and_then(|doc| doc.nodes().filter_map(m2_render::scene::def_scale).last())
            .unwrap_or(1.0);
        self.scales.insert(key, k);
        k
    }

    /// FXAttachment `defaults` fx of a missile model's def.
    pub fn missile_fx(&self, vfs: &Vfs, model: &str) -> Vec<String> {
        let Ok(src) = vfs.read(&format!("entity/items/missile/{model}/{model}.def")) else { return Vec::new() };
        let Ok(doc) = m2_sdl::parse(&src) else { return Vec::new() };
        let mut out = Vec::new();
        fn walk(n: &m2_sdl::Node, inside: bool, out: &mut Vec<String>) {
            let here = inside || n.name.eq_ignore_ascii_case("FXAttachment");
            if here && n.name.eq_ignore_ascii_case("defaults") {
                if let Some(fx) = n.values().filter_map(m2_sdl::Value::as_str).nth(1) {
                    out.push(fx.to_owned());
                }
            }
            for c in n.children() {
                walk(c, here, out);
            }
        }
        for n in doc.nodes() {
            walk(n, false, &mut out);
        }
        out
    }

    /// The `{effect}` descs of building `e`'s VisialStateManager
    /// (`"visialstatemanager"`, loader 0x42e090) with their bones in model
    /// space, with its rotation and spot; None for a def without any. The
    /// bone is found as eBone::Find from the entity's root finds it (0x535a30
    /// mode 1): the model's own bones first, then those of the pieces its
    /// `structure` places (the castle's `fx_torch_fire` is in
    /// `torch_base_castle`), as `sound::bone_at` for the door sounds.
    pub fn state_fx(&mut self, vfs: &Vfs, e: &Ent) -> Option<(StateFxs, Mat3, Vec3)> {
        let key = e.def.name.to_ascii_lowercase();
        if !self.state_fx.contains_key(&key) {
            let v = self.load_state_fx(vfs, &key, &e.def.dir);
            self.state_fx.insert(key.clone(), v);
        }
        let fxs = self.state_fx.get(&key)?.clone()?;
        let f = Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(Vec3::X);
        let rot = Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z) * self.def_scale(vfs, &e.def.name);
        Some((fxs, rot, Vec3::new(e.pos.x, e.pos.y, e.z)))
    }

    fn load_state_fx(&mut self, vfs: &Vfs, key: &str, dir: &str) -> Option<StateFxs> {
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(vfs));
        let path = index.path(key).map(str::to_owned)?;
        let doc = m2_sdl::parse(&vfs.read(&path).ok()?).ok()?;
        let mut descs = Vec::new();
        fn walk(n: &m2_sdl::Node, out: &mut Vec<(Vec<String>, String, String)>) {
            if n.name.eq_ignore_ascii_case("visialstatemanager") {
                for d in n.children().filter(|c| c.name.eq_ignore_ascii_case("desc") && c.child("effect").is_some()) {
                    let s = |k: &str| d.child(k).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str).map(str::to_owned);
                    let enable: Vec<String> = d.child("enable").map(|c| c.values().filter_map(m2_sdl::Value::as_str).map(|v| v.to_ascii_uppercase()).collect()).unwrap_or_default();
                    if let (Some(bone), Some(fx)) = (s("ref"), s("name")) {
                        if !fx.is_empty() {
                            out.push((enable, bone, fx));
                        }
                    }
                }
                return;
            }
            for c in n.children() {
                walk(c, out);
            }
        }
        for n in doc.nodes() {
            walk(n, &mut descs);
        }
        if descs.is_empty() {
            return None;
        }
        let model = m2_render::scene::Model::load(vfs, dir)?;
        let world = model.skeleton.world();
        let mut bones: HashMap<String, m2_world::Matrix34> = model.skeleton.bones.iter().zip(&world).map(|(b, w)| (b.name.to_ascii_lowercase(), *w)).collect();
        let info = m2_render::scene::DefInfo::load(vfs, Some(&path));
        for (place, piece) in info.building.map(|b| b.places).unwrap_or_default() {
            let Some(b) = model.skeleton.find(&place) else { continue };
            let Some(ppath) = index.path(&piece.to_ascii_lowercase()).map(str::to_owned) else { continue };
            let pdir = ppath.rsplit_once('/').map_or("", |p| p.0);
            let Some(pm) = m2_render::scene::Model::load(vfs, pdir) else { continue };
            for (pb, pw) in pm.skeleton.bones.iter().zip(pm.skeleton.world()) {
                bones.entry(pb.name.to_ascii_lowercase()).or_insert_with(|| pw.then(&world[b]));
            }
        }
        let out: StateFxs = descs.into_iter().filter_map(|(enable, bone, fx)| bones.get(&bone.to_ascii_lowercase()).map(|m| StateFx { enable, fx, bone: *m })).collect();
        (!out.is_empty()).then_some(out)
    }

    /// The `fire_*` bones of building `e`'s model, with its rotation and
    /// spot; None for a model without any.
    pub fn fire_bones(&mut self, vfs: &Vfs, e: &Ent) -> Option<(FireBones, Mat3, Vec3)> {
        let key = e.def.dir.to_ascii_lowercase();
        let bones = self
            .fires
            .entry(key)
            .or_insert_with(|| {
                let model = m2_render::scene::Model::load(vfs, &e.def.dir)?;
                let world = model.skeleton.world();
                let out: FireBones = model.skeleton.bones.iter().zip(world).filter_map(|(b, w)| crate::visuals::fire_of(&b.name).map(|(t, fx)| (t, fx, w))).collect();
                (!out.is_empty()).then_some(out)
            })
            .clone()?;
        let f = Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(Vec3::X);
        let rot = Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z) * self.def_scale(vfs, &e.def.name);
        Some((bones, rot, Vec3::new(e.pos.x, e.pos.y, e.z)))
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
        // A building that was never a site (an upgraded map building, see
        // `World::upgraded_map_building`, or one a spawner or script put
        // down) is drawn as one finished from 100 %.
        let from = e.site.or(Some(100.0));
        self.site_at(vfs, r, &e.def.name, &e.def.dir, e.upgrade.unwrap_or(0) as i32, from.map(|from| (from, pct, e.in_build)), e.pos, e.z, e.fwd, d);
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
        let scale = self.def_scale(vfs, name);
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
        // The pieces as the world broke them (nearest the attacker), once
        // it has: the stateless fall above is the top-first guess.
        if let Some(m) = self.piece_memo.as_ref().filter(|m| m.built.len() == parts.len()) {
            for (i, p) in parts.iter_mut().enumerate() {
                p.flags.built = m.built[i];
                p.flags.broken = m.broken[i];
            }
        }
        let f = glam::Vec3::new(fwd.x, fwd.y, 0.0).normalize_or(glam::Vec3::X);
        let rot = Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z) * scale;
        let at = Vec3::new(pos.x, pos.y, z);
        self.site_nati.clear();
        let now = self.last_ms.unwrap_or(0);
        let damaged = site.is_some_and(|(from, pct, in_build)| !in_build && pct < from);
        let owner = self.piece_owner;
        let first_sight = owner.is_some_and(|o| self.piece_seen.insert(o));
        for (i, (p, part)) in s.pieces.iter().zip(&parts).enumerate() {
            let on = pieces::drawn(&state, &part.flags);
            let mut opacity = 1.0;
            if let Some(o) = owner {
                let k = (o, i as u32);
                match (on, self.piece_fades.get_mut(&k)) {
                    (true, Some(f)) => {
                        if f.gone.is_some() {
                            *f = PieceFade { since: now, gone: None, drop: 0.0, body: false };
                        }
                    }
                    (true, None) => {
                        let since = if first_sight { now - (PIECE_FADE_IN_S * 1000.0) as i64 } else { now };
                        self.piece_fades.insert(k, PieceFade { since, gone: None, drop: 0.0, body: false });
                    }
                    (false, Some(f)) => {
                        if f.gone.is_none() {
                            f.gone = Some(now);
                            // Broken off by damage (not taken down by
                            // building work): it falls to the ground.
                            if damaged {
                                f.drop = (p.bone.pos[2] * scale).max(0.0);
                                f.body = self.piece_motions.contains_key(&(i as u32));
                            }
                        }
                    }
                    (false, None) => {}
                }
                match self.piece_fades.get(&k).map(|f| piece_opacity(f, now)) {
                    Some(Some(o)) => opacity = o,
                    Some(None) => {
                        self.piece_fades.remove(&k);
                        continue;
                    }
                    None => continue,
                }
            } else if !on {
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
            // The fall: the world's rigid body moves the piece
            // (`World::piece_bodies`); without one (a save before
            // STATE_VERSION 51), straight down to the land.
            let (mut at, mut rot) = (at, rot);
            // A body piece the world dropped (its rest draw's bit 8, or
            // its fade's end) is gone.
            let fade = owner.and_then(|o| self.piece_fades.get(&(o, i as u32)));
            if fade.is_some_and(|f| f.body && f.gone.is_some()) && !self.piece_motions.contains_key(&(i as u32)) {
                if let Some(o) = owner {
                    self.piece_fades.remove(&(o, i as u32));
                }
                continue;
            }
            if let Some((r, from, to)) = self.piece_motions.get(&(i as u32)) {
                let r = Mat3::from_cols(Vec3::new(r[0][0], r[1][0], r[2][0]), Vec3::new(r[0][1], r[1][1], r[2][1]), Vec3::new(r[0][2], r[1][2], r[2][2]));
                at = r * (at - Vec3::from(*from)) + Vec3::from(*to);
                rot = r * rot;
            } else if let Some(f) = owner.and_then(|o| self.piece_fades.get(&(o, i as u32))) {
                if let (Some(g), true) = (f.gone, f.drop > 0.0) {
                    let t = (now - g) as f32 / 1000.0;
                    at.z -= (0.5 * DEBRIS_G * t * t).min(f.drop);
                }
            }
            let first = d.draws.len();
            place_with(m, &m.scene.vertices, rot, at, &xf, &xd, d);
            fade_draws(d, first, opacity);
            let nati = p.name.contains("nati_");
            self.site_nati.extend(std::iter::repeat(nati).take(m.scene.draws.len()));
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
    let variants = scene
        .draws
        .iter()
        .enumerate()
        .filter_map(|(i, dr)| {
            let name = scene.texture_name(dr.material.textures[0]?)?;
            name.contains('#').then(|| (i, name.to_owned()))
        })
        .collect();
    Some(Model { scene, clips, clip_names, tex, height, variants })
}

fn load_static(vfs: &Vfs, r: &mut Renderer, dir: &str) -> Option<Model> {
    let opts = LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
    let scene = m2_render::load(vfs, dir, None, &opts).ok()?;
    if scene.indices.is_empty() {
        return None;
    }
    let tex = scene.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
    let height = (scene.max.z - scene.min.z).clamp(0.5, 40.0);
    Some(Model { scene, clips: HashMap::new(), clip_names: HashMap::new(), tex, height, variants: Vec::new() })
}

/// A unit's rotation and spot: the model's x axis points along its facing.
fn placement(e: &Ent) -> (Mat3, Vec3) {
    let f = Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(Vec3::X);
    (Mat3::from_cols(f, Vec3::new(-f.y, f.x, 0.0), Vec3::Z), Vec3::new(e.pos.x, e.pos.y, e.z))
}

/// A texture variant uploaded once.
fn variant_texture(vfs: &Vfs, r: &mut Renderer, cache: &mut HashMap<String, Option<usize>>, path: &str) -> Option<usize> {
    if let Some(t) = cache.get(path) {
        return *t;
    }
    let t = vfs.read(path).ok().and_then(|d| m2_render::texture::decode_dds(path, &d).ok()).map(|t| r.add_texture(&t));
    cache.insert(path.to_owned(), t);
    t
}

/// Posed model-space vertices to world space at the unit, appended to `d`
/// with the model's draws; `over` swaps the diffuse texture of some draws
/// (draw index, renderer texture).
fn place(m: &Model, pose: &[Vertex], rot: Mat3, at: Vec3, d: &mut Dynamic, over: &[(usize, usize)]) {
    let base = d.vertices.len() as u32;
    let first = d.indices.len() as u32;
    for v in pose {
        let mut o = *v;
        o.pos = (rot * Vec3::from(v.pos) + at).into();
        o.normal = (rot * Vec3::from(v.normal)).normalize_or_zero().into();
        let t = (rot * Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2])).normalize_or_zero();
        o.tangent = [t.x, t.y, t.z, v.tangent[3]];
        d.vertices.push(o);
    }
    d.indices.extend(m.scene.indices.iter().map(|i| i + base));
    for (di, dr) in m.scene.draws.iter().enumerate() {
        let mut nd: Draw = dr.clone();
        nd.first_index += first;
        let map = |t: Option<usize>| t.map(|i| m.tex.get(i).copied().unwrap_or(0));
        for t in nd.material.textures.iter_mut() {
            *t = map(*t);
        }
        if let Some(&(_, t)) = over.iter().find(|o| o.0 == di) {
            nd.material.textures[0] = Some(t);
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
        o.normal = (rot * Vec3::from(xd(v.normal))).normalize_or_zero().into();
        let t = (rot * Vec3::from(xd([v.tangent[0], v.tangent[1], v.tangent[2]]))).normalize_or_zero();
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

#[cfg(test)]
mod tests {
    use super::*;
    use m2_render::scene::{flags, Cull, DrawMaterial};

    /// 0x59d000: a second from hidden to shown and back, clamped.
    #[test]
    fn ruin_fades_over_six_seconds() {
        assert_eq!(ruin_opacity(6000), 1.0);
        assert!((ruin_opacity(3000) - 0.5).abs() < 1e-6);
        assert_eq!(ruin_opacity(0), 0.01);
    }

    #[test]
    fn fog_fade_takes_a_second() {
        let mut o = 0.0;
        for _ in 0..10 {
            o = fog_step(o, true, 0.05);
        }
        assert!((o - 0.5).abs() < 1e-5);
        o = fog_step(o, true, 0.6);
        assert_eq!(o, 1.0);
        assert_eq!(fog_step(0.2, false, 0.5), 0.0);
    }

    /// The pose blend times of a shipped unit: fsm.inc's pose states into
    /// anim.inc's blends.
    #[test]
    fn install_blend_times() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let t = blend_times(&vfs, "entity/units/citizens/warrior_student");
        assert_eq!(t.get("walk"), Some(&0.25), "{t:?}");
        assert!(t.contains_key("idle"), "{t:?}");
    }

    /// Half way between two bone locals.
    #[test]
    fn blend_locals_slerps_and_lerps() {
        use m2_world::Matrix34;
        let a = Matrix34 { rows: Matrix34::IDENTITY.rows, pos: [0.0; 3] };
        let s = std::f32::consts::FRAC_1_SQRT_2;
        // 90 degrees about z.
        let b = Matrix34::from_quat([0.0, 0.0, s, s], [2.0, 0.0, 0.0]);
        let m = &m2_render::scene::blend_locals(&[a], &[b], 0.5)[0];
        assert!((m.pos[0] - 1.0).abs() < 1e-6);
        let half = Matrix34::from_quat([0.0, 0.0, (std::f32::consts::PI / 8.0).sin(), (std::f32::consts::PI / 8.0).cos()], [0.0; 3]);
        for r in 0..3 {
            for c in 0..3 {
                assert!((m.rows[r][c] - half.rows[r][c]).abs() < 1e-5, "{:?} {:?}", m.rows, half.rows);
            }
        }
    }

    /// Piece fades: up over 4 s, down over 3 s from the break.
    #[test]
    fn piece_fades_in_and_out() {
        let f = PieceFade { since: 0, gone: None, drop: 0.0, body: false };
        assert_eq!(piece_opacity(&f, 2000), Some(0.5));
        assert_eq!(piece_opacity(&f, 9000), Some(1.0));
        let g = PieceFade { since: 0, gone: Some(10_000), drop: 0.0, body: false };
        assert!((piece_opacity(&g, 11_500).unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(piece_opacity(&g, 13_000), None);
        // A broken piece falls 4.905 m in 1 s, then fades over 6 s.
        let b = PieceFade { since: 0, gone: Some(10_000), drop: 4.905, body: false };
        assert_eq!(piece_opacity(&b, 10_900), Some(1.0));
        assert!((piece_opacity(&b, 14_000).unwrap() - 0.5).abs() < 1e-4);
        assert_eq!(piece_opacity(&b, 17_100), None);
    }

    /// eScene::Paint below opacity 1: L_ALPHAZWRITE, blended, alpha
    /// round(o·255), no shadow under 0x33.
    #[test]
    fn faded_draws_blend_and_stop_casting() {
        let mut m = DrawMaterial::simple(None);
        m.flags |= flags::CAST;
        let dr = Draw { first_index: 0, index_count: 3, layer: Layer::EntityOpaque, cull: Cull::Back, material: m, center: [0.0; 3] };
        let mut d = Dynamic { vertices: Vec::new(), indices: Vec::new(), draws: vec![dr.clone(), dr] };
        fade_draws(&mut d, 1, 1.0);
        assert_eq!(d.draws[1].layer, Layer::EntityOpaque);
        fade_draws(&mut d, 1, 0.5);
        assert_eq!(d.draws[0].layer, Layer::EntityOpaque);
        let f = &d.draws[1];
        assert_eq!((f.layer, f.material.blend, f.material.opacity), (Layer::AlphaZWrite, Blend::Blend, 128.0 / 255.0));
        assert!(f.material.flags & flags::CAST != 0);
        fade_draws(&mut d, 1, 0.1);
        assert!(d.draws[1].material.flags & flags::CAST == 0);
    }
}
