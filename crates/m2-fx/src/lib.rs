//! Majesty 2 effects: `{fx ...}` definitions (pf.dll particle flows, sprite
//! views, decals, lights) simulated on the CPU, producing quads, point
//! lights and mesh requests for a renderer.
//!
//! Traced in the shipped DLLs (`docs/render/effects.md` has the whole
//! description and the open questions):
//!
//! * fx root and lifetime: scene.dll loader FUN_1006ae50 and notify
//!   FUN_1006aaf0 (start: first delay group and the minimum lifetime
//!   FUN_1006a900; tick: delay groups FUN_1006a810, delete check
//!   FUN_1006b340).
//! * Particles: pf.dll ([`flow`] for definitions; simulation in `sim.rs`).
//!   The game's particle pool outlives the entity; here an instance stays
//!   alive until its last particle is gone.
//! * Sprites: render.dll `xSprite`, `eFXAnimator`, `eTimer` ([`sprite`]).
//! * Sprite views, decals, lights: scene.dll ([`view`]).
//!
//! Nothing here ships game data: definitions and textures are read from the
//! player's install through [`m2_vfs::Vfs`].

pub mod flow;
mod math;
pub mod rng;
mod sdl;
mod sim;
pub mod sprite;
pub mod view;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

use anyhow::Context;
use m2_vfs::Vfs;

pub use flow::{Birth, FlowDef, PfOrientation, Shape, SkelOrientation, SkeletonShape, SpriteShape};
pub use rng::{Lcg, Rp};
pub use sprite::{Animator, Bitmap, Frame, SpriteDef, Timer};
pub use view::{FxDef, LightDef, SpriteOrientation, SpriteView, View, ViewDef};

use math::{add, cross, dot, len, mul, normalize, sub, Mat, V3};
use sim::{BirthState, Emitter, Particle};

/// Blend modes (render.dll SetupBlend 0x10019e10, names table 0x10065b08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Blend {
    /// Opaque: blend and alpha test off.
    None,
    /// Alpha test EQUAL, blend off.
    TestEqual,
    /// Alpha test GREATER, blend off.
    Test,
    /// Alpha test GREATER 0; SRCALPHA / INVSRCALPHA.
    Blend,
    /// Alpha test GREATER 0; ONE / INVSRCCOLOR.
    Add,
    /// REVSUBTRACT, ONE / ONE.
    Sub,
    /// DESTCOLOR / SRCCOLOR, no alpha test.
    Mod2x,
}

/// Render layers, by their render.dll names (plus scene.dll `halo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    Background,
    /// `entity_opaque` (L_ENTITY).
    Entity,
    /// `entity_opaque_biased`.
    EntityBiased,
    Ground,
    EntityAlphaTest,
    GroundStatic,
    GroundDynamic,
    GroundDecal,
    Alpha,
    AlphaZWrite,
    Halo,
    Debug,
}

impl Layer {
    pub fn parse(name: &str) -> Option<Layer> {
        Some(match name.to_ascii_lowercase().as_str() {
            "background" => Layer::Background,
            "entity" | "entity_opaque" => Layer::Entity,
            "entity_opaque_biased" => Layer::EntityBiased,
            "ground" => Layer::Ground,
            "entity_alphatest" => Layer::EntityAlphaTest,
            "groundstatic" => Layer::GroundStatic,
            "grounddynamic" => Layer::GroundDynamic,
            "grounddecal" => Layer::GroundDecal,
            "alpha" => Layer::Alpha,
            "alphazwrite" => Layer::AlphaZWrite,
            "halo" => Layer::Halo,
            "debug" => Layer::Debug,
            _ => return None,
        })
    }
}

/// Where a pf sprite is drawn: the scene, or the glow / refraction
/// post-process batches (`{target scene glow}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Scene,
    Glow,
    Refraction,
}

/// What the effects need from the map.
pub trait FxWorld {
    /// Land height at a point.
    fn ground(&self, x: f32, y: f32) -> f32;
    /// Water surface height; ground below it counts as water.
    fn water_altitude(&self) -> f32;
    /// Wind velocity (world units per second) for `force.wind`.
    fn wind(&self) -> [f32; 3];
}

/// Flat ground at one height, for tools and tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatWorld {
    pub ground: f32,
    pub water: f32,
    pub wind: [f32; 3],
}

impl Default for FlatWorld {
    fn default() -> Self {
        FlatWorld { ground: 0.0, water: f32::NEG_INFINITY, wind: [0.0; 3] }
    }
}

impl FxWorld for FlatWorld {
    fn ground(&self, _: f32, _: f32) -> f32 {
        self.ground
    }
    fn water_altitude(&self) -> f32 {
        self.water
    }
    fn wind(&self) -> [f32; 3] {
        self.wind
    }
}

/// The camera as world-space axes, the rows `eCamera::BuildView` (render
/// 0x10020f00) derives from a D3D LookAtLH with z up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FxView {
    pub eye: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    /// Informational; billboards use the axes above.
    pub yaw: f32,
    pub pitch: f32,
}

impl FxView {
    /// LookAtLH with z up: forward = at - eye, right = z x forward,
    /// up = forward x right.
    pub fn look_at(eye: [f32; 3], at: [f32; 3]) -> FxView {
        let forward = normalize(sub(at, eye)).unwrap_or([0.0, 0.0, 1.0]);
        let right = normalize(cross([0.0, 0.0, 1.0], forward)).unwrap_or([1.0, 0.0, 0.0]);
        let up = cross(forward, right);
        FxView { eye, right, up, forward, yaw: forward[1].atan2(forward[0]), pitch: forward[2].clamp(-1.0, 1.0).asin() }
    }
}

