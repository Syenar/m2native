//! The map's `{fx}` entities run by m2-fx and drawn as per-frame geometry.
//!
//! Each placement starts one [`m2_fx::FxInstance`] at the entity's matrix.
//! A frame ticks them and turns their sprite quads into [`Dynamic`] draws:
//! the sprite's texture with CLAMP, its blend mode and alpha reference,
//! vertex colour, boundary haze and the fog of war, unlit, no culling, in
//! the quad's layer (docs/render/effects.md). Quads aimed at the glow and
//! refraction post-process targets, skeleton shapes and lights are not
//! drawn yet.

use crate::gpu::{Dynamic, Renderer};
use crate::material::Blend;
use crate::scene::{flags, Cull, Draw, DrawMaterial, FxPlacement, Layer};
use crate::texture::decode_dds;
use crate::vertex::Vertex;
use glam::Vec3;
use m2_fx::{FxInstance, FxLibrary, FxOutput, FxView, FxWorld, Quad, Target};
use m2_vfs::Vfs;
use std::collections::HashMap;

/// The ground the effects see: the heightmap and the water level.
pub struct SceneWorld<'a> {
    pub heightmap: Option<&'a m2_terrain::Heightmap>,
    pub water: f32,
    pub wind: [f32; 3],
}

impl FxWorld for SceneWorld<'_> {
    fn ground(&self, x: f32, y: f32) -> f32 {
        self.heightmap.map_or(0.0, |h| h.ground(x, y))
    }
    fn water_altitude(&self) -> f32 {
        self.water
    }
    fn wind(&self) -> [f32; 3] {
        self.wind
    }
}

/// A handle on an effect started with [`Effects::spawn`].
pub type FxKey = u64;

/// Every running effect of a scene: the map's placed `{fx}` entities and
/// the ones the game starts while it runs (hits, missiles, fires, level
/// ups), which carry a key to move or stop them.
pub struct Effects {
    instances: Vec<FxInstance>,
    /// Key of each instance (0: a map placement).
    keys: Vec<FxKey>,
    next_key: FxKey,
    lib: FxLibrary,
    /// Def path of an fx entity name, found once.
    paths: HashMap<String, Option<String>>,
    textures: HashMap<String, Option<usize>>,
    out: FxOutput,
    /// Defs that failed to load, with the error.
    pub failed: Vec<(String, String)>,
}

impl Effects {
    /// Start one instance per placement. Seeds follow the placement order.
    pub fn new(vfs: &Vfs, placements: &[FxPlacement]) -> Effects {
        let mut lib = FxLibrary::new();
        let mut instances = Vec::with_capacity(placements.len());
        let mut failed = Vec::new();
        for (k, p) in placements.iter().enumerate() {
            match lib.get(vfs, &p.def_path) {
                Ok(def) => {
                    let m = &p.matrix;
                    let seed = (k as u32).wrapping_mul(0x7ff8_a3ed).wrapping_add(0x2aa0_1d31);
                    instances.push(FxInstance::new(def, [m.rows[0], m.rows[1], m.rows[2], m.pos], seed));
                }
                Err(e) => failed.push((p.def_path.clone(), format!("{e:#}"))),
            }
        }
        let keys = vec![0; instances.len()];
        Effects { instances, keys, next_key: 1, lib, paths: HashMap::new(), textures: HashMap::new(), out: FxOutput::default(), failed }
    }

    /// Start the fx entity `name` (an `entity/**/<name>.def` whose root is
    /// `{fx}`) at an emitter matrix (rows x, y, z, translation). None when
    /// there is no such fx or it fails to load (reported once).
    pub fn spawn(&mut self, vfs: &Vfs, name: &str, emitter: [[f32; 3]; 4], seed: u32) -> Option<FxKey> {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        let path = self.paths.entry(key.clone()).or_insert_with(|| FxLibrary::find(vfs, &key)).clone()?;
        match self.lib.get(vfs, &path) {
            Ok(def) => {
                let k = self.next_key;
                self.next_key += 1;
                self.instances.push(FxInstance::new(def, emitter, seed));
                self.keys.push(k);
                Some(k)
            }
            Err(e) => {
                self.failed.push((path, format!("{e:#}")));
                self.paths.insert(key, None);
                None
            }
        }
    }

    /// Move a spawned effect's emitter.
    pub fn set_emitter(&mut self, key: FxKey, emitter: [[f32; 3]; 4]) {
        if let Some(i) = self.keys.iter().position(|&k| k == key) {
            self.instances[i].set_emitter(emitter);
        }
    }

    /// End a spawned effect (its entity is deleted; particles in the air
    /// finish their lives).
    pub fn stop(&mut self, key: FxKey) {
        if let Some(i) = self.keys.iter().position(|&k| k == key) {
            self.instances[i].stop();
        }
    }

    /// Whether a spawned effect still runs (its entity part is not over).
    pub fn running(&self, key: FxKey) -> bool {
        self.keys.iter().position(|&k| k == key).is_some_and(|i| !self.instances[i].finished())
    }

