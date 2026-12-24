//! The map's `{fx}` entities run by m2-fx and drawn as per-frame geometry.
//!
//! Each placement starts one [`m2_fx::FxInstance`] at the entity's matrix.
//! A frame ticks them and turns their sprite quads into [`Dynamic`] draws:
//! the sprite's texture with CLAMP, its blend mode and alpha reference,
//! vertex colour, boundary haze and the fog of war, unlit, no culling, in
//! the quad's layer (docs/render/effects.md). Glow-target quads go to the
//! glow pass only, skeleton shapes draw their fx mesh, lights become the
//! renderer's local lights; refraction-target quads draw into the refraction layer (gpu.rs, `post::Refraction`).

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
    /// The models of `shape.skeleton` particles by entity name, with their
    /// textures uploaded (scene texture index → renderer index).
    meshes: HashMap<String, Option<(crate::scene::Scene, Vec<usize>)>>,
    /// Clips of animated fx meshes by (entity, animation), bound to the
    /// mesh's skin.
    clips: HashMap<(String, String), Option<crate::scene::SkinClip>>,
    /// The folder of each loaded fx mesh (its clips live there).
    mesh_dirs: HashMap<String, String>,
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
        Effects { instances, keys, next_key: 1, lib, paths: HashMap::new(), textures: HashMap::new(), out: FxOutput::default(), meshes: HashMap::new(), clips: HashMap::new(), mesh_dirs: HashMap::new(), failed }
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
            out.quads.iter().filter_map(|q| layer(q).map(|l| (l, q))).collect();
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
            // A flow's `{target glow}`: into the glow pass only [I: the
            // glow target's sprite list is not traced].
            if q.target == Target::Glow {
                m.glow = true;
                m.glow_only = true;
            }
            // `{target refraction}`: the same sprite in the refraction
            // layer (pf 0x1000cc90 keeps it at +0x70 with the operation
            // "refraction"), drawn there only (gpu.rs).
            if q.target == Target::Refraction {
                m.refraction_only = true;
            }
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
        if std::env::var_os("M2_DEBUG_FXMESH").is_some() && !out.meshes.is_empty() {
            eprintln!("fx meshes: {:?}", out.meshes.iter().map(|m| (&m.entity, m.color, m.matrix[3])).collect::<Vec<_>>());
        }
        for m in &out.meshes {
            self.mesh(vfs, r, m, &mut dynamic);
        }
        r.local_lights = local_lights(&out.lights, target);
        if std::env::var_os("M2_DEBUG_FXMESH").is_some() && !r.local_lights.is_empty() {
            eprintln!("local lights: {:?}", r.local_lights);
        }
        self.out = out;
        dynamic
    }

    /// This frame's fx lights.
    pub fn lights(&self) -> &[m2_fx::FxLight] {
        &self.out.lights
    }

    /// A `shape.skeleton` particle's model (an `entity/fx/fx_meshes` def)
    /// at the particle's matrix (Paint 0x1000e1d0), in its bind pose [I:
    /// the particle's `animation` and `frame` are not played]; the
    /// particle colour's alpha fades it like an entity opacity.
    fn mesh(&mut self, vfs: &Vfs, r: &mut Renderer, q: &m2_fx::MeshRequest, d: &mut Dynamic) {
        let key = q.entity.trim().to_ascii_lowercase();
        if !self.meshes.contains_key(&key) {
            let path = self.paths.entry(key.clone()).or_insert_with(|| FxLibrary::find(vfs, &key)).clone();
            let opts = crate::scene::LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
            let dir = path.and_then(|p| p.rsplit_once('/').map(|x| x.0.to_owned()));
            if let Some(d) = &dir {
                self.mesh_dirs.insert(key.clone(), d.clone());
            }
            let loaded = dir.and_then(|dir| crate::scene::load(vfs, &dir, None, &opts).ok()).filter(|s| !s.indices.is_empty()).map(|s| {
                let tex = s.textures.iter().enumerate().map(|(i, t)| if i == 0 { 0 } else { r.add_texture(t) }).collect();
                (s, tex)
            });
            if std::env::var_os("M2_DEBUG_FXMESH").is_some() {
                eprintln!("fx mesh {key}: {:?}", loaded.as_ref().map(|l| (l.0.draws.len(), l.0.indices.len(), l.0.min, l.0.max, l.0.draws.iter().map(|d| (d.layer, d.material.blend, d.material.flags, d.material.textures, d.material.uv_anim.is_some())).collect::<Vec<_>>(), l.0.vertices.first().map(|v| v.color))));
            }
            self.meshes.insert(key.clone(), loaded);
        }
        // An animated shape (`{animation "fx"}`): the clip posed at the
        // particle's frame channel, a fraction of the clip (pf Paint
        // 0x1000e1d0: ANM_SET_FRAME at the animator's length times the
        // channel), else its first frame.
        if let Some(anim) = q.animation.as_deref().filter(|a| !a.is_empty()) {
            let ck = (key.clone(), anim.to_ascii_lowercase());
            if !self.clips.contains_key(&ck) {
                let clip = match (self.meshes.get(&key).and_then(Option::as_ref).and_then(|m| m.0.skin.as_ref()), self.mesh_dirs.get(&key)) {
                    (Some(skin), Some(dir)) => skin.load_clip(vfs, dir, &ck.1).ok(),
                    _ => None,
                };
                if std::env::var_os("M2_DEBUG_FXMESH").is_some() {
                    eprintln!("fx mesh {key} clip {}: {:?} frames", ck.1, clip.as_ref().map(|c| c.frame_count()));
                }
                self.clips.insert(ck.clone(), clip);
            }
        }
        let Some((s, tex)) = self.meshes.get(&key).and_then(Option::as_ref) else { return };
        let posed: Option<Vec<Vertex>> = q.animation.as_deref().and_then(|a| self.clips.get(&(key.clone(), a.to_ascii_lowercase()))).and_then(Option::as_ref).zip(s.skin.as_ref()).map(|(clip, skin)| {
            let mut v = s.vertices.clone();
            let n = clip.frame_count().max(1) as f32;
            skin.pose_clip(Some(clip), (q.frame.clamp(0.0, 1.0) * (n - 1.0)).max(0.0), &mut v);
            v
        });
        let verts = posed.as_deref().unwrap_or(&s.vertices);
        let m = q.matrix;
        let xf = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| p[0] * m[0][k] + p[1] * m[1][k] + p[2] * m[2][k] + m[3][k]) };
        let xd = |p: [f32; 3]| -> Vec3 { Vec3::from(std::array::from_fn::<f32, 3, _>(|k| p[0] * m[0][k] + p[1] * m[1][k] + p[2] * m[2][k])).normalize_or_zero() };
        let base = d.vertices.len() as u32;
        let first = d.indices.len() as u32;
        for v in verts {
            let mut o = *v;
            o.pos = xf(v.pos);
            o.normal = xd(v.normal).into();
            let t = xd([v.tangent[0], v.tangent[1], v.tangent[2]]);
            o.tangent = [t.x, t.y, t.z, v.tangent[3]];
            d.vertices.push(o);
        }
        d.indices.extend(s.indices.iter().map(|i| i + base));
        let alpha = q.color[3] as f32 / 255.0;
        for dr in &s.draws {
            let mut nd = dr.clone();
            nd.first_index += first;
            let map = |t: Option<usize>| t.map(|i| tex.get(i).copied().unwrap_or(0));
            for t in nd.material.textures.iter_mut() {
                *t = map(*t);
            }
            nd.material.cube = map(nd.material.cube);
            nd.material.volume = map(nd.material.volume);
            nd.material.flags &= !flags::CAST;
            // The particle's colour into the skeleton's +0x98 (pf Paint
            // 0x1000e1d0, the field 0x65c7f0 sets to a nation colour), drawn as
            // TFACTOR: hero_levelup's star is 0xfffed000, yellow
            // in the real game [R].
            let rgb = q.color.map(|b| b as f32 / 255.0);
            nd.material.tfactor = [nd.material.tfactor[0] * rgb[0], nd.material.tfactor[1] * rgb[1], nd.material.tfactor[2] * rgb[2], nd.material.tfactor[3]];
            // Like the fx sprites: boundary haze and the fog of war (pp01's
            // volcano rocks stayed red under unexplored black fog, where the
            // real game shows nothing [R]).
            nd.material.flags |= flags::TFACTOR | flags::BOUNDARY | flags::FOGMAP;
            if alpha < 1.0 {
                nd.material.opacity *= alpha;
                if nd.layer < Layer::Alpha {
                    nd.layer = Layer::AlphaZWrite;
                }
                if matches!(nd.material.blend, Blend::None | Blend::Test | Blend::TestEqual) {
                    nd.material.set_blend(Blend::Blend, 0);
                }
            }
            nd.center = xf(dr.center);
            d.draws.push(nd);
        }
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

/// The fx lights for the shader, nearest the camera target first. The
/// original picks the most effective lights per drawn object box
/// (xLight::MostEffective 0x10040980) and draws one additive pass per group
/// [I: one list for the whole frame here].
pub fn local_lights(lights: &[m2_fx::FxLight], target: Vec3) -> Vec<crate::gpu::LocalLight> {
    let mut v: Vec<(f32, crate::gpu::LocalLight)> = lights
        .iter()
        .filter(|l| l.radius > 0.0 && l.intensity > 0.0 && l.color.iter().any(|&c| c > 0.0))
        .map(|l| {
            let d = (Vec3::from(l.position) - target).length() - l.radius;
            let ll = crate::gpu::LocalLight {
                color: l.color,
                intensity: l.intensity,
                position: l.position,
                radius: l.radius,
                radius0: l.radius0,
                spot: l.spot.then_some((l.direction, l.angle0, l.angle)),
            };
            (d, ll)
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().map(|x| x.1).collect()
}