/// One textured quad.
#[derive(Debug, Clone, PartialEq)]
pub struct Quad {
    /// World positions in triangle-strip order: (x0,y0), (x0,y1), (x1,y0),
    /// (x1,y1) of the sprite rectangle, y running down the texture.
    pub corners: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    /// RGBA, with the particle opacity applied as the original does (all
    /// bytes for ADD / MOD2X, alpha only otherwise).
    pub color: [u8; 4],
    /// VFS path of the `.dds` (normalized: lowercase, no leading `/`).
    pub texture: String,
    pub blend: Blend,
    /// Alpha-test reference for TEST / TEST_EQUAL (128, a guess: the
    /// original takes it from the material); 0 otherwise.
    pub alpharef: u8,
    pub layer: Layer,
    pub target: Target,
    /// Distance along the camera forward axis: the alpha sort key.
    pub depth: f32,
}

/// A point (or spot) light.
#[derive(Debug, Clone, PartialEq)]
pub struct FxLight {
    pub position: [f32; 3],
    /// Spot direction: the bone's x row.
    pub direction: [f32; 3],
    /// `round(byte * visibility / 512) / 255` per channel, as the light view
    /// computes it (a white light at full visibility is about 0.5).
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub radius0: f32,
    pub spot: bool,
    pub angle: f32,
    pub angle0: f32,
    pub effect_on_ground: bool,
    pub priority: i32,
}

/// A mesh to draw for a `shape.skeleton` particle.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshRequest {
    /// Entity name, e.g. `blizzard_base` (an `entity/fx/fx_meshes` def).
    pub entity: String,
    pub animation: Option<String>,
    /// The pf `frame` channel: a tau over the animation's length.
    pub frame: f32,
    /// Rows x, y, z, translation (row vectors).
    pub matrix: [[f32; 3]; 4],
    pub color: [u8; 4],
    pub layer: Layer,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FxOutput {
    pub quads: Vec<Quad>,
    pub lights: Vec<FxLight>,
    pub meshes: Vec<MeshRequest>,
}

impl FxOutput {
    pub fn clear(&mut self) {
        self.quads.clear();
        self.lights.clear();
        self.meshes.clear();
    }
}

/// Loading context: the VFS (if any), the bitmap cache, the problems found.
pub(crate) struct Loader<'a> {
    vfs: Option<&'a Vfs>,
    bitmaps: &'a mut HashMap<String, Option<Arc<Bitmap>>>,
    pub warnings: Vec<String>,
    pub unknown: Vec<(String, u32)>,
}

impl Loader<'_> {
    pub fn warn(&mut self, line: u32, msg: String) {
        self.warnings.push(format!("line {line}: {msg}"));
    }

    pub fn unknown(&mut self, ctx: &str, e: &sdl::El) {
        self.unknown.push((format!("{ctx}:{}", e.key()), e.line()));
        self.warnings.push(format!("line {}: unknown {ctx} key '{}'", e.line(), e.name));
    }

    pub fn layer(&mut self, name: &str, line: u32) -> Option<Layer> {
        let l = Layer::parse(name);
        if l.is_none() {
            self.warn(line, format!("unknown layer '{name}'"));
        }
        l
    }

    pub fn bitmap(&mut self, name: &str, line: u32) -> Option<Arc<Bitmap>> {
        let base = sprite::resolve(name);
        if let Some(b) = self.bitmaps.get(&base) {
            return b.clone();
        }
        let Some(vfs) = self.vfs else {
            self.warn(line, format!("sprite {base}: no VFS to load it from"));
            return None;
        };
        let b = match sprite::load_bitmap(vfs, &base) {
            Ok(b) => Some(Arc::new(b)),
            Err(e) => {
                self.warn(line, format!("{e:#}"));
                None
            }
        };
        self.bitmaps.insert(base, b.clone());
        b
    }
}

/// Loaded fx definitions and the bitmaps they use.
#[derive(Debug, Default)]
pub struct FxLibrary {
    defs: HashMap<String, Arc<FxDef>>,
    bitmaps: HashMap<String, Option<Arc<Bitmap>>>,
}