    pub fn len(&self) -> usize {
        self.instances.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    pub fn particle_count(&self) -> usize {
        self.instances.iter().map(FxInstance::particle_count).sum()
    }

    /// Advance every instance by `dt_ms`; finished ones whose particles are
    /// gone are dropped.
    pub fn tick(&mut self, dt_ms: u32, world: &dyn FxWorld) {
        for i in &mut self.instances {
            i.tick(dt_ms, world);
        }
        let mut k = 0;
        self.keys.retain(|_| {
            let keep = self.instances[k].alive();
            k += 1;
            keep
        });
        self.instances.retain(FxInstance::alive);
    }

    /// Run `ms` milliseconds in steps of at most `step` ms (a shot at a
    /// given time).
    pub fn advance(&mut self, ms: u32, step: u32, world: &dyn FxWorld) {
        let mut left = ms;
        while left > 0 {
            let dt = left.min(step.max(1));
            self.tick(dt, world);
            left -= dt;
        }
    }

    /// This frame's sprite geometry seen from `eye` looking at `target`,
    /// with textures uploaded to `r` on first use.
    pub fn build(&mut self, vfs: &Vfs, r: &mut Renderer, eye: Vec3, target: Vec3) -> Dynamic {
        // Kept between frames for its allocations.
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        let view = FxView::look_at(eye.into(), target.into());
        for i in &self.instances {
            i.draw(&view, &mut out);
        }
        let mut quads: Vec<(Layer, &Quad)> =
            out.quads.iter().filter(|q| q.target == Target::Scene).filter_map(|q| layer(q).map(|l| (l, q))).collect();
        // Layers in order; sorted layers back to front by camera depth,
        // the others grouped by texture.
        quads.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| if a.0.sorted() { b.1.depth.total_cmp(&a.1.depth) } else { a.1.texture.cmp(&b.1.texture) })
        });
        let mut dynamic = Dynamic::default();
        let mut run: Option<(Layer, DrawMaterial, u32, Vec3, u32)> = None;
        let flush = |dynamic: &mut Dynamic, run: &mut Option<(Layer, DrawMaterial, u32, Vec3, u32)>| {
            if let Some((layer, material, first, sum, n)) = run.take() {
                let count = dynamic.indices.len() as u32 - first;
                let center = (sum / (n.max(1) as f32)).into();
                dynamic.draws.push(Draw { first_index: first, index_count: count, layer, cull: Cull::None, material, center });
            }
        };
        for (layer, q) in quads {
            let Some(t) = self.texture(vfs, r, &q.texture) else { continue };
            let mut m = DrawMaterial::simple(Some(t));
            m.set_blend(blend(q.blend), q.alpharef);
            m.flags |= flags::VCOLOR | flags::BOUNDARY | flags::FOGMAP;
            m.clamp = true;
            let same = run.as_ref().is_some_and(|(l, rm, ..)| *l == layer && *rm == m);
            if !same {
                flush(&mut dynamic, &mut run);
                run = Some((layer, m, dynamic.indices.len() as u32, Vec3::ZERO, 0));
            }
            let base = dynamic.vertices.len() as u32;
            let color = q.color.map(|c| c as f32 / 255.0);
            let mut c = Vec3::ZERO;
            for k in 0..4 {
                c += Vec3::from(q.corners[k]);
                dynamic.vertices.push(Vertex {
                    pos: q.corners[k],
                    normal: [0.0, 0.0, 1.0],
                    uv: q.uv[k],
                    uv1: q.uv[k],
                    color,
                    tangent: [1.0, 0.0, 0.0, 1.0],
                });
            }
            // Strip order (x0,y0) (x0,y1) (x1,y0) (x1,y1).
            dynamic.indices.extend([0, 1, 2, 2, 1, 3].map(|i| base + i));
            if let Some(r) = run.as_mut() {
                r.3 += c * 0.25;
                r.4 += 1;
            }
        }
        flush(&mut dynamic, &mut run);
        self.out = out;
        dynamic
    }

    fn texture(&mut self, vfs: &Vfs, r: &mut Renderer, path: &str) -> Option<usize> {
        if let Some(t) = self.textures.get(path) {
            return *t;
        }
        let t = vfs.read(path).ok().and_then(|d| decode_dds(path, &d).ok()).map(|t| r.add_texture(&t));
        self.textures.insert(path.to_owned(), t);
        t
    }
}

fn blend(b: m2_fx::Blend) -> Blend {
    match b {
        m2_fx::Blend::None => Blend::None,
        m2_fx::Blend::TestEqual => Blend::TestEqual,
        m2_fx::Blend::Test => Blend::Test,
        m2_fx::Blend::Blend => Blend::Blend,
        m2_fx::Blend::Add => Blend::Add,
        m2_fx::Blend::Sub => Blend::Sub,
        m2_fx::Blend::Mod2x => Blend::Mod2x,
    }
}

/// The scene layer of a quad; `debug` is not drawn.
fn layer(q: &Quad) -> Option<Layer> {
    use m2_fx::Layer as L;
    Some(match q.layer {
        L::Background => Layer::Background,
        L::Entity => Layer::EntityOpaque,
        L::EntityBiased => Layer::EntityOpaqueBiased,
        L::Ground => Layer::Ground,
        L::EntityAlphaTest => Layer::EntityAlphaTest,
        L::GroundStatic => Layer::GroundStatic,
        L::GroundDynamic => Layer::GroundDynamic,
        L::GroundDecal => Layer::GroundDecal,
        L::Alpha | L::Halo => Layer::Alpha,
        L::AlphaZWrite => Layer::AlphaZWrite,
        L::Debug => return None,
    })
}