impl FxLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load (or fetch from the cache) an fx definition by VFS path, e.g.
    /// `entity/fx/common/land_fx/fog.def`. A bare entity name (no `/`, no
    /// `.def`) is looked up with [`FxLibrary::find`].
    pub fn get(&mut self, vfs: &Vfs, def_path: &str) -> anyhow::Result<Arc<FxDef>> {
        let path = if !def_path.contains('/') && !def_path.ends_with(".def") {
            Self::find(vfs, def_path).with_context(|| format!("no fx entity named {def_path}"))?
        } else {
            m2_vfs::normalize(def_path)
        };
        if let Some(d) = self.defs.get(&path) {
            return Ok(d.clone());
        }
        let bytes = vfs.read(&path).with_context(|| format!("reading {path}"))?;
        let doc = m2_sdl::parse(&bytes).map_err(|e| anyhow::anyhow!("{path}: {e}"))?;
        self.insert(Some(vfs), path, &doc)
    }

    /// Load a definition from SDL text. Sprites resolve through `vfs` when
    /// given, and through bitmaps already in the cache either way.
    pub fn load_sdl(&mut self, vfs: Option<&Vfs>, path: &str, src: &[u8]) -> anyhow::Result<Arc<FxDef>> {
        let doc = m2_sdl::parse(src).map_err(|e| anyhow::anyhow!("{path}: {e}"))?;
        self.insert(vfs, m2_vfs::normalize(path), &doc)
    }

    /// Put a bitmap in the cache under a sprite name (resolved as
    /// `xSprite::Load` resolves it, relative to `/texture/fx/`).
    pub fn add_bitmap(&mut self, name: &str, b: Bitmap) {
        self.bitmaps.insert(sprite::resolve(name), Some(Arc::new(b)));
    }

    fn insert(&mut self, vfs: Option<&Vfs>, path: String, doc: &m2_sdl::Document) -> anyhow::Result<Arc<FxDef>> {
        let root = doc.nodes().filter_map(sdl::el).find(|e| e.is("fx")).with_context(|| format!("{path}: no {{fx}} root"))?;
        let mut ld = Loader { vfs, bitmaps: &mut self.bitmaps, warnings: Vec::new(), unknown: Vec::new() };
        let def = Arc::new(FxDef::load(&path, root, &mut ld));
        self.defs.insert(path, def.clone());
        Ok(def)
    }

    /// The def path of an entity name (`water_white_waves` ->
    /// `entity/fx/common/land_fx/water_white_waves.def`), as m2-def names
    /// entities by file stem; a def under `entity/fx/` wins.
    pub fn find(vfs: &Vfs, entity_name: &str) -> Option<String> {
        let want = format!("/{}.def", entity_name.trim().to_ascii_lowercase());
        let mut other = None;
        for n in vfs.names() {
            if n.starts_with("entity/") && n.ends_with(&want) {
                if n.starts_with("entity/fx/") {
                    return Some(n.to_string());
                }
                other.get_or_insert(n);
            }
        }
        other.map(str::to_string)
    }

    /// Bitmaps tried so far, with None for names that failed to load.
    pub fn bitmaps(&self) -> impl Iterator<Item = (&str, Option<&Arc<Bitmap>>)> {
        self.bitmaps.iter().map(|(k, v)| (k.as_str(), v.as_ref()))
    }
}

/// What [`check_install`] found.
#[derive(Debug, Clone, Default)]
pub struct CheckReport {
    /// `entity/**.def` files whose root is `{fx}`.
    pub defs: usize,
    pub loaded: usize,
    pub flows: usize,
    pub sprite_views: usize,
    pub decals: usize,
    pub lights: usize,
    /// Views of classes not run here, by class.
    pub other_views: BTreeMap<String, usize>,
    pub operators: usize,
    pub sprite_shapes: usize,
    pub skeleton_shapes: usize,
    pub bitmaps: usize,
    pub missing_bitmaps: Vec<String>,
    pub failures: Vec<String>,
    /// Load warnings, as `path: line N: message`.
    pub warnings: Vec<String>,
    /// Unknown keys as `context:key`: count, and the first place seen.
    pub unknown: BTreeMap<String, (usize, String)>,
}

impl fmt::Display for CheckReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "fx defs: {} found, {} loaded, {} failed", self.defs, self.loaded, self.failures.len())?;
        writeln!(
            f,
            "views: {} particle flows, {} sprite views, {} decals, {} lights; {} operators, {} sprite shapes, {} skeleton shapes",
            self.flows, self.sprite_views, self.decals, self.lights, self.operators, self.sprite_shapes, self.skeleton_shapes
        )?;
        writeln!(f, "bitmaps: {} loaded, {} missing; {} warnings", self.bitmaps, self.missing_bitmaps.len(), self.warnings.len())?;
        for (k, n) in &self.other_views {
            writeln!(f, "  view not run: {k} x{n}")?;
        }
        for (k, (n, at)) in &self.unknown {
            writeln!(f, "  unknown key: {k} x{n} (first: {at})")?;
        }
        for m in &self.missing_bitmaps {
            writeln!(f, "  missing bitmap: {m}")?;
        }
        for e in &self.failures {
            writeln!(f, "  failed: {e}")?;
        }
        for w in self.warnings.iter().take(20) {
            writeln!(f, "  warning: {w}")?;
        }
        if self.warnings.len() > 20 {
            writeln!(f, "  ... {} more warnings", self.warnings.len() - 20)?;
        }
        Ok(())
    }
}

/// Load every fx definition of the install and count what is in them.
pub fn check_install(vfs: &Vfs) -> CheckReport {
    let mut lib = FxLibrary::new();
    let mut r = CheckReport::default();
    let names: Vec<String> =
        vfs.names().into_iter().filter(|n| n.starts_with("entity/") && n.ends_with(".def")).map(str::to_string).collect();
    for name in names {
        let doc = match vfs.read(&name).map_err(anyhow::Error::from).and_then(|b| m2_sdl::parse(&b).map_err(anyhow::Error::from)) {
            Ok(d) => d,
            Err(e) => {
                if name.starts_with("entity/fx/") {
                    r.failures.push(format!("{name}: {e:#}"));
                }
                continue;
            }
        };
        if !doc.nodes().filter_map(sdl::el).next().is_some_and(|e| e.is("fx")) {
            continue;
        }
        r.defs += 1;
        let def = match lib.insert(Some(vfs), name.clone(), &doc) {
            Ok(d) => d,
            Err(e) => {
                r.failures.push(format!("{e:#}"));
                continue;
            }
        };
        r.loaded += 1;
        r.warnings.extend(def.warnings.iter().map(|w| format!("{name}: {w}")));
        for (k, line) in &def.unknown {
            r.unknown.entry(k.clone()).or_insert_with(|| (0, format!("{name} line {line}"))).0 += 1;
        }
        for v in &def.views {
            match &v.view {
                View::Flow(fl) => {
                    r.flows += 1;
                    r.operators += fl.op_count();
                    for s in &fl.shapes {
                        match s {
                            Shape::Sprite(_) => r.sprite_shapes += 1,
                            Shape::Skeleton(_) => r.skeleton_shapes += 1,
                        }
                    }
                }
                View::Sprite(_) => r.sprite_views += 1,
                View::Decal(_) => r.decals += 1,
                View::Light(_) => r.lights += 1,
                View::Other(k) => *r.other_views.entry(k.clone()).or_default() += 1,
            }
        }
    }
    for (k, b) in lib.bitmaps() {
        match b {
            Some(_) => r.bitmaps += 1,
            None => r.missing_bitmaps.push(k.to_string()),
        }
    }
    r.missing_bitmaps.sort();
    r
}

struct FlowRt {
    particles: Vec<Particle>,
    birth: BirthState,
    em: Emitter,
}

enum ViewRt {
    Flow(FlowRt),
    /// Sprite views and decals: the animator seed, the frame-animation phase
    /// (`asyncstart`), the ground height for F_GROUND, and for decals the
    /// quad cast at the last tick with whether its timer still runs.
    Sprite {
        seed: u32,
        phase_ms: u32,
        ground_z: f32,
        decal: Option<([[f32; 3]; 4], bool)>,
    },
    Light {
        seed: u32,
        restart_at: u32,
        dead: bool,
    },
    Other,
}

/// One running fx entity.
pub struct FxInstance {
    def: Arc<FxDef>,
    bone: Mat,
    rng: Lcg,
    /// Milliseconds since the instance started.
    now: u32,
    /// Start time of each delay group, ms.
    group_at: Vec<u32>,
    /// Per view: when it (or, for a pulsing light, its animator) started.
    started: Vec<Option<u32>>,
    views: Vec<ViewRt>,
    min_end: u32,
    finished: bool,
}

impl FxInstance {
    /// Start an fx at an emitter matrix (rows x, y, z, translation; row
    /// vectors as `m2_world::Matrix34`). `seed` drives every random choice.
    pub fn new(def: Arc<FxDef>, emitter: [[f32; 3]; 4], seed: u32) -> Self {
        let mut rng = Lcg::new(seed);
        // Delays are re-rolled for every clone of the entity (FUN_1006ada0).
        let mut group_at = vec![0u32];
        let mut acc = 0.0f32;
        for d in &def.delays {
            acc += d.sample(&mut rng);
            group_at.push((acc.max(0.0) * 1000.0) as u32);
        }
        let mut views = Vec::with_capacity(def.views.len());
        for v in &def.views {
            views.push(match &v.view {
                View::Flow(_) => ViewRt::Flow(FlowRt { particles: Vec::new(), birth: BirthState::default(), em: Emitter::new() }),
                View::Sprite(s) | View::Decal(s) => {
                    // eSprite seeds its animator from the global randomizer:
                    // (s >> 8) % ULONG_MAX into sprite+0xd8 (render.dll).
                    let seed = (rng.next_u32() >> 8) % u32::MAX;
                    let phase_ms = match s.sprite.as_ref().and_then(|d| d.bitmap.as_ref()) {
                        Some(b) if b.anim & sprite::anim::ASYNC_START != 0 => (rng.unit() * b.total * 1000.0).round() as u32,
                        _ => 0,
                    };
                    ViewRt::Sprite { seed, phase_ms, ground_z: 0.0, decal: None }
                }
                View::Light(_) => ViewRt::Light { seed: rng.next_u32() >> 8, restart_at: 0, dead: false },
                View::Other(_) => ViewRt::Other,
            });
        }
        // Minimum lifetime (FUN_1006a900): the longest animator timer (base +
        // spread) of the sprite views flagged notify_owner, counted from
        // their delay group. No shipped fx sets the flag on a sprite view.
        let mut min_end = 0.0f32;
        for v in &def.views {
            if let View::Sprite(s) = &v.view {
                if let Some(a) = s.sprite.as_ref().and_then(|d| d.animator.as_ref()).filter(|_| s.notify_owner) {
                    let at = group_at.get(v.group).copied().unwrap_or(0) as f32 * 0.001;
                    min_end = min_end.max(at + a.timer.duration.base + a.timer.duration.spread);
                }
            }
        }
        let n = def.views.len();
        let mut inst = FxInstance {
            bone: Mat::from_rows(emitter),
            rng,
            now: 0,
            group_at,
            started: vec![None; n],
            views,
            min_end: (min_end.max(0.0) * 1000.0).round() as u32,
            finished: false,
            def,
        };
        inst.start_groups();
        inst
    }

    /// End the entity part now, as deleting the fx entity does (an endless
    /// fx whose owner went away): views stop drawing and emitting, live
    /// particles finish their own lives.
    pub fn stop(&mut self) {
        self.finished = true;
    }

    /// Move the emitter (an fx on a moving bone).
    pub fn set_emitter(&mut self, emitter: [[f32; 3]; 4]) {
        self.bone = Mat::from_rows(emitter);
    }

    pub fn def(&self) -> &Arc<FxDef> {
        &self.def
    }

    /// Milliseconds since start.
    pub fn time_ms(&self) -> u32 {
        self.now
    }

    /// The entity part is over (the game would have deleted it): views no
    /// longer draw or emit. Particles may still be alive.
    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn particle_count(&self) -> usize {
        self.views.iter().map(|v| if let ViewRt::Flow(f) = v { f.particles.len() } else { 0 }).sum()
    }

    /// False once the entity part is over and its last particle is gone:
    /// the instance can be dropped.
    pub fn alive(&self) -> bool {
        !self.finished || self.particle_count() > 0
    }

    fn start_groups(&mut self) {
        for (i, v) in self.def.views.iter().enumerate() {
            if self.started[i].is_none() && self.group_at.get(v.group).is_some_and(|&at| self.now >= at) {
                self.started[i] = Some(self.now);
            }
        }
    }

    /// Advance by `dt_ms`: start due delay groups, move the emitters, tick and
    /// emit particles, update sprite views, decals and lights, then run the
    /// delete check. Particles keep ticking after the entity is finished.
    pub fn tick(&mut self, dt_ms: u32, world: &dyn FxWorld) {
        let def = self.def.clone();
        self.now = self.now.wrapping_add(dt_ms);
        let now = self.now;
        let dt = dt_ms as f32 * 0.001;
        if !self.finished {
            self.start_groups();
        }

        // Particle flows: emitter, live particles, then emission.
        let mut total = self.particle_count();
        let mut moves: Vec<(usize, Particle)> = Vec::new();
        for (i, v) in def.views.iter().enumerate() {
            let (View::Flow(f), ViewRt::Flow(rt)) = (&v.view, &mut self.views[i]) else { continue };
            if self.started[i].is_none() {
                continue;
            }
            if !self.finished {
                rt.em.update(&self.bone, f, dt);
            }
            let em = rt.em;
            let before = rt.particles.len();
            for p in rt.particles.iter_mut() {
                let after = sim::tick(f, p, now, dt, &em, world);
                if after.randomize {
                    sim::reseed(p, &mut self.rng);
                }
                if let Some(name) = after.change_flow {
                    p.dead = true;
                    let to = def.views.iter().position(|w| matches!(&w.view, View::Flow(g) if g.name.eq_ignore_ascii_case(name)));
                    if let Some(j) = to {
                        moves.push((j, *p));
                    }
                }
            }
            rt.particles.retain(|p| !p.dead);
            let removed = before - rt.particles.len();
            rt.birth.alive -= removed as i32;
            total -= removed;
            if self.finished || rt.birth.dead {
                continue;
            }
            let free = sim::POOL.saturating_sub(total) as i32;
            let Some(n) = rt.birth.count(&f.birth, now, dt, free) else { continue };
            for k in 0..n {
                let (mut p, after) = sim::spawn(f, now, &em, world, &mut self.rng);
                if after.randomize {
                    sim::reseed(&mut p, &mut self.rng);
                }
                if !p.dead && !f.local_cs {
                    // Position correction (g_pfPosCorrection): spread along
                    // the emitter's path this tick, backdate, tick the rest.
                    let (shift, rest) = sim::correction(&em, k, n);
                    p.pos = add(p.pos, shift);
                    let back = (rest * dt * 1000.0) as u32;
                    p.born = p.born.saturating_sub(back);
                    p.stage_ms = p.stage_ms.saturating_sub(back);
                    sim::tick(f, &mut p, now, rest * dt, &em, world);
                }
                if p.dead {
                    rt.birth.alive -= 1;
                } else {
                    rt.particles.push(p);
                    total += 1;
                }
            }
        }
        for (j, mut p) in moves {
            if let ViewRt::Flow(rt) = &mut self.views[j] {
                p.dead = false;
                p.flags = 0;
                rt.particles.push(p);
            }
        }
        if self.finished {
            return;
        }

        // Sprite views, decals and lights.
        for (i, v) in def.views.iter().enumerate() {
            let Some(start) = self.started[i] else { continue };
            match (&v.view, &mut self.views[i]) {
                (View::Sprite(s), ViewRt::Sprite { ground_z, .. }) => {
                    if s.ground {
                        let x = self.bone.t[0] + s.offset[0];
                        let y = self.bone.t[1] + s.offset[1];
                        *ground_z = world.ground(x, y).max(world.water_altitude());
                    }
                }
                (View::Decal(s), ViewRt::Sprite { seed, decal, .. }) => {
                    *decal = decal_quad(s, &self.bone, now.wrapping_sub(start), *seed, world);
                }
                (View::Light(l), ViewRt::Light { seed, restart_at, dead }) => {
                    if *dead {
                        continue;
                    }
                    if l.pulse_period.base != 0.0 || l.pulse_period.spread != 0.0 {
                        // pulseperiod restarts the animator.
                        if now >= *restart_at {
                            self.started[i] = Some(now);
                            *restart_at = now + (l.pulse_period.sample(&mut self.rng).max(0.0) * 1000.0).round() as u32;
                        }
                    } else if let Some(a) = &l.animator {
                        if a.timer.is_set() && !a.timer.tau(now.wrapping_sub(start), &mut Lcg::new(*seed)).1 {
                            *dead = true;
                        }
                    }
                }
                _ => {}
            }
        }

        // Delete check (notify 9): not endless, past the minimum lifetime,
        // and no live view.
        if !def.endless && now >= self.min_end && self.deletable() {
            self.finished = true;
        }
    }

    /// FUN_1006b340: walk the views in order; a dead light ends the walk as
    /// deletable, sprite views are not looked at, any other view that is
    /// not dead (or not started yet) keeps the entity.
    fn deletable(&self) -> bool {
        for (i, v) in self.def.views.iter().enumerate() {
            match (&v.view, &self.views[i]) {
                (View::Light(_), ViewRt::Light { dead: true, .. }) => return true,
                (View::Sprite(_), _) | (View::Other(_), _) => {}
                (View::Flow(_), ViewRt::Flow(rt)) => {
                    if !rt.birth.dead {
                        return false;
                    }
                }
                (View::Decal(_), ViewRt::Sprite { decal, .. }) => {
                    if self.started[i].is_none() || decal.is_some_and(|d| d.1) {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Append this frame's quads, lights and mesh requests.
    pub fn draw(&self, view: &FxView, out: &mut FxOutput) {
        let now = self.now;
        for (i, v) in self.def.views.iter().enumerate() {
            match (&v.view, &self.views[i]) {
                (View::Flow(f), ViewRt::Flow(rt)) => {
                    for p in &rt.particles {
                        if let Some((si, paint)) = sim::paint(f, p, now, &rt.em) {
                            match f.shapes.get(si as usize) {
                                Some(Shape::Sprite(s)) => pf_sprite(s, p, &paint, &rt.em, view, out),
                                Some(Shape::Skeleton(s)) => pf_mesh(s, p, &paint, &rt.em, view, out),
                                None => {}
                            }
                        }
                    }
                }
                _ if self.finished => {}
                (View::Sprite(s), ViewRt::Sprite { seed, phase_ms, ground_z, .. }) => {
                    if let Some(start) = self.started[i] {
                        self.sprite_view(s, now.wrapping_sub(start), (*seed, *phase_ms, *ground_z), view, out);
                    }
                }
                (View::Decal(s), ViewRt::Sprite { seed, decal: Some((corners, _)), .. }) => {
                    if let (Some(start), Some(sd)) = (self.started[i], &s.sprite) {
                        let color = match &sd.animator {
                            Some(a) => a.evaluate(now.wrapping_sub(start), *seed).color(a.highlight),
                            None => [255; 4],
                        };
                        if let Some(fr) = sd.bitmap.as_ref().and_then(|b| b.frames.first()) {
                            out.quads.push(Quad {
                                corners: *corners,
                                uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]],
                                color,
                                texture: fr.texture.clone(),
                                blend: sd.blend(),
                                alpharef: alpharef(sd.blend()),
                                layer: s.layer.unwrap_or(Layer::GroundDecal),
                                target: Target::Scene,
                                depth: dot(sub(centre(corners), view.eye), view.forward),
                            });
                        }
                    }
                }
                (View::Light(l), ViewRt::Light { seed, dead: false, .. }) => {
                    if let Some(start) = self.started[i] {
                        out.lights.extend(light(l, &self.bone, now.wrapping_sub(start), *seed));
                    }
                }
                _ => {}
            }
        }
    }

    /// eSpriteView: corner = (c x M_anim) x Extra x W_R + W_T, Extra being the
    /// camera rows for billboard and the trace matrix for trace
    /// (eSprite::Draw 0x10012ed0, eSpriteView::GetMatrix 0x10034670).
    fn sprite_view(&self, s: &SpriteView, elapsed: u32, (seed, phase_ms, ground_z): (u32, u32, f32), view: &FxView, out: &mut FxOutput) {
        let Some(sd) = &s.sprite else { return };
        let Some(bm) = &sd.bitmap else { return };
        let st = sd.animator.as_ref().map(|a| a.evaluate(elapsed, seed));
        let color = match (&st, &sd.animator) {
            (Some(st), Some(a)) => st.color(a.highlight),
            _ => [255; 4],
        };
        // auto_visible: drawn only while the sprite animates; here, while its
        // animator timer runs or its frames loop [I].
        let animating = st.is_some_and(|st| st.running && sd.animator.as_ref().is_some_and(|a| a.timer.is_set()))
            || (bm.frames.len() > 1 && bm.anim & (sprite::anim::LOOP | sprite::anim::PINGPONG) != 0);
        if s.auto_visible && !animating {
            return;
        }
        let m = st.and_then(|s| s.matrix()).unwrap_or(Mat::IDENTITY);
        let Some(fr) = bm.frames.get(frame_of(bm, elapsed.wrapping_add(phase_ms))) else { return };
        let local = rect(fr.size, sd.axis(), false);
        let mut w = self.bone;
        w.t[0] += s.offset[0];
        w.t[1] += s.offset[1];
        if s.ground {
            w.t[2] = ground_z;
        }
        w.t[2] += s.offset[2];
        let mut extra = Mat::IDENTITY;
        match s.orientation {
            SpriteOrientation::Normal => {
                let s0 = len(w.r[0]);
                if s.use_direction {
                    let r = Mat::rot_z(w.r[0][1].atan2(w.r[0][0])).r;
                    w.r = if s.use_scale { r.map(|row| mul(row, s0)) } else { r };
                } else if s.use_scale {
                    w.r = Mat::scale([s0; 3]).r;
                }
            }
            SpriteOrientation::Billboard => {
                w.r = Mat::IDENTITY.r;
                extra.r = [view.right, mul(view.up, -1.0), view.forward];
            }
            SpriteOrientation::Trace => {
                w.r = Mat::IDENTITY.r;
                // CalcTraceMatrix(Vec3, float, Matrix34*) (render 0x10021920)
                // on the bone's world row 0 (GetMatrix 0x10034670 case 3).
                extra.r = trace(self.bone.r[0], view);
            }
            SpriteOrientation::NormalXy => {}
            SpriteOrientation::NormalXz => w.r = [w.r[0], w.r[2], w.r[1]],
            SpriteOrientation::NormalYz => w.r = [w.r[2], w.r[1], w.r[0]],
        }
        let corners = local.map(|c| w.point(extra.vector(m.point(c))));
        let blend = sd.blend();
        out.quads.push(Quad {
            corners,
            uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]],
            color,
            texture: fr.texture.clone(),
            blend,
            alpharef: alpharef(blend),
            layer: s.layer(),
            target: Target::Scene,
            depth: dot(sub(w.t, view.eye), view.forward),
        });
    }
}

fn centre(c: &[[f32; 3]; 4]) -> V3 {
    mul(add(add(c[0], c[1]), add(c[2], c[3])), 0.25)
}

fn alpharef(b: Blend) -> u8 {
    match b {
        Blend::Test | Blend::TestEqual => 128,
        _ => 0,
    }
}

/// Sprite rectangle corners in strip order: pixels x0.05 around the hot
/// spot (eRenderInfo::Init, render 0x100151b0).
fn rect(size: [u32; 2], axis: [i32; 2], center: bool) -> [V3; 4] {
    let (w, h) = (size[0] as f32, size[1] as f32);
    let (cx, cy) = if center { ((size[0] / 2) as f32, (size[1] / 2) as f32) } else { (axis[0] as f32, axis[1] as f32) };
    let (x0, x1, y0, y1) = (-cx * 0.05, (w - cx) * 0.05, -cy * 0.05, (h - cy) * 0.05);
    [[x0, y0, 0.0], [x0, y1, 0.0], [x1, y0, 0.0], [x1, y1, 0.0]]
}

/// The sprite's own frame animation: a timer over the bitmap's total
/// duration with the bitmap's animation flags (eSprite::GetFrameIndex,
/// render 0x10011760).
fn frame_of(bm: &Bitmap, elapsed_ms: u32) -> usize {
    if bm.frames.len() < 2 || bm.total <= 0.0 {
        return 0;
    }
    let mut flags = 0;
    if bm.anim & sprite::anim::REVERSE != 0 {
        flags |= Timer::REVERSE;
    }
    if bm.anim & sprite::anim::LOOP != 0 {
        flags |= Timer::LOOP;
    }
    if bm.anim & sprite::anim::PINGPONG != 0 {
        flags |= Timer::PINGPONG;
    }
    let (tau, _) = Timer { duration: Rp::k(bm.total), flags }.tau(elapsed_ms, &mut Lcg::new(0));
    bm.frame_by_tau(tau)
}

/// CalcTraceMatrix (render 0x10021740): x along the velocity, y across the
/// view, no stretch.
/// One colour byte scaled by the particle opacity byte (pf 0x10005b90 for
/// ADD/MOD2X, the alpha byte of pf 0x1000d290 otherwise).
pub(crate) fn opacity_scale(b: u8, opacity: u8) -> u8 {
    let k = opacity as f32 * 0.003_921_569;
    (b as f32 * k).round_ties_even().min(255.0) as u8
}

fn trace(vel: V3, view: &FxView) -> [V3; 3] {
    let x = normalize(vel).unwrap_or(view.right);
    let y = normalize(cross(x, view.forward)).unwrap_or(mul(view.up, -1.0));
    [x, y, cross(x, y)]
}

/// A pf sprite particle (batch callback pf 0x1000d290; orientation rows from
/// FUN_10005d40 / FUN_10005ad0).
fn pf_sprite(s: &SpriteShape, p: &Particle, paint: &sim::Paint, em: &Emitter, view: &FxView, out: &mut FxOutput) {
    let Some(bm) = &s.bitmap else { return };
    let f = if paint.has(flow::FRAME) { paint.v[flow::FRAME] } else { 0.0 };
    let Some(fr) = bm.frames.get(bm.frame_for_channel(f)) else { return };
    let local = rect(fr.size, s.axis(), s.center_axis);
    // Half-texel inset (sprite load flag 0x20).
    let (iu, iv) = (0.5 / fr.size[0].max(1) as f32, 0.5 / fr.size[1].max(1) as f32);
    let uv = [[iu, iv], [iu, 1.0 - iv], [1.0 - iu, iv], [1.0 - iu, 1.0 - iv]];
    let m = paint.matrix();
    let r = &em.cur.r;
    let rows = match s.orientation {
        PfOrientation::Billboard => Some([view.right, mul(view.up, -1.0), view.forward]),
        PfOrientation::Trace => Some(trace(p.vel, view)),
        PfOrientation::AxisX => Some(*r),
        PfOrientation::AxisY => Some([r[0], r[2], r[1]]),
        PfOrientation::AxisZ => Some([r[2], r[1], r[0]]),
        PfOrientation::Horizontal => None,
    };
    let corners = local.map(|c| {
        let c = m.map(|m| m.point(c)).unwrap_or(c);
        match rows {
            Some(rows) => Mat { r: rows, t: p.pos }.point(c),
            None => add(c, [p.pos[0], p.pos[1], p.pos[2] + 0.05]),
        }
    });
    let blend = s.blend();
    let mut color = paint.color();
    if p.opacity != 255 {
        // pf 0x1000d290 / 0x10005b90: round(byte * (opacity * 0.003921569)),
        // x87 round-to-nearest-even, capped at 255.
        let k = |b: u8| opacity_scale(b, p.opacity);
        if matches!(blend, Blend::Add | Blend::Mod2x) {
            color = color.map(k);
        } else {
            color[3] = k(color[3]);
        }
    }
    let depth = dot(sub(p.pos, view.eye), view.forward);
    for &target in &s.targets {
        out.quads.push(Quad {
            corners,
            uv,
            color,
            texture: fr.texture.clone(),
            blend,
            alpharef: alpharef(blend),
            layer: s.layer(),
            target,
            depth,
        });
    }
}

/// A shape.skeleton particle (Paint 0x1000e1d0): matrix = M x O.
fn pf_mesh(s: &SkeletonShape, p: &Particle, paint: &sim::Paint, em: &Emitter, view: &FxView, out: &mut FxOutput) {
    let mut m = paint.matrix().unwrap_or(Mat::IDENTITY);
    let r = &em.cur.r;
    let rows = match s.orientation {
        SkelOrientation::World => Mat::IDENTITY.r,
        SkelOrientation::Origin => [r[2], r[1], r[0]],
        SkelOrientation::Billboard => {
            m = Mat::rot_x(std::f32::consts::PI).then(&m);
            [view.right, view.up, view.forward]
        }
        // Paint 0x1000e1d0 handles only origin (1) and billboard (2); world
        // (0) and speed (3) both keep the identity rows.
        SkelOrientation::Speed => Mat::IDENTITY.r,
    };
    let world = m.then(&Mat { r: rows, t: p.pos });
    let color = paint.color();
    out.meshes.push(MeshRequest {
        entity: s.entity.clone(),
        animation: s.animation.clone(),
        frame: if paint.has(flow::FRAME) { paint.v[flow::FRAME] } else { 0.0 },
        matrix: world.rows(),
        color,
        layer: s.layer.unwrap_or(if color[3] != 255 { Layer::Alpha } else { Layer::Entity }),
    });
}

/// A decal as a flat quad under its owner: yaw-only rotation and |row 0|
/// scale (eDecalView Cast 0x1002d1d0), each corner dropped onto the ground.
/// The original projects the sprite onto the terrain polygons instead.
fn decal_quad(s: &SpriteView, bone: &Mat, elapsed: u32, seed: u32, world: &dyn FxWorld) -> Option<([[f32; 3]; 4], bool)> {
    let sd = s.sprite.as_ref()?;
    let fr = sd.bitmap.as_ref()?.frames.first()?;
    let st = sd.animator.as_ref().map(|a| a.evaluate(elapsed, seed));
    let running = match (&st, &sd.animator) {
        (Some(st), Some(a)) => a.timer.is_set() && st.running,
        _ => false,
    };
    let m = st.and_then(|s| s.matrix()).unwrap_or(Mat::IDENTITY);
    let r0 = bone.r[0];
    let mut w = Mat::IDENTITY;
    if s.use_direction {
        w = Mat::rot_z(r0[1].atan2(r0[0]));
    }
    if s.use_scale {
        w = w.then(&Mat::scale([len(r0); 3]));
    }
    w.t = add(bone.t, s.offset);
    let corners = rect(fr.size, sd.axis(), false).map(|c| {
        let p = w.point(m.point(c));
        let h = world.ground(p[0], p[1]).max(world.water_altitude());
        [p[0], p[1], if h.is_finite() { h + 0.02 } else { p[2] }]
    });
    Some((corners, running))
}

/// Light view update (scene FUN_100326a0). None while its timer is over.
fn light(l: &LightDef, bone: &Mat, elapsed: u32, seed: u32) -> Option<FxLight> {
    let mut g = Lcg::new(seed);
    let (mut rgb, mut vis, mut scale) = ([255.0f32; 3], 255.0f32, 1.0f32);
    if let Some(a) = &l.animator {
        let mut tau = 1.0;
        if a.timer.is_set() {
            let (t, running) = a.timer.tau(elapsed, &mut g);
            if !running {
                return None;
            }
            tau = t;
        }
        let h = a.highlight;
        rgb = [(h >> 16) & 0xff, (h >> 8) & 0xff, h & 0xff].map(|b| b as f32);
        for (i, f) in a.channels.iter().enumerate() {
            let Some(f) = f else { continue };
            let v = f.eval(tau, &mut g);
            match i {
                1..=3 => rgb[i - 1] = v,
                sprite::CH_VISIBILITY => vis = v,
                sprite::CH_SCALE => scale = v,
                _ => {}
            }
        }
    }
    let k = vis * (1.0 / 512.0);
    let color = rgb.map(|c| (((c.round() as i64 & 0xff) as f32 * k).round() as i64 & 0xff) as f32 / 255.0);
    Some(FxLight {
        position: add(bone.t, l.offset),
        direction: bone.r[0],
        color,
        intensity: l.intensity,
        radius: l.radius * scale,
        radius0: l.radius0 * scale,
        spot: l.spot,
        angle: l.angle,
        angle0: l.angle0,
        effect_on_ground: l.effect_on_ground,
        priority: l.priority,
    })
}

#[cfg(test)]
mod tests;
