//! Turn game resources into world-space geometry, textures and draws.
//!
//! A map (a folder with `.heightmap`) becomes the land mesh, every placed
//! entity's model views, water, decals, grass and the sky; a model folder
//! becomes one posed (optionally animated) model.

use crate::buildings::{add_missing_places, add_rebuild_copies, hidden_pieces, BuildingDef, Lookup, PieceDef, PieceView};
use crate::decal::{DecalDef, LandTriangles};
use crate::env::Environment;
use crate::fog::{entity_fog, EntityFog, FogFlags, FogOfWar};
use crate::material::{rgba, texture_path, Blend, Class, Library, Material};
use crate::texture::{decode_dds, TexKind, TextureData};
use crate::vertex::Vertex;
use anyhow::{bail, Context, Result};
use glam::Vec3;
use m2_mesh::{Mesh, VertexLayout};
use m2_sdl::Value;
use m2_vfs::Vfs;
use m2_world::{Entity, Instances, Matrix34, Skeleton};
use std::collections::{HashMap, HashSet};

/// Per-draw shader flags; the same bits as `shader.wgsl`.
pub mod flags {
    pub const LIT: u32 = 1;
    pub const VCOLOR: u32 = 2;
    pub const TFACTOR: u32 = 4;
    pub const TWO_TEX: u32 = 8;
    pub const TEXMUL: u32 = 16;
    pub const MOD2X: u32 = 32;
    pub const HAZE: u32 = 64;
    pub const BOUNDARY: u32 = 128;
    pub const FOGMAP: u32 = 256;
    pub const UV_POS: u32 = 512;
    pub const WIND: u32 = 1024;
    pub const MASK: u32 = 2048;
    pub const BUMP: u32 = 4096;
    pub const SPEC: u32 = 8192;
    pub const REAL_REFL: u32 = 16384;
    pub const TEST: u32 = 32768;
    pub const TEST_EQUAL: u32 = 65536;
    pub const HAZE_BLACK: u32 = 131072;
    pub const UV1: u32 = 262144;
    pub const TEXMORPH: u32 = 1048576;
    pub const SPRITE: u32 = 2097152;
    /// Drawn into the sun shadow map (the view's caster flag 0x10 on a
    /// layer with OPF_SHADOW; AddPrimitive render.dll 0x100461f0).
    pub const CAST: u32 = 4194304;
    /// Receives the sun shadow (the view's receiver flag 0x20; with the
    /// depth map types every such primitive receives, Receiver 0x10045db0).
    pub const RECEIVE: u32 = 8388608;
    /// Views cast and receive unless their entity turns it off.
    pub const SHADOW: u32 = CAST | RECEIVE;
}

/// Render layers in draw order, with the settings of their descriptions
/// (render.dll eLayerDescription: Z mode, sort, bias, OPF flags; frame order
/// from app.dll xApp::eApplication::SetupRC 0x10014b70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    Background,
    EntityOpaque,
    EntityOpaqueBiased,
    Ground,
    EntityAlphaTest,
    GroundStatic,
    GroundDecal,
    GroundDynamic,
    /// `groundshadow` (L_SHADOW, render.dll 0x100a5b6c; description
    /// 0x100470f0): Z test, bias 1, not lit or fogged.
    Shadow,
    Water,
    Alpha,
    AlphaZWrite,
}

impl Layer {
    pub const ALL: [Layer; 12] = [
        Layer::Background,
        Layer::EntityOpaque,
        Layer::EntityOpaqueBiased,
        Layer::Ground,
        Layer::EntityAlphaTest,
        Layer::GroundStatic,
        Layer::GroundDecal,
        Layer::GroundDynamic,
        Layer::Shadow,
        Layer::Water,
        Layer::Alpha,
        Layer::AlphaZWrite,
    ];

    /// Z usage (SetupZUsage render.dll 0x10051da0): 0 off, 1 LESSEQUAL test
    /// without writes, 2 test and write.
    pub fn z_mode(self) -> u8 {
        match self {
            Layer::Background => 0,
            Layer::GroundStatic | Layer::GroundDecal | Layer::GroundDynamic | Layer::Shadow | Layer::Water | Layer::Alpha => 1,
            _ => 2,
        }
    }

    /// Depth bias in 1/65535 NDC units (r_scaleBias 1).
    pub fn bias(self) -> f32 {
        match self {
            Layer::EntityOpaqueBiased => 0.2,
            Layer::GroundStatic | Layer::GroundDecal | Layer::GroundDynamic | Layer::Shadow | Layer::Alpha => 1.0,
            _ => 0.0,
        }
    }

    /// OPF_LIGHTING.
    pub fn lighting(self) -> bool {
        !matches!(self, Layer::Background | Layer::Shadow)
    }

    /// OPF_WATER_REFLECTION: copied into the water reflection by
    /// xWater::AddPrimitive (render.dll 0x10047980). Only the opaque entity
    /// layers carry it; ground, alpha-tested, blended and sky draws are not
    /// reflected.
    pub fn reflected(self) -> bool {
        matches!(self, Layer::EntityOpaque | Layer::EntityOpaqueBiased)
    }

    /// OPF_SHADOW: primitives of the layer may cast into the shadow map
    /// (entity_opaque, entity_opaque_biased, ground, entity_alphatest,
    /// alpha, alphazwrite, water; docs/render/shadows.md).
    pub fn shadow_caster(self) -> bool {
        matches!(
            self,
            Layer::EntityOpaque | Layer::EntityOpaqueBiased | Layer::Ground | Layer::EntityAlphaTest | Layer::Water | Layer::Alpha | Layer::AlphaZWrite
        )
    }

    /// Drawn back to front.
    pub fn sorted(self) -> bool {
        self == Layer::Alpha
    }

    /// A view's `{Layer NAME}`.
    pub fn parse(name: &str) -> Option<ViewLayer> {
        Some(match name.to_ascii_lowercase().as_str() {
            "background" => ViewLayer::Fixed(Layer::Background),
            "entity_opaque" => ViewLayer::Fixed(Layer::EntityOpaque),
            "entity_opaque_biased" => ViewLayer::Fixed(Layer::EntityOpaqueBiased),
            "ground" => ViewLayer::Fixed(Layer::Ground),
            "entity" | "entity_alphatest" => ViewLayer::Entity,
            "groundstatic" => ViewLayer::Fixed(Layer::GroundStatic),
            "grounddecal" => ViewLayer::Fixed(Layer::GroundDecal),
            "grounddynamic" => ViewLayer::Fixed(Layer::GroundDynamic),
            "groundshadow" | "shadow" => ViewLayer::Fixed(Layer::Shadow),
            "water" => ViewLayer::Fixed(Layer::Water),
            "alpha" | "halo" | "glow" | "refraction" => ViewLayer::Fixed(Layer::Alpha),
            "alphazwrite" => ViewLayer::AlphaZWrite,
            _ => return None,
        })
    }
}

/// A layer as a view names it, before the blend mode is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewLayer {
    Fixed(Layer),
    Entity,
    AlphaZWrite,
}

/// The layer a model primitive lands in (ePolyMesh::Render render.dll
/// 0x10027cf0, ePrimitive::Insert): the view's layer if it names one, else
/// alpha for blended modes and the entity layer otherwise, which is the
/// opaque layer for mode NONE.
pub fn layer_for(view: Option<ViewLayer>, blend: Blend) -> Layer {
    match view {
        Some(ViewLayer::Fixed(l)) => l,
        Some(ViewLayer::AlphaZWrite) if blend.is_blended() => Layer::Alpha,
        Some(ViewLayer::AlphaZWrite) => Layer::AlphaZWrite,
        _ if blend.is_blended() => Layer::Alpha,
        _ if blend == Blend::None => Layer::EntityOpaque,
        _ => Layer::EntityAlphaTest,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cull {
    None,
    /// D3DCULL_CCW: faces that are counter-clockwise on screen are dropped.
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Simple = 0,
    TwoTex = 1,
    EnvMap = 2,
    Bump = 3,
    Water = 4,
}

/// What a draw's shader and states need, resolved from its material.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawMaterial {
    pub kind: Kind,
    pub blend: Blend,
    pub alpharef: u8,
    pub flags: u32,
    /// 2D texture slots t0..t2 (scene texture indices; None = white).
    pub textures: [Option<usize>; 3],
    /// Own environment cube; None = the global environment (the sky cube).
    pub cube: Option<usize>,
    /// Water bump volume.
    pub volume: Option<usize>,
    /// CLAMP instead of WRAP for the base texture (sprite and decal geometry,
    /// eMaterial::Tile render.dll 0x1001a150).
    pub clamp: bool,
    pub luminosity: [f32; 4],
    pub tfactor: [f32; 4],
    pub color: [f32; 4],
    pub params: [f32; 4],
    pub uv: [[f32; 4]; 2],
    /// Water animation period in seconds (0: none).
    pub period: f32,
    /// luminosity_glow: also drawn into the glow pass.
    pub glow: bool,
    /// Drawn into the glow pass only (fx sprites with `target glow`).
    pub glow_only: bool,
    /// Drawn into the refraction layer only (fx sprites with `target
    /// refraction`): their colour is a normal map that bends the frame
    /// (gpu.rs, `post::Refraction`).
    pub refraction_only: bool,
    /// The entity's opacity (xEntity::xOpacity, eScene::Paint scene.dll
    /// 0x1009faf0): scales the output alpha; 1 for everything else.
    pub opacity: f32,
    /// A UV animation of the entity's def (`{animation {uv ..}}`).
    pub uv_anim: Option<UvAnim>,
}

/// The `.def` view overrides of the material (render.dll 0x1001b060):
/// `materials/luminosity/color C` and `materials/luminosity/glow`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LumOverride {
    pub color: Option<u32>,
    pub glow: bool,
}

impl LumOverride {
    pub fn parse(n: &m2_sdl::Node, out: &mut LumOverride) {
        if n.name.eq_ignore_ascii_case("materials/luminosity/color") {
            if let Some(c) = n.value(0).and_then(|v| match v {
                Value::Int(i) => Some(*i as u32),
                _ => v.as_f64().map(|f| f as u32),
            }) {
                out.color = Some(c);
            }
        }
        if n.name.eq_ignore_ascii_case("materials/luminosity/glow") {
            out.glow = n.value(0).and_then(|v| v.as_f64()).is_none_or(|v| v != 0.0);
        }
        for c in n.children() {
            LumOverride::parse(c, out);
        }
    }

    /// The overrides of the def beside model folder `dir`.
    pub fn of_dir(vfs: &Vfs, dir: &str) -> LumOverride {
        let mut o = LumOverride::default();
        let Some(last) = dir.trim_end_matches('/').rsplit('/').next() else { return o };
        if let Some(doc) = vfs.read(&format!("{}/{last}.def", dir.trim_end_matches('/'))).ok().and_then(|d| m2_sdl::parse(&d).ok()) {
            for n in doc.nodes() {
                LumOverride::parse(n, &mut o);
            }
        }
        o
    }

    /// Apply to the draws from `first`.
    pub fn apply(&self, s: &mut Scene, first: usize) {
        for d in &mut s.draws[first..] {
            if let Some(c) = self.color {
                d.material.luminosity = crate::material::rgba(c);
            }
            if self.glow {
                d.material.glow = true;
            }
        }
    }
}

/// One `shiftU` / `shiftV` of a UV animation (scene.dll bone_ani_uv.cpp:
/// reader 0x10025c00 `from to step [pingpong b] [random_start_phase b]`,
/// step × 50 per second; quant 0x10025ce0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvShift {
    pub from: f32,
    pub to: f32,
    /// Units per second (the def's per-frame step × 50).
    pub speed: f32,
    pub pingpong: bool,
    pub random_start: bool,
}

/// `{uv "name" {view ..} {shiftU ..} {shiftV ..}}` (0x10025da0) as the
/// eUvAnimator plays it (vtable 0x1011c5f0, quant 0x10026200): each shift
/// moves by speed·delta, jumps back to its start at the end or turns round
/// with pingpong; the offsets go to ePolyMesh::UVTransform.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct UvAnim {
    pub u: Option<UvShift>,
    pub v: Option<UvShift>,
    /// Start phase in 0..1 for `random_start_phase` (xRnd::std in the
    /// original; here a hash of the placement) [I].
    pub phase: f32,
}

impl UvShift {
    /// The offset `t` seconds after the start (0x10025ce0 in closed form:
    /// the start value from 0x10026420, a wrap within 1e-5 of the end).
    pub fn at(&self, t: f32, phase: f32) -> f32 {
        let len = self.to - self.from;
        if len.abs() < 1e-6 {
            return self.from;
        }
        let s0 = if self.random_start { phase * len } else { 0.0 };
        let p = s0 + self.speed * t;
        if self.pingpong {
            let x = p.rem_euclid(2.0 * len.abs());
            let x = if x <= len.abs() { x } else { 2.0 * len.abs() - x };
            self.from + x * len.signum()
        } else {
            self.from + p.rem_euclid(len.abs()) * len.signum()
        }
    }
}

impl UvAnim {
    /// The (u, v) texture offsets at `t` seconds.
    pub fn offset(&self, t: f32) -> [f32; 2] {
        [self.u.map_or(0.0, |s| s.at(t, self.phase)), self.v.map_or(0.0, |s| s.at(t, self.phase))]
    }

    /// The first moving `{uv ..}` animation under a def node and the view
    /// (mesh) it moves.
    pub fn parse_view(n: &m2_sdl::Node) -> Option<(String, UvAnim)> {
        if n.name.eq_ignore_ascii_case("uv") {
            let a = UvAnim::parse(n)?;
            let view = n.children().find(|c| c.name.eq_ignore_ascii_case("view")).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            return Some((view, a));
        }
        n.children().find_map(UvAnim::parse_view)
    }

    /// The UV animation of the def beside model folder `dir`
    /// (`<dir>/<last part>.def`).
    pub fn of_dir(vfs: &Vfs, dir: &str) -> Option<(String, UvAnim)> {
        let last = dir.trim_end_matches('/').rsplit('/').next()?;
        let doc = vfs.read(&format!("{}/{last}.def", dir.trim_end_matches('/'))).ok().and_then(|d| m2_sdl::parse(&d).ok())?;
        let r = doc.nodes().find_map(UvAnim::parse_view);
        r
    }

    /// The first `{uv ..}` animation under a def node that moves.
    pub fn parse(n: &m2_sdl::Node) -> Option<UvAnim> {
        if n.name.eq_ignore_ascii_case("uv") {
            let shift = |k: &str| {
                let c = n.children().find(|c| c.name.eq_ignore_ascii_case(k))?;
                let vals: Vec<&Value> = c.values().collect();
                let f = |i: usize| vals.get(i).and_then(|v| v.as_f64()).map(|v| v as f32);
                let mut sh = UvShift { from: f(0)?, to: f(1)?, speed: f(2)? * 50.0, pingpong: false, random_start: false };
                let mut i = 3;
                while i < vals.len() {
                    let key = vals[i].as_str().unwrap_or("").to_ascii_lowercase();
                    // A flag word may carry its bool after it (GetBool).
                    let on = match vals.get(i + 1) {
                        Some(Value::Int(b)) => {
                            i += 1;
                            *b != 0
                        }
                        _ => true,
                    };
                    match key.as_str() {
                        "pingpong" => sh.pingpong = on,
                        "random_start_phase" => sh.random_start = on,
                        _ => {}
                    }
                    i += 1;
                }
                Some(sh)
            };
            let a = UvAnim { u: shift("shiftu"), v: shift("shiftv"), phase: 0.0 };
            return (a.u.is_some() || a.v.is_some()).then_some(a);
        }
        n.children().find_map(UvAnim::parse)
    }
}

impl DrawMaterial {
    pub fn simple(texture: Option<usize>) -> Self {
        DrawMaterial {
            kind: Kind::Simple,
            blend: Blend::None,
            alpharef: 127,
            flags: 0,
            textures: [texture, None, None],
            cube: None,
            volume: None,
            clamp: false,
            luminosity: [0.0, 0.0, 0.0, 1.0],
            tfactor: [1.0; 4],
            color: [0.0; 4],
            params: [0.0; 4],
            uv: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]],
            period: 0.0,
            glow: false,
            glow_only: false,
            refraction_only: false,
            opacity: 1.0,
            uv_anim: None,
        }
    }

    /// Alpha test as SetupBlend sets it: TEST/TEST_EQUAL against alpharef,
    /// BLEND/ADD/SUB against 0; NONE and MOD2X test nothing.
    pub fn set_blend(&mut self, blend: Blend, alpharef: u8) {
        self.blend = blend;
        self.flags &= !(flags::TEST | flags::TEST_EQUAL | flags::HAZE_BLACK);
        match blend {
            Blend::Test => {
                self.flags |= flags::TEST;
                self.alpharef = alpharef;
            }
            Blend::TestEqual => {
                self.flags |= flags::TEST | flags::TEST_EQUAL;
                self.alpharef = alpharef;
            }
            Blend::Blend | Blend::Add | Blend::Sub => {
                self.flags |= flags::TEST;
                self.alpharef = 0;
            }
            _ => {}
        }
        if blend.unlit() {
            self.flags |= flags::HAZE_BLACK;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub first_index: u32,
    pub index_count: u32,
    pub layer: Layer,
    pub cull: Cull,
    pub material: DrawMaterial,
    /// Centre of the drawn geometry, for back-to-front sorting.
    pub center: [f32; 3],
}

/// The sky dome (`/interface/scene/sky/.mesh`) in model space and its scale:
/// eSky paint (scene.dll 0x100b9990) scales it to 0.9 * 3000 / half its x
/// extent and centres it on the camera at water height.
#[derive(Clone, Debug)]
pub struct SkyMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub scale: f32,
    pub cube: usize,
}

/// An effect placed by the map (`{entity "water_white_waves" ...}` whose
/// definition is an `{fx}`).
#[derive(Clone, Debug)]
pub struct FxPlacement {
    pub def_path: String,
    pub matrix: Matrix34,
}

pub struct Scene {
    pub title: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
    pub textures: Vec<TextureData>,
    pub min: Vec3,
    pub max: Vec3,
    /// The mission's preset, or the defaults for a lone model.
    pub env: Environment,
    /// Clipper rects (minx, miny, maxx, maxy).
    pub haze_rect: Option<[f32; 4]>,
    pub camera_rect: Option<[f32; 4]>,
    pub water_altitude: f32,
    pub sky: Option<SkyMesh>,
    /// The global environment cube (the preset's sky cube).
    pub global_env: Option<usize>,
    pub heightmap: Option<m2_terrain::Heightmap>,
    /// Castle position and its `door_p` bone, where the game camera starts.
    pub castle: Option<(Vec3, Option<Vec3>)>,
    pub skin: Option<Skin>,
    pub fx: Vec<FxPlacement>,
    /// The fog of war at mission start, seen as the human player.
    pub fog: Option<FogMap>,
    /// With [`LoadOptions::fog_dynamic`]: the map entities whose drawing
    /// follows the fog (ordinary entities, hidden while their spot is
    /// unexplored), each with its range of `draws`.
    pub fog_entities: Vec<FogEntity>,
    /// Every placed map entity with an id and its range of `draws` (models
    /// only), so the game can stop drawing one (a destroyed building).
    pub entity_draws: Vec<(i64, std::ops::Range<usize>)>,
    /// Building pieces not drawn at health 5·k % (k = 0..=20): the fall
    /// order of crate::buildings (0x5485c0) run from the map's health down
    /// to that percent. A damaged building leaves its static mode, so its
    /// static model goes and its single pieces show (BuildingState).
    pub health_hidden: Vec<HashSet<i64>>,
    /// Pieces drawn into the scene only for damage: hidden until their
    /// building's health falls (Renderer::new starts them hidden).
    pub damage_pieces: HashSet<i64>,
    /// The building of each piece entity.
    pub piece_owner: HashMap<i64, i64>,
    /// The draws of `*nati_*` building pieces with the id of the building
    /// they hang on: the game colours them with the owner kingdom's `color`
    /// (Majesty2.exe 0x65c8a0 / 0x65c7f0 / 0x65c730: Kingdom+0xf4 into the
    /// piece entity's colour +0x98, which the view draws as its group
    /// TFACTOR). The other pieces stay white.
    pub nati_draws: Vec<(i64, std::ops::Range<usize>)>,
    texture_names: HashMap<String, Option<usize>>,
}

/// A map entity that the fog of war hides while its position is unexplored
/// for the player (UsingFog / VisibleByUser, Majesty2.exe 0x59bba0, 0x59ba70).
#[derive(Clone, Debug, PartialEq)]
pub struct FogEntity {
    /// Its draws in `Scene::draws` (model and ground decals).
    pub draws: std::ops::Range<usize>,
    /// Its position, where Fogged (0x59bda0) is asked.
    pub pos: [f32; 2],
}

/// The render fog map (`merged`, 256 x 256 bytes, rows from min y) and its
/// placement: `uv = (xy - uv.xy) * uv.zw`.
#[derive(Clone, Debug)]
pub struct FogMap {
    pub pixels: Vec<u8>,
    pub uv: [f32; 4],
}

/// The land's triangles in world space, for decals.
#[derive(Default)]
struct LandGeo {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

/// What to build besides the land and models.
#[derive(Clone, Debug)]
pub struct LoadOptions {
    pub sky: bool,
    /// Water uses the real (rendered) reflection, the shipped default; off
    /// gives the cube-map reflection.
    pub real_reflection: bool,
    /// Fog of war as at mission start (the game turns it on for every mission).
    pub fog: bool,
    /// Fog of war decided while playing instead: every entity is loaded,
    /// those the fog hides listed in `Scene::fog_entities`, and the caller
    /// sets the fog map and the hidden draws each frame
    /// (`Renderer::set_fog`, `Renderer::set_hidden`). Overrides `fog`.
    pub fog_dynamic: bool,
    /// The map's `.grass`.
    pub grass: bool,
    /// Which building pieces are drawn (as at load, or a forced health).
    pub pieces: PieceView,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions { sky: true, real_reflection: true, fog: true, fog_dynamic: false, grass: true, pieces: PieceView::AtLoad }
    }
}

impl Scene {
    /// An empty scene (no land, no entities).
    pub fn new(title: String) -> Self {
        Scene {
            title,
            vertices: Vec::new(),
            indices: Vec::new(),
            draws: Vec::new(),
            textures: vec![TextureData::solid("white", [255; 4])],
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
            env: Environment::default(),
            haze_rect: None,
            camera_rect: None,
            water_altitude: 0.0,
            sky: None,
            global_env: None,
            heightmap: None,
            castle: None,
            skin: None,
            fx: Vec::new(),
            fog: None,
            fog_entities: Vec::new(),
            entity_draws: Vec::new(),
            health_hidden: Vec::new(),
            damage_pieces: HashSet::new(),
            piece_owner: HashMap::new(),
            nati_draws: Vec::new(),
            texture_names: HashMap::new(),
        }
    }

    /// The resource path scene texture `index` was loaded from.
    pub fn texture_name(&self, index: usize) -> Option<&str> {
        self.texture_names.iter().find(|(_, v)| **v == Some(index)).map(|(k, _)| k.as_str())
    }

    fn grow(&mut self, p: [f32; 3]) {
        self.min = self.min.min(p.into());
        self.max = self.max.max(p.into());
    }

    /// Load a texture resource once (None when it is missing or unusable).
    pub fn texture(&mut self, vfs: &Vfs, name: &str) -> Option<usize> {
        if let Some(i) = self.texture_names.get(name) {
            return *i;
        }
        let r = match vfs.read(name).map_err(anyhow::Error::from).and_then(|d| decode_dds(name, &d)) {
            Ok(t) => {
                self.textures.push(t);
                Some(self.textures.len() - 1)
            }
            Err(e) => {
                if std::env::var_os("M2VIEW_DEBUG").is_some() {
                    eprintln!("texture {name}: {e:#}");
                }
                None
            }
        };
        self.texture_names.insert(name.to_owned(), r);
        r
    }

    fn texture_of(&mut self, vfs: &Vfs, path: Option<&str>, dir: &str, kind: TexKind) -> Option<usize> {
        let i = self.texture(vfs, &texture_path(path?, dir))?;
        let k = self.textures[i].kind;
        (std::mem::discriminant(&k) == std::mem::discriminant(&kind)).then_some(i)
    }

    /// Append triangles (already in world space) as one draw.
    pub fn push(&mut self, vertices: &[Vertex], indices: &[u32], layer: Layer, cull: Cull, material: DrawMaterial) {
        if indices.is_empty() {
            return;
        }
        let base = self.add_vertices(vertices);
        self.add_draw(base, indices, layer, cull, material);
    }

    /// Append vertices; returns the index of the first.
    pub fn add_vertices(&mut self, vertices: &[Vertex]) -> u32 {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        base
    }

    /// One draw of `indices`, relative to vertex `base`.
    pub fn add_draw(&mut self, base: u32, indices: &[u32], layer: Layer, cull: Cull, material: DrawMaterial) {
        if indices.is_empty() {
            return;
        }
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for &i in indices {
            let p = Vec3::from(self.vertices[(base + i) as usize].pos);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let first = self.indices.len() as u32;
        self.indices.extend(indices.iter().map(|i| base + i));
        self.draws.push(Draw { first_index: first, index_count: indices.len() as u32, layer, cull, material, center: ((lo + hi) * 0.5).into() });
    }

    /// The draw material for `m` from the library in folder `dir`, as the
    /// material classes set their textures, defines and states with the
    /// shipped video options (bump, specular, environment on; water
    /// reflection real, bump on).
    pub fn material(&mut self, vfs: &Vfs, m: Option<&Material>, dir: &str, vcolor: bool, opts: &LoadOptions) -> DrawMaterial {
        let Some(m) = m else {
            let mut d = DrawMaterial::simple(None);
            d.flags |= flags::LIT;
            return d;
        };
        let t0 = self.texture_of(vfs, m.diffuse.as_deref(), dir, TexKind::D2);
        let mut d = DrawMaterial::simple(t0);
        d.luminosity = rgba(m.luminosity);
        d.glow = m.luminosity_glow;
        d.set_blend(m.blend, m.alpharef);
        if m.lit() {
            d.flags |= flags::LIT;
        }
        if vcolor {
            d.flags |= flags::VCOLOR;
        }
        match m.class {
            Class::Blend => {
                d.kind = Kind::TwoTex;
                if let Some(t1) = self.texture_of(vfs, m.diffuse1.as_deref(), dir, TexKind::D2) {
                    // Two textures: always opaque, whatever `blend` says.
                    d.textures[1] = Some(t1);
                    d.flags |= flags::TWO_TEX;
                    d.set_blend(Blend::None, m.alpharef);
                }
            }
            Class::Multiply => {
                d.kind = Kind::TwoTex;
                d.textures[1] = self.texture_of(vfs, m.diffuse1.as_deref(), dir, TexKind::D2);
                d.flags |= flags::TEXMUL;
                if m.modulate2x {
                    d.flags |= flags::MOD2X;
                }
            }
            Class::Morph => {
                d.kind = Kind::TwoTex;
                d.textures[1] = self.texture_of(vfs, m.diffuse1.as_deref(), dir, TexKind::D2);
                d.flags |= flags::TEXMORPH;
                // morph.k defaults to 0: c30 = 1, all diffuse.
                d.params[0] = 1.0;
            }
            Class::VertexColor => {
                d.textures[0] = None;
                d.flags |= flags::VCOLOR;
                if matches!(m.blend, Blend::None | Blend::Test | Blend::TestEqual) {
                    d.set_blend(Blend::None, m.alpharef);
                }
            }
            Class::EnvMap => {
                d.cube = self.texture_of(vfs, m.envmap.as_deref(), dir, TexKind::Cube);
                if d.cube.is_some() || self.global_env.is_some() {
                    d.kind = Kind::EnvMap;
                    d.params = [m.amount; 4];
                    if let Some(mask) = self.texture_of(vfs, m.mask.as_deref(), dir, TexKind::D2) {
                        d.textures[2] = Some(mask);
                        d.flags |= flags::MASK;
                    }
                }
            }
            Class::Bump => {
                let nm = self.texture_of(vfs, m.bump.as_deref(), dir, TexKind::D2);
                let spec = self.texture_of(vfs, m.specular.as_deref(), dir, TexKind::D2);
                if nm.is_some() || spec.is_some() {
                    d.kind = Kind::Bump;
                    d.textures[1] = nm;
                    d.textures[2] = spec;
                    if nm.is_some() {
                        d.flags |= flags::BUMP;
                    }
                    if spec.is_some() {
                        d.flags |= flags::SPEC;
                    }
                    // PS c3.x bumpiness; c31 = colour * light specular, gloss = alpha * 100/255.
                    d.params[0] = m.bumpiness;
                    let s = rgba(m.color);
                    let ls = rgba(self.env.light.specular);
                    d.color = [s[0] * ls[0], s[1] * ls[1], s[2] * ls[2], (m.color >> 24) as f32 * 100.0 / 255.0];
                }
            }
            Class::Water => {
                d.kind = Kind::Water;
                d.flags |= flags::LIT | flags::VCOLOR;
                d.volume = self.texture_of(vfs, m.bumpvolume.as_deref(), dir, TexKind::Volume { depth: 0 });
                if d.volume.is_some() {
                    d.flags |= flags::BUMP;
                }
                d.cube = self.texture_of(vfs, m.envmap.as_deref(), dir, TexKind::Cube);
                if opts.real_reflection && !m.fake_reflection && d.cube.is_none() {
                    d.flags |= flags::REAL_REFL;
                }
                if m.specular_power != 0.0 {
                    d.flags |= flags::SPEC;
                }
                d.color = rgba(m.color);
                // PS c3: reflection min, max, fresnel exponent; w: the SPEC exponent (provisional).
                d.params = [m.reflection_min, m.reflection_max, m.reflection_power, m.specular_power];
                d.period = m.period;
            }
            _ => {}
        }
        d
    }
}

/// CPU skinning for a model, the way `ePolyView::InitSkinMatrices` (scene.dll
/// 0x100356d0) sets it up: skin slot 0 is the bone the mesh hangs on, slots
/// 1.. are the mesh's `SKIN` bone names looked up in the skeleton, and each
/// slot's matrix is the bone's bind inverse followed by its current pose.
pub struct Skin {
    skeleton: Skeleton,
    inv_bind: Vec<Matrix34>,
    verts: Vec<SkinVert>,
    clip: Option<(m2_anim::Clip, Vec<Option<usize>>)>,
    /// Frames per second of the loaded clip.
    pub fps: f32,
}

/// A pose blend between bone locals (the blend animator, docs/simulation.md
/// 5.4): rotations slerped, positions lerped, weight `w` of `b`.
pub fn blend_locals(a: &[Matrix34], b: &[Matrix34], w: f32) -> Vec<Matrix34> {
    let q = |m: &Matrix34| glam::Quat::from_mat3(&glam::Mat3::from_cols(m.rows[0].into(), m.rows[1].into(), m.rows[2].into())).normalize();
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            if x.rows == y.rows {
                return Matrix34 { rows: x.rows, pos: glam::Vec3::from(x.pos).lerp(y.pos.into(), w).into() };
            }
            let r = q(x).slerp(q(y), w);
            let m = glam::Mat3::from_quat(r);
            let p = glam::Vec3::from(x.pos).lerp(y.pos.into(), w);
            Matrix34 { rows: [m.x_axis.into(), m.y_axis.into(), m.z_axis.into()], pos: p.into() }
        })
        .collect()
}

/// An animation clip bound to a [`Skin`]'s skeleton ([`Skin::load_clip`]).
pub struct SkinClip {
    clip: m2_anim::Clip,
    track: Vec<Option<usize>>,
    /// Frames per second: 50 times the clip's `anim.inc` speed.
    pub fps: f32,
}

impl SkinClip {
    pub fn frame_count(&self) -> u32 {
        self.clip.frame_count
    }
}

/// One vertex's bind-pose position, normal and tangent (model space) and up
/// to three bone influences.
struct SkinVert {
    pos: [f32; 3],
    normal: [f32; 3],
    tangent: [f32; 3],
    bones: [u16; 3],
    weights: [f32; 3],
}

impl Skin {
    pub fn frame_count(&self) -> u32 {
        self.clip.as_ref().map_or(0, |c| c.0.frame_count)
    }

    /// Pose the model at `frame` of its clip and write the vertices.
    pub fn pose(&self, frame: f32, out: &mut [Vertex]) {
        self.pose_track(self.clip.as_ref().map(|(c, t)| (c, t.as_slice())), frame, out);
    }

    /// Bind clip `name` (`<dir>/<name>.anm`, speed from `anim.inc`) to this
    /// skin's skeleton, for models that switch clips (units walking and
    /// standing).
    pub fn load_clip(&self, vfs: &Vfs, dir: &str, name: &str) -> Result<SkinClip> {
        let path = format!("{dir}/{name}.anm");
        let clip = m2_anim::Clip::new(&m2_anim::parse(&vfs.read(&path)?).with_context(|| path.clone())?);
        let track = self.skeleton.bones.iter().map(|b| clip.bones.iter().position(|n| n.eq_ignore_ascii_case(&b.name))).collect();
        Ok(SkinClip { clip, track, fps: 50.0 * clip_speed(vfs, dir, name) })
    }

    /// Pose the model at `frame` of `clip` (None: the bind pose).
    pub fn pose_clip(&self, clip: Option<&SkinClip>, frame: f32, out: &mut [Vertex]) {
        self.pose_track(clip.map(|c| (&c.clip, c.track.as_slice())), frame, out);
    }

    /// The model-space matrix of every skeleton bone at `frame` of `clip`
    /// (None: the bind pose), in the space the posed vertices are in.
    pub fn bones(&self, clip: Option<&SkinClip>, frame: f32) -> Vec<Matrix34> {
        self.world_of(clip.map(|c| (&c.clip, c.track.as_slice())), frame)
    }

    /// Every bone's local matrix at `frame` of `clip` (None: the bind
    /// pose), the input of a pose blend.
    pub fn locals(&self, clip: Option<&SkinClip>, frame: f32) -> Vec<Matrix34> {
        self.locals_of(clip.map(|c| (&c.clip, c.track.as_slice())), frame)
    }

    /// Pose the model from bone locals ([`Skin::locals`], maybe blended).
    pub fn pose_locals(&self, locals: &[Matrix34], out: &mut [Vertex]) {
        self.skin_with(&self.skeleton.world_with(locals), out);
    }

    /// The model-space bone matrices for bone locals.
    pub fn bones_locals(&self, locals: &[Matrix34]) -> Vec<Matrix34> {
        self.skeleton.world_with(locals)
    }

    /// The skeleton index of bone `name` (case-insensitive).
    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.skeleton.bones.iter().position(|b| b.name.eq_ignore_ascii_case(name))
    }

    fn world_of(&self, clip: Option<(&m2_anim::Clip, &[Option<usize>])>, frame: f32) -> Vec<Matrix34> {
        self.skeleton.world_with(&self.locals_of(clip, frame))
    }

    fn locals_of(&self, clip: Option<(&m2_anim::Clip, &[Option<usize>])>, frame: f32) -> Vec<Matrix34> {
        let mut locals: Vec<Matrix34> = self.skeleton.bones.iter().map(|b| b.local).collect();
        if let Some((clip, track)) = clip {
            for (b, l) in locals.iter_mut().enumerate() {
                let Some(t) = track[b] else { continue };
                let (tr, rot) = clip.sample(t, frame);
                if let Some(q) = rot {
                    l.rows = Matrix34::from_quat(q, [0.0; 3]).rows;
                }
                if let Some(p) = tr {
                    l.pos = p;
                }
            }
        }
        locals
    }

    fn pose_track(&self, clip: Option<(&m2_anim::Clip, &[Option<usize>])>, frame: f32, out: &mut [Vertex]) {
        self.skin_with(&self.skeleton.world_with(&self.locals_of(clip, frame)), out);
    }

    fn skin_with(&self, world: &[Matrix34], out: &mut [Vertex]) {
        let m: Vec<Matrix34> = self.inv_bind.iter().zip(world).map(|(i, w)| i.then(w)).collect();
        for (v, o) in self.verts.iter().zip(out.iter_mut()) {
            let (mut p, mut n, mut t) = ([0f32; 3], [0f32; 3], [0f32; 3]);
            for k in 0..3 {
                let w = v.weights[k];
                if w == 0.0 {
                    continue;
                }
                let b = &m[v.bones[k] as usize];
                let (tp, tn, tt) = (b.transform(v.pos), b.rotate(v.normal), b.rotate(v.tangent));
                for c in 0..3 {
                    p[c] += tp[c] * w;
                    n[c] += tn[c] * w;
                    t[c] += tt[c] * w;
                }
            }
            o.pos = p;
            o.normal = Vec3::from(n).normalize_or_zero().into();
            let tw = o.tangent[3];
            let tn: [f32; 3] = Vec3::from(t).normalize_or_zero().into();
            o.tangent = [tn[0], tn[1], tn[2], tw];
        }
    }
}

/// Load what `name` points at: a `.mesh` file, a folder holding one, or a map
/// folder (with `.heightmap`).
pub fn load(vfs: &Vfs, name: &str, anim: Option<&str>, opts: &LoadOptions) -> Result<Scene> {
    let n = m2_vfs::normalize(name);
    let n = n.trim_end_matches('/');
    let dir = if n.ends_with(".mesh") { n.rsplit_once('/').map_or("", |p| p.0).to_owned() } else { n.to_owned() };
    if vfs.exists(&format!("{dir}/.heightmap")) {
        return load_map(vfs, &dir, opts);
    }
    if !n.ends_with(".mesh") {
        if let Some(model) = Model::load(vfs, &dir) {
            return load_unit(vfs, model, anim, opts);
        }
    }
    let mesh = if n.ends_with(".mesh") { n.to_owned() } else { format!("{dir}/.mesh") };
    if !vfs.exists(&mesh) {
        bail!("no .mesh or .heightmap at {name}");
    }
    let mut s = Scene::new(mesh.clone());
    let file = m2_mesh::parse(&vfs.read(&mesh)?).with_context(|| mesh.clone())?;
    let m = file.meshes.first().context("empty mesh file")?;
    let mats = Library::load(vfs, &dir);
    add_mesh(vfs, &mut s, m, &mats, &dir, &Matrix34::IDENTITY, None, flags::SHADOW, opts);
    set_uv(&mut s, 0, &m.name, UvAnim::of_dir(vfs, &dir).as_ref());
    LumOverride::of_dir(vfs, &dir).apply(&mut s, 0);
    Ok(s)
}

/// The four clipper rects of a map (`{"clippers" {"[auto]" {world}{camera}{pather}{haze}}}`,
/// xScene::eClipper::Init scene.dll 0x100c6490): returns (camera, haze).
fn clippers(doc: &m2_sdl::Document) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
    let rect = |n: &m2_sdl::Node| -> Option<[f32; 4]> {
        let f: Vec<f32> = n.values().filter_map(Value::as_f64).map(|v| v as f32).collect();
        (f.len() >= 4).then(|| [f[0], f[1], f[2], f[3]])
    };
    let Some(c) = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("clippers")) else { return (None, None) };
    let mut out = (None, None);
    for set in c.children() {
        out.0 = out.0.or_else(|| set.child("camera").and_then(rect));
        out.1 = out.1.or_else(|| set.child("haze").and_then(rect));
    }
    out
}

fn load_map(vfs: &Vfs, dir: &str, opts: &LoadOptions) -> Result<Scene> {
    let mut s = Scene::new(dir.to_owned());
    let mut docs = Vec::new();
    let mission = crate::fog::mission_file(vfs, dir);
    for f in std::iter::once(format!("{dir}/map")).chain(mission) {
        if vfs.exists(&f) {
            docs.push(m2_sdl::parse(&vfs.read(&f)?).map_err(|e| anyhow::anyhow!("{f}: {e:?}"))?);
        }
    }
    // The mission's environment preset and the map's clipper rects.
    for doc in &docs {
        if let Some(e) = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("environment")).and_then(|n| n.value(0)).and_then(Value::as_str) {
            match Environment::load(vfs, e) {
                Ok(env) => s.env = env,
                Err(err) => eprintln!("environment {e}: {err:#}"),
            }
        }
        let (cam, haze) = clippers(doc);
        s.camera_rect = s.camera_rect.or(cam);
        s.haze_rect = s.haze_rect.or(haze);
    }
    if !s.env.sky.global_environment.is_empty() {
        let path = texture_path(&s.env.sky.global_environment.clone(), "");
        s.global_env = s.texture(vfs, &path).filter(|&i| s.textures[i].kind == TexKind::Cube);
    }
    let hm = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap"))?)?;
    let mut land = LandGeo::default();
    let mesh = format!("{dir}/.mesh");
    if vfs.exists(&mesh) {
        let file = m2_mesh::parse(&vfs.read(&mesh)?)?;
        let mats = Library::load(vfs, dir);
        // The land bone "map" is mirrored in y (set/landscape/startup/land.set).
        let mirror = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };
        for m in &file.meshes {
            add_land(vfs, &mut s, m, &mats, dir, &mirror, &mut land, opts);
        }
    } else {
        add_heightmap_grid(&mut s, &hm);
    }
    let (lmin, lmax) = (s.min, s.max);
    let mut all = Instances::default();
    for doc in &docs {
        let inst = Instances::parse(doc);
        all.entities.extend(inst.entities);
        all.links.extend(inst.links);
        all.pieces.extend(inst.pieces);
    }
    let defs = DefIndex::new(vfs);
    let mut models: HashMap<String, Option<Model>> = HashMap::new();
    let mut infos: HashMap<String, DefInfo> = HashMap::new();
    if matches!(opts.pieces, PieceView::Construct(_)) {
        let owners: HashSet<i64> = all.pieces.iter().filter_map(|p| p.owner).collect();
        for e in all.entities.iter().filter(|e| e.id.is_some_and(|id| owners.contains(&id))) {
            ensure_def(vfs, &defs, &e.def.to_ascii_lowercase(), &mut models, &mut infos);
        }
        add_missing_places(&mut all, &|k| infos.get(k).and_then(|i| i.building.clone()));
    }
    let copies = if matches!(opts.pieces, PieceView::Health(_)) { add_rebuild_copies(&mut all) } else { HashMap::new() };
    let by_id: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| e.id.map(|id| (id, i))).collect();
    let link_of: HashMap<i64, &m2_world::Link> = all.links.iter().map(|l| (l.child, l)).collect();
    let piece_owner: HashMap<i64, i64> = all.pieces.iter().filter_map(|p| Some((p.id, p.owner?))).collect();
    let mut world: Vec<Option<Matrix34>> = vec![None; all.entities.len()];
    let ctx = Placement { all: &all, by_id: &by_id, link_of: &link_of, hm: &hm, water: s.water_altitude, defs: &defs, vfs };
    for i in 0..all.entities.len() {
        ctx.resolve(i, &mut models, &mut infos, &mut world, 0);
    }
    // Building pieces: which ones the game draws (crate::buildings).
    let rpg = m2_def::RpgTable::load(vfs).ok();
    let hidden = {
        let building = |k: &str| infos.get(k).and_then(|i| i.building.as_ref());
        let piece = |k: &str| infos.get(k).and_then(|i| i.piece.as_ref());
        let has_bone = |k: &str, b: &str| models.get(k).and_then(|m| m.as_ref()).is_some_and(|m| m.skeleton.find(b).is_some());
        let rpg_max = |k: &str| rpg.as_ref().and_then(|t| t.get(k)).map(|r| r.max_health).filter(|&h| h > 0.0);
        let lookup = Lookup { all: &all, by_id: &by_id, world: &world, building: &building, piece: &piece, has_bone: &has_bone, rpg_max_health: &rpg_max, copies: &copies };
        let at_load = hidden_pieces(&lookup, opts.pieces);
        if matches!(opts.pieces, PieceView::AtLoad) {
            s.health_hidden = (0..=20).map(|k| hidden_pieces(&lookup, PieceView::Health(k as f32 * 5.0))).collect();
            s.piece_owner = piece_owner.clone();
            // Hidden at load and at every health: never drawn.
            let never: HashSet<i64> = at_load.iter().copied().filter(|p| s.health_hidden.iter().all(|h| h.contains(p))).collect();
            s.damage_pieces = at_load.difference(&never).copied().collect();
            never
        } else {
            at_load
        }
    };
    // Fog of war at mission start, as the first human kingdom sees it.
    let fow = if opts.fog && !opts.fog_dynamic { mission_fog(vfs, dir, &s, &all, &defs) } else { None };
    if let Some((f, _)) = &fow {
        s.fog = Some(FogMap { pixels: f.texture().to_vec(), uv: f.uv_transform() });
    }
    let land_tris = LandTriangles::new(&land.positions, &land.normals, &land.indices);
    let mut decals: HashMap<String, Option<DecalDef>> = HashMap::new();
    let (mut placed, mut missing, mut fogged, mut stamped) = (0usize, HashMap::<String, usize>::new(), 0usize, 0usize);
    for (i, e) in all.entities.iter().enumerate() {
        let Some(w) = world[i] else { continue };
        if e.id.is_some_and(|id| hidden.contains(&id)) {
            continue;
        }
        let key = e.def.to_ascii_lowercase();
        let info = infos.get(&key);
        // UsingFog / VisibleByUser (Majesty2.exe 0x59bba0, 0x59ba70) with fades settled.
        let flags = info.map_or(FogFlags::default(), |i| FogFlags::from_flags(&i.flags));
        let ef = match &fow {
            Some((f, player)) => entity_fog(flags, f.fogged(*player, w.pos[0], w.pos[1])),
            // Settled out of fog; the frame hides the ordinary ones in fog.
            None if opts.fog_dynamic => entity_fog(flags, false),
            None => EntityFog { draw: true, shade: false },
        };
        // In fog an entity is either hidden (ordinary) or drawn shaded
        // (always visible, land), so only ordinary ones follow the fog.
        let follows_fog = opts.fog_dynamic && entity_fog(flags, true) == (EntityFog { draw: false, shade: true });
        let first_draw = s.draws.len();
        if !ef.draw {
            fogged += 1;
            continue;
        }
        let mut extra = if ef.shade { flags::FOGMAP } else { 0 };
        extra |= info.map_or(flags::SHADOW, DefInfo::shadow_flags);
        if let Some(info) = info {
            if info.fx {
                if let Some(p) = &info.path {
                    s.fx.push(FxPlacement { def_path: p.clone(), matrix: w });
                }
                continue;
            }
            if let Some(p) = &info.path {
                let dd = decals.entry(p.clone()).or_insert_with(|| crate::decal::from_def(vfs, p));
                if let Some(dd) = dd {
                    stamped += add_decal(vfs, &mut s, &land_tris, dd, &w, opts) as usize;
                }
            }
        }
        let Some(Some(model)) = models.get(&key) else {
            if !decals.get(info.and_then(|i| i.path.as_deref()).unwrap_or("")).is_some_and(Option::is_some) {
                *missing.entry(key).or_default() += 1;
            }
            if follows_fog && s.draws.len() > first_draw {
                s.fog_entities.push(FogEntity { draws: first_draw..s.draws.len(), pos: [w.pos[0], w.pos[1]] });
            }
            continue;
        };
        if key == "castle" && s.castle.is_none() {
            let door = model.skeleton.find("door_p").map(|b| Vec3::from(model.skeleton.world()[b].then(&w).pos));
            s.castle = Some((Vec3::from(w.pos), door));
        }
        // The def's UV animation on the view it names; the start phase
        // from the placement.
        let uv = info.and_then(|i| i.uv_anim.clone()).map(|(v, mut a)| {
            let h = (w.pos[0].to_bits() ^ w.pos[1].to_bits().rotate_left(16)).wrapping_mul(0x9e37_79b9);
            a.phase = (h >> 8) as f32 / (1u32 << 24) as f32;
            (v, a)
        });
        let before = s.draws.len();
        placed += add_model(vfs, &mut s, model, &w, extra, uv.as_ref(), opts) as usize;
        if let Some(i) = info {
            i.lum.apply(&mut s, before);
        }
        if let (Some(id), true) = (e.id, s.draws.len() > first_draw) {
            s.entity_draws.push((id, first_draw..s.draws.len()));
            if key.contains("nati_") {
                let mut owner = id;
                for _ in 0..16 {
                    match (piece_owner.get(&owner), link_of.get(&owner)) {
                        (Some(&o), _) if o != owner => owner = o,
                        (_, Some(l)) => owner = l.parent,
                        _ => break,
                    }
                }
                s.nati_draws.push((owner, first_draw..s.draws.len()));
            }
        }
        if follows_fog && s.draws.len() > first_draw {
            s.fog_entities.push(FogEntity { draws: first_draw..s.draws.len(), pos: [w.pos[0], w.pos[1]] });
        }
    }
    let grass_draws = if opts.grass { add_grass(vfs, &mut s, dir, &hm) } else { 0 };
    s.min = lmin;
    s.max = lmax;
    if opts.sky && s.env.sky.enable {
        if let Some(cube) = s.global_env {
            s.sky = load_sky(vfs, cube);
        }
    }
    s.heightmap = Some(hm);
    let mut miss: Vec<_> = missing.into_iter().collect();
    miss.sort_by(|a, b| b.1.cmp(&a.1));
    eprintln!(
        "{} entities, {placed} drawn, {stamped} decals, {} effects, {fogged} hidden by fog, {grass_draws} grass batches; without a model: {:?}",
        all.entities.len(),
        s.fx.len(),
        &miss[..miss.len().min(12)]
    );
    Ok(s)
}

/// The fog of war of a mission at start: the haze rect, the `.mi`
/// diplomacy and the FogVisors of the first human kingdom and its allies,
/// one frame drawn (docs/render/fog.md). Returns the map and the player.
fn mission_fog(vfs: &Vfs, dir: &str, s: &Scene, all: &Instances, defs: &DefIndex) -> Option<(FogOfWar, usize)> {
    let r = s.haze_rect?;
    let rect = crate::fog::Rect::new([r[0], r[1]], [r[2], r[3]])?;
    let dip = crate::fog::Diplomacy::load(vfs, dir).ok()?;
    let player = dip.human()?;
    let visors = match crate::fog::mission_visors(vfs, dir, all, &|n| defs.path(n).map(str::to_owned), &dip, player) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fog of war: {e:#}");
            return None;
        }
    };
    let mut f = FogOfWar::new(rect, dip, player);
    for v in &visors {
        f.visor(v);
    }
    f.frame();
    Some((f, player))
}

/// Project a ground decal onto the land under its owner (eDecalView::Cast
/// scene.dll 0x1002d1d0 with the static builder 0x1002cb40): the decal's
/// own material, its colour factor in the vertex colours, the layer it
/// names (grounddecal by default), lit, boundary haze and fog of war.
fn add_decal(vfs: &Vfs, s: &mut Scene, land: &LandTriangles, dd: &DecalDef, w: &Matrix34, opts: &LoadOptions) -> bool {
    let Some(t) = s.texture(vfs, &dd.texture) else { return false };
    let size = [s.textures[t].width, s.textures[t].height];
    let (mut verts, idx) = crate::decal::project(land, dd, w, size);
    if idx.is_empty() {
        return false;
    }
    let tf = dd.tfactor();
    for v in &mut verts {
        v.color = tf;
    }
    let dir = dd.path.rsplit_once('/').map_or("", |p| p.0);
    let m = Material::parse_as(&dd.class, "decal", &dd.material);
    let mut d = s.material(vfs, m.as_ref(), dir, true, opts);
    if d.textures[0].is_none() {
        d.textures[0] = Some(t);
    }
    let layer = layer_for(dd.layer.as_deref().and_then(Layer::parse).or(Some(ViewLayer::Fixed(Layer::GroundDecal))), d.blend);
    if layer.lighting() && !d.blend.unlit() {
        d.flags |= flags::LIT;
    }
    // Decals receive the sun shadow but do not cast (docs/render/shadows.md).
    d.flags |= flags::VCOLOR | flags::BOUNDARY | flags::FOGMAP | flags::RECEIVE;
    s.push(&verts, &idx, layer, Cull::Back, d);
    true
}

/// The map's grass (docs/render/land.md): one draw per (cluster, texture)
/// in layer alpha, BLEND with the alpha test > 0, no culling, the simple
/// shader lit by the land normal without the x2, vertex colour, global
/// wind, boundary haze and fog of war. Texture levels from
/// `r_grassTransparentMIP` on are transparent, the distance fade.
fn add_grass(vfs: &Vfs, s: &mut Scene, dir: &str, hm: &m2_terrain::Heightmap) -> usize {
    let batches = match crate::grass::build_grass(vfs, dir, hm) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("grass: {e:#}");
            return 0;
        }
    };
    let mut n = 0;
    for b in batches {
        let key = format!("grass:{}", b.texture);
        let t = match s.texture_names.get(&key) {
            Some(&t) => t,
            None => {
                let t = vfs.read(&b.texture).ok().and_then(|d| decode_dds(&b.texture, &d).ok()).map(|mut t| {
                    t.transparent_from(crate::grass::TRANSPARENT_MIP);
                    s.textures.push(t);
                    s.textures.len() - 1
                });
                s.texture_names.insert(key, t);
                t
            }
        };
        let Some(t) = t else { continue };
        let mut d = DrawMaterial::simple(Some(t));
        d.set_blend(if b.alpha_blend { Blend::Blend } else { Blend::Test }, 127);
        // Grass receives with the depth map types and never casts (Paint scene.dll 0x100aabd0).
        d.flags |= flags::LIT | flags::VCOLOR | flags::BOUNDARY | flags::FOGMAP | flags::WIND | flags::RECEIVE;
        let layer = if b.alpha_blend { Layer::Alpha } else { Layer::EntityAlphaTest };
        let base = s.add_vertices(&b.vertices);
        s.add_draw(base, &b.indices, layer, Cull::None, d);
        n += 1;
    }
    n
}

/// The sky dome mesh, with eSky's scale.
fn load_sky(vfs: &Vfs, cube: usize) -> Option<SkyMesh> {
    let file = m2_mesh::parse(&vfs.read("interface/scene/sky/.mesh").ok()?).ok()?;
    let m = file.meshes.first()?;
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for sm in &m.submeshes {
        let base = vertices.len() as u32;
        let l = VertexLayout::from_format(sm.format);
        for i in sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize {
            vertices.push(read_vertex(m, &l, i, &Matrix34::IDENTITY));
        }
        indices.extend(m.triangles(sm).flatten().map(|i| base + i - sm.first_vertex));
    }
    let width = m.bounds[3] - m.bounds[0];
    (width > 0.0).then(|| SkyMesh { vertices, indices, scale: 3000.0 / (width * 0.5) * 0.9, cube })
}

/// One vertex of `m`, transformed by `xf`.
fn read_vertex(m: &Mesh, l: &VertexLayout, i: usize, xf: &Matrix34) -> Vertex {
    let pos = xf.transform(l.position.map_or([0.0; 3], |o| m.floats::<3>(i, o)));
    // NO_NORMAL: the model's z axis (simple_vs).
    let normal = Vec3::from(xf.rotate(l.normal.map_or([0.0, 0.0, 1.0], |o| m.floats::<3>(i, o)))).normalize_or_zero().into();
    let uv = if l.texcoords.1 > 0 { m.floats::<2>(i, l.texcoords.0) } else { [0.0; 2] };
    let uv1 = if l.texcoords.1 > 1 { m.floats::<2>(i, l.texcoords.0 + 8) } else { [0.0; 2] };
    let color = match l.color0 {
        Some(o) => {
            let c = &m.vertex(i)[o..o + 4];
            // D3DCOLOR is BGRA in memory.
            [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, c[3] as f32 / 255.0]
        }
        None => [1.0; 4],
    };
    let tangent = match l.tangent {
        Some(o) => {
            let t = m.floats::<4>(i, o);
            let r: [f32; 3] = Vec3::from(xf.rotate([t[0], t[1], t[2]])).normalize_or_zero().into();
            [r[0], r[1], r[2], t[3]]
        }
        None => [1.0, 0.0, 0.0, 1.0],
    };
    Vertex { pos, normal, uv, uv1, color, tangent }
}

/// The land mesh: blend materials in the ground layer, always back-face
/// culled, with vertex colour, boundary haze (scene.dll pool render
/// FUN_10040490).
fn add_land(vfs: &Vfs, s: &mut Scene, m: &Mesh, mats: &Library, dir: &str, xf: &Matrix34, land: &mut LandGeo, opts: &LoadOptions) {
    // Map meshes give every submesh the whole vertex buffer: copy it once.
    let mut copied: HashMap<(u32, u32, u16), (u32, u32)> = HashMap::new();
    for sm in &m.submeshes {
        let key = (sm.first_vertex, sm.vertex_count, sm.format);
        let (base, land_base) = match copied.get(&key) {
            Some(&b) => b,
            None => {
                let l = VertexLayout::from_format(sm.format);
                let verts: Vec<Vertex> =
                    (sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize).map(|i| read_vertex(m, &l, i, xf)).collect();
                for v in &verts {
                    s.grow(v.pos);
                }
                let lb = land.positions.len() as u32;
                land.positions.extend(verts.iter().map(|v| v.pos));
                land.normals.extend(verts.iter().map(|v| v.normal));
                let b = (s.add_vertices(&verts), lb);
                copied.insert(key, b);
                b
            }
        };
        let idx: Vec<u32> = m.triangles(sm).flatten().map(|i| i - sm.first_vertex).collect();
        land.indices.extend(idx.iter().map(|i| land_base + i));
        let mat = mats.get(&sm.material);
        let mut d = s.material(vfs, mat, dir, true, opts);
        if mat.is_none() {
            // LoadFromLibrary falls back to a vertex_color material.
            d = DrawMaterial::simple(None);
        }
        // The land always samples the fog of war (xBigMesh pool render 0x10040490).
        // eBigPolyView casts and receives (ctor scene.dll 0x10036690).
        d.flags |= flags::LIT | flags::VCOLOR | flags::BOUNDARY | flags::FOGMAP | flags::SHADOW;
        s.add_draw(base, &idx, Layer::Ground, Cull::Back, d);
    }
}

/// Terrain as a grid, coloured by passability class, for maps without a
/// baked land mesh.
fn add_heightmap_grid(s: &mut Scene, h: &m2_terrain::Heightmap) {
    let (w, ht) = (h.width as usize, h.height as usize);
    let sp = h.spacing();
    let color_of = |pass: u8| -> [f32; 4] {
        let name = h.passability.iter().find(|(id, _)| *id == pass).map_or("", |(_, n)| n.as_str());
        match name {
            "ground" => [0.42, 0.55, 0.30, 1.0],
            "no_pass" => [0.45, 0.40, 0.36, 1.0],
            "shallow_water" => [0.35, 0.55, 0.65, 1.0],
            "water" => [0.20, 0.38, 0.62, 1.0],
            "deep_water" => [0.10, 0.22, 0.50, 1.0],
            "fly_over" => [0.30, 0.28, 0.26, 1.0],
            _ => [0.6, 0.6, 0.6, 1.0],
        }
    };
    let mut verts = Vec::with_capacity(w * ht);
    for y in 0..ht {
        for x in 0..w {
            let z = h.height_m(x, y);
            let zx = h.height_m((x + 1).min(w - 1), y) - h.height_m(x.saturating_sub(1), y);
            let zy = h.height_m(x, (y + 1).min(ht - 1)) - h.height_m(x, y.saturating_sub(1));
            let n = Vec3::new(-zx, -zy, 2.0 * sp).normalize();
            let p = [x as f32 * sp, y as f32 * sp, z];
            s.grow(p);
            verts.push(Vertex { pos: p, normal: n.into(), color: color_of(h.cell(x, y).pass), ..Default::default() });
        }
    }
    let mut idx = Vec::new();
    for y in 0..ht.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            let i = (y * w + x) as u32;
            let d = w as u32;
            idx.extend_from_slice(&[i, i + d + 1, i + 1, i, i + d, i + d + 1]);
        }
    }
    let mut d = DrawMaterial::simple(None);
    d.flags |= flags::LIT | flags::VCOLOR | flags::BOUNDARY;
    s.push(&verts, &idx, Layer::Ground, Cull::None, d);
}

/// Draw every LOD-0 view of `model` placed at `w`. Returns whether anything
/// was drawn.
/// Add a placed model; `extra` flags go on every draw (FOGMAP for entities
/// shaded by the fog of war, CAST and RECEIVE for the sun shadow; CAST is
/// dropped on layers that cannot cast).
fn add_model(vfs: &Vfs, s: &mut Scene, model: &Model, w: &Matrix34, extra: u32, uv: Option<&(String, UvAnim)>, opts: &LoadOptions) -> bool {
    let bw = model.skeleton.world();
    let mut drew = false;
    for (b, bone) in model.skeleton.bones.iter().enumerate() {
        for (mesh, lod) in &bone.views {
            if *lod != 0 {
                continue;
            }
            if let Some(m) = model.file.meshes.iter().find(|m| m.name.eq_ignore_ascii_case(mesh)) {
                let layer = model.layers.get(&mesh.to_ascii_lowercase()).copied();
                let first = s.draws.len();
                add_mesh(vfs, s, m, &model.mats, &model.dir, &bw[b].then(w), layer, extra, opts);
                set_uv(s, first, mesh, uv);
                drew = true;
            }
        }
    }
    drew
}

/// The UV animation on the draws from `first` when they are its view.
fn set_uv(s: &mut Scene, first: usize, mesh: &str, uv: Option<&(String, UvAnim)>) {
    if let Some((view, a)) = uv {
        if view.is_empty() || view.eq_ignore_ascii_case(mesh) {
            for d in &mut s.draws[first..] {
                d.material.uv_anim = Some(*a);
            }
        }
    }
}

/// Add a model mesh, one draw per submesh; submeshes sharing a vertex range
/// share the copied vertices.
#[allow(clippy::too_many_arguments)]
fn add_mesh(
    vfs: &Vfs,
    s: &mut Scene,
    m: &Mesh,
    mats: &Library,
    dir: &str,
    xf: &Matrix34,
    layer: Option<ViewLayer>,
    extra: u32,
    opts: &LoadOptions,
) {
    let mut copied: HashMap<(u32, u32, u16), u32> = HashMap::new();
    for sm in &m.submeshes {
        let l = VertexLayout::from_format(sm.format);
        let key = (sm.first_vertex, sm.vertex_count, sm.format);
        let base = match copied.get(&key) {
            Some(&b) => b,
            None => {
                let verts: Vec<Vertex> =
                    (sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize).map(|i| read_vertex(m, &l, i, xf)).collect();
                for v in &verts {
                    s.grow(v.pos);
                }
                let b = s.add_vertices(&verts);
                copied.insert(key, b);
                b
            }
        };
        let idx: Vec<u32> = m.triangles(sm).flatten().map(|i| i - sm.first_vertex).collect();
        // `../common/name`: a material in another folder's library.
        let (lib, mname, mdir) = match sm.material.rsplit_once('/') {
            Some((rel, name)) => {
                let d = join(dir, rel);
                (Library::load(vfs, &d), name.to_owned(), d)
            }
            None => (mats.clone(), sm.material.clone(), dir.to_owned()),
        };
        let mat = lib.get(&mname);
        if mat.is_none() && std::env::var_os("M2VIEW_DEBUG").is_some() {
            eprintln!("no material {:?} in {mdir}", sm.material);
        }
        let mut d = s.material(vfs, mat, &mdir, l.color0.is_some(), opts);
        let layer = layer_for(layer, d.blend);
        if !layer.lighting() {
            d.flags &= !flags::LIT;
        }
        d.flags |= flags::BOUNDARY | extra;
        if !layer.shadow_caster() {
            d.flags &= !flags::CAST;
        }
        if l.texcoords.1 > 1 {
            d.flags |= flags::UV1;
        }
        // SUBM flags bit 0: two-sided (ePolyMesh::Render render.dll 0x10027cf0).
        let cull = if sm.flags & 1 != 0 { Cull::None } else { Cull::Back };
        s.add_draw(base, &idx, layer, cull, d);
    }
}

/// A model with its skeleton, the meshes its bones show and the layers its
/// views name.
pub struct Model {
    pub dir: String,
    pub skeleton: Skeleton,
    pub file: m2_mesh::MeshFile,
    pub mats: Library,
    /// Mesh name (lower case) -> `{view poly "mesh" {Layer X}}`.
    pub layers: HashMap<String, ViewLayer>,
}

impl Model {
    pub fn load(vfs: &Vfs, dir: &str) -> Option<Model> {
        let name = dir.rsplit('/').next()?;
        let doc = m2_sdl::parse(&vfs.read(&format!("{dir}/{name}.mdl")).ok()?).ok()?;
        let skeleton = Skeleton::parse(&doc);
        let mut layers = HashMap::new();
        fn walk(n: &m2_sdl::Node, out: &mut HashMap<String, ViewLayer>) {
            if n.name.eq_ignore_ascii_case("view") {
                let mesh = n.values().filter_map(Value::as_str).nth(1);
                let layer = n.child("layer").and_then(|l| l.value(0)).and_then(Value::as_str).and_then(Layer::parse);
                if let (Some(mesh), Some(layer)) = (mesh, layer) {
                    out.insert(mesh.to_ascii_lowercase(), layer);
                }
            }
            for c in n.children() {
                walk(c, out);
            }
        }
        for n in doc.nodes() {
            walk(n, &mut layers);
        }
        let file = vfs.read(&format!("{dir}/.mesh")).ok().and_then(|d| m2_mesh::parse(&d).ok()).unwrap_or(m2_mesh::MeshFile { meshes: vec![] });
        Some(Model { dir: dir.to_owned(), skeleton, mats: Library::load(vfs, dir), file, layers })
    }
}

/// A model with its skeleton, posed and optionally animated with `anim`
/// (a clip name from the folder, like `idle`).
fn load_unit(vfs: &Vfs, model: Model, anim: Option<&str>, opts: &LoadOptions) -> Result<Scene> {
    let mut s = Scene::new(format!("{}/{}.mdl", model.dir, model.dir.rsplit('/').next().unwrap_or("")));
    let sk = &model.skeleton;
    let bind = sk.world();
    let mut verts = Vec::new();
    // The def's UV animation (undead_ghost's ghost_skin, the liches) [I:
    // started with the model, as autostart is read but not traced further].
    let uv = UvAnim::of_dir(vfs, &model.dir);
    for (b, bone) in sk.bones.iter().enumerate() {
        for (mesh, lod) in &bone.views {
            let Some(m) = model.file.meshes.iter().find(|m| m.name.eq_ignore_ascii_case(mesh)).filter(|_| *lod == 0) else { continue };
            let start = s.vertices.len();
            let layer = model.layers.get(&mesh.to_ascii_lowercase()).copied();
            let first = s.draws.len();
            add_mesh(vfs, &mut s, m, &model.mats, &model.dir, &bind[b], layer, flags::SHADOW, opts);
            set_uv(&mut s, first, mesh, uv.as_ref());
            let inf = influences(m, sk, b);
            for (v, (bones, weights)) in s.vertices[start..].iter().zip(inf) {
                verts.push(SkinVert { pos: v.pos, normal: v.normal, tangent: [v.tangent[0], v.tangent[1], v.tangent[2]], bones, weights });
            }
        }
    }
    if verts.len() != s.vertices.len() {
        bail!("skin vertex count mismatch");
    }
    LumOverride::of_dir(vfs, &model.dir).apply(&mut s, 0);
    let (clip, fps) = match anim {
        Some(a) => {
            let path = format!("{}/{a}.anm", model.dir);
            let clip = m2_anim::Clip::new(&m2_anim::parse(&vfs.read(&path)?).with_context(|| path.clone())?);
            let track = sk.bones.iter().map(|b| clip.bones.iter().position(|n| n.eq_ignore_ascii_case(&b.name))).collect();
            (Some((clip, track)), 50.0 * clip_speed(vfs, &model.dir, a))
        }
        None => (None, 30.0),
    };
    s.skin = Some(Skin { inv_bind: bind.iter().map(|m| m.inverse()).collect(), skeleton: model.skeleton, verts, clip, fps });
    Ok(s)
}

/// The clip's `{binary "NAME" {speed S}}` from the folder's `anim.inc`
/// (1 when absent).
fn clip_speed(vfs: &Vfs, dir: &str, name: &str) -> f32 {
    let Ok(doc) = vfs.read(&format!("{dir}/anim.inc")).map_err(|_| ()).and_then(|d| m2_sdl::parse(&d).map_err(|_| ())) else { return 1.0 };
    fn find(n: &m2_sdl::Node, name: &str) -> Option<f32> {
        if n.name.eq_ignore_ascii_case("binary") && n.value(0).and_then(|v| v.as_str()).is_some_and(|v| v.eq_ignore_ascii_case(name)) {
            return n.child("speed").and_then(|c| c.value(0)).and_then(|v| v.as_f64()).map(|v| v as f32);
        }
        n.children().find_map(|c| find(c, name))
    }
    let speed = doc.nodes().find_map(|n| find(n, name)).unwrap_or(1.0);
    speed
}

/// Bone influences of each vertex `add_mesh` copies from `m`, in the same
/// order. Index bytes go through the submesh palette to a skin slot: slot 0
/// is `view` (the bone showing the mesh), slot k is `SKIN` name k-1. The last
/// weight is implied (1 - the stored ones).
fn influences(m: &Mesh, sk: &Skeleton, view: usize) -> Vec<([u16; 3], [f32; 3])> {
    let slots: Vec<usize> = std::iter::once(view).chain(m.bones.iter().map(|n| sk.find(n).unwrap_or(view))).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for sm in &m.submeshes {
        if !seen.insert((sm.first_vertex, sm.vertex_count, sm.format)) {
            continue;
        }
        let l = VertexLayout::from_format(sm.format);
        for i in sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize {
            let (Some(bi), Some((wo, wn))) = (l.bone_indices, l.weights) else {
                out.push(([view as u16, 0, 0], [1.0, 0.0, 0.0]));
                continue;
            };
            let raw = m.vertex(i);
            let mut bones = [view as u16; 3];
            let mut weights = [0f32; 3];
            let mut rest = 1.0;
            for k in 0..(wn + 1).min(3) {
                let slot = sm.bone_palette.get(raw[bi + k] as usize).copied().unwrap_or(0) as usize;
                bones[k] = slots.get(slot).copied().unwrap_or(view) as u16;
                weights[k] = if k < wn { f32::from_le_bytes(raw[wo + 4 * k..wo + 4 * k + 4].try_into().unwrap_or([0; 4])) } else { rest };
                rest -= weights[k];
            }
            out.push((bones, weights));
        }
    }
    out
}

/// Resolve `rel` (`../x`, `/abs`, `x`) against folder `dir`.
fn join(dir: &str, rel: &str) -> String {
    if let Some(abs) = rel.strip_prefix('/') {
        return m2_vfs::normalize(abs);
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    m2_vfs::normalize(&parts.join("/"))
}

/// Entity name -> definition file, for every `.def` in the install.
/// `entity/.../NAME/NAME.def` wins over a loose `.../NAME.def`.
pub struct DefIndex {
    paths: HashMap<String, String>,
}

impl DefIndex {
    pub fn new(vfs: &Vfs) -> Self {
        let mut paths: HashMap<String, String> = HashMap::new();
        for n in vfs.names() {
            let Some(stem) = n.strip_suffix(".def") else { continue };
            let Some((dir, name)) = stem.rsplit_once('/') else { continue };
            let own_folder = dir.rsplit('/').next() == Some(name);
            match paths.get(name) {
                Some(p) if !own_folder || p.rsplit_once('/').and_then(|(d, _)| d.rsplit('/').next()) == Some(name) => {}
                _ => {
                    paths.insert(name.to_owned(), n.to_owned());
                }
            }
        }
        DefIndex { paths }
    }

    pub fn path(&self, name: &str) -> Option<&str> {
        self.paths.get(&name.to_ascii_lowercase()).map(String::as_str)
    }
}

/// What the renderer needs from a `.def`: its constrain mode, flags and
/// whether it is an effect.
#[derive(Clone, Debug, Default)]
pub struct DefInfo {
    pub path: Option<String>,
    pub constrain: Option<String>,
    pub flags: Vec<String>,
    /// The root is `{fx ...}`.
    pub fx: bool,
    /// `{"shadow/caster" 0}` (eView::DDA_Handle scene.dll 0x1002a6d0): its
    /// views cast no sun shadow (water, patches, missiles, fx meshes).
    pub no_shadow_cast: bool,
    /// `{"shadow/receiver" 0}`: its views receive none (water, many trees).
    pub no_shadow_receive: bool,
    /// A building: what decides how its pieces show.
    pub building: Option<BuildingDef>,
    /// A building piece: its def flags.
    pub piece: Option<PieceDef>,
    /// `{xform scale S}` of the def: the entity's scale unless the map gives
    /// one (eEntity::LoadIt, scene.dll 0x10002730, stores it at +0x60). The
    /// castle's is 0.6, heroes' 1.0 to 1.45.
    pub scale: Option<f32>,
    /// A moving UV animation of the def (lava patches, water, fx meshes)
    /// and the view it moves.
    pub uv_anim: Option<(String, UvAnim)>,
    /// `materials/luminosity/*` overrides of the def.
    pub lum: LumOverride,
}

impl DefInfo {
    pub fn load(vfs: &Vfs, path: Option<&str>) -> DefInfo {
        let mut info = DefInfo { path: path.map(str::to_owned), ..Default::default() };
        let Some(doc) = path.and_then(|p| vfs.read(p).ok()).and_then(|d| m2_sdl::parse(&d).ok()) else { return info };
        for root in doc.nodes() {
            if root.name.eq_ignore_ascii_case("fx") {
                info.fx = true;
            }
            if let Some(c) = root.child("constrain").and_then(|c| c.value(0)).and_then(Value::as_str) {
                info.constrain = Some(c.to_ascii_lowercase());
            }
            if let Some(f) = root.child("flags") {
                info.flags.extend(f.values().filter_map(Value::as_str).map(str::to_ascii_lowercase));
            }
            shadow_keys(root, &mut info);
            if let Some(k) = def_scale(root) {
                info.scale = Some(k);
            }
            if info.uv_anim.is_none() {
                info.uv_anim = UvAnim::parse_view(root);
            }
            LumOverride::parse(root, &mut info.lum);
        }
        info.building = BuildingDef::parse(&doc);
        info.piece = PieceDef::parse(&doc);
        info
    }

    /// CAST and RECEIVE unless the definition turns them off.
    pub fn shadow_flags(&self) -> u32 {
        let mut f = flags::SHADOW;
        if self.no_shadow_cast {
            f &= !flags::CAST;
        }
        if self.no_shadow_receive {
            f &= !flags::RECEIVE;
        }
        f
    }
}

/// The `{xform ... scale S ...}` (or `{scale S}`) directly under a def root.
pub fn def_scale(root: &m2_sdl::Node) -> Option<f32> {
    root.children().filter_map(def_scale_of).last()
}

/// The scale one `xform` / `scale` node of a def root sets.
pub fn def_scale_of(c: &m2_sdl::Node) -> Option<f32> {
    if c.name.eq_ignore_ascii_case("xform") {
        let vals: Vec<&Value> = c.values().collect();
        vals.chunks(2)
            .filter_map(|kv| match kv {
                [n, v] if n.as_str().is_some_and(|n| n.eq_ignore_ascii_case("scale")) => v.as_f64().map(|v| v as f32),
                _ => None,
            })
            .last()
    } else if c.name.eq_ignore_ascii_case("scale") {
        c.value(0).and_then(Value::as_f64).map(|v| v as f32)
    } else {
        None
    }
}

/// The view DDA keys `"shadow/caster"` and `"shadow/receiver"` anywhere in a
/// definition (they sit in `{skeleton ..}`, often from an include such as
/// `/properties/skeleton_no_all_shadow.inc`).
fn shadow_keys(n: &m2_sdl::Node, info: &mut DefInfo) {
    let off = |c: &m2_sdl::Node| c.value(0).and_then(Value::as_f64).is_some_and(|v| v == 0.0);
    if n.name.eq_ignore_ascii_case("shadow/caster") && off(n) {
        info.no_shadow_cast = true;
    }
    if n.name.eq_ignore_ascii_case("shadow/receiver") && off(n) {
        info.no_shadow_receive = true;
    }
    // The same keys as a sublevel: {shadow {caster 0} {receiver 0}}.
    if n.name.eq_ignore_ascii_case("shadow") {
        if n.children().any(|c| c.name.eq_ignore_ascii_case("caster") && off(c)) {
            info.no_shadow_cast = true;
        }
        if n.children().any(|c| c.name.eq_ignore_ascii_case("receiver") && off(c)) {
            info.no_shadow_receive = true;
        }
    }
    for c in n.children() {
        shadow_keys(c, info);
    }
}

/// Row 1 negated: what eLinker::UpdatePosition applies to a bone matrix.
const LINK_MIRROR: Matrix34 = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };

/// Loads the def info and model of entity def `key` (lower case) once.
fn ensure_def(vfs: &Vfs, defs: &DefIndex, key: &str, models: &mut HashMap<String, Option<Model>>, infos: &mut HashMap<String, DefInfo>) {
    if infos.contains_key(key) {
        return;
    }
    let info = DefInfo::load(vfs, defs.path(key));
    let model = if info.fx { None } else { info.path.as_deref().and_then(|p| p.rsplit_once('/')).and_then(|(d, _)| Model::load(vfs, d)) };
    models.insert(key.to_owned(), model);
    infos.insert(key.to_owned(), info);
}

struct Placement<'a> {
    all: &'a Instances,
    by_id: &'a HashMap<i64, usize>,
    link_of: &'a HashMap<i64, &'a m2_world::Link>,
    hm: &'a m2_terrain::Heightmap,
    water: f32,
    defs: &'a DefIndex,
    vfs: &'a Vfs,
}

impl Placement<'_> {
    /// World matrix of entity `i`, resolving links to bones of their parents
    /// and the constrain mode (`water` sits at the water altitude,
    /// GetPlacementDefault scene.dll 0x100036e0).
    fn resolve(
        &self,
        i: usize,
        models: &mut HashMap<String, Option<Model>>,
        infos: &mut HashMap<String, DefInfo>,
        world: &mut Vec<Option<Matrix34>>,
        depth: u32,
    ) -> Option<Matrix34> {
        if let Some(w) = world[i] {
            return Some(w);
        }
        let e = &self.all.entities[i];
        let key = e.def.to_ascii_lowercase();
        ensure_def(self.vfs, self.defs, &key, models, infos);
        let constrain = e.constrain.as_deref().map(str::to_ascii_lowercase).or_else(|| infos[&key].constrain.clone());
        let link = e.id.and_then(|id| self.link_of.get(&id));
        // The def's scale unless the map gave one.
        let scaled;
        let e = match infos[&key].scale {
            Some(k) if !e.scale_given => {
                scaled = Entity { scale: k, ..e.clone() };
                &scaled
            }
            _ => e,
        };
        let w = match (link, e.xy) {
            (Some(l), _) if depth < 16 => {
                let p = *self.by_id.get(&l.parent)?;
                let pw = self.resolve(p, models, infos, world, depth + 1)?;
                let pkey = self.all.entities[p].def.to_ascii_lowercase();
                let bone = models.get(&pkey).and_then(|m| m.as_ref()).and_then(|m| {
                    let b = m.skeleton.find(&l.bone)?;
                    Some(m.skeleton.world()[b])
                });
                // eLinker::UpdatePosition (scene.dll 0x1008b9f0): the child's
                // matrix is the bone's world matrix with row 1 negated. That
                // cancels the y mirror of the child's own model root, so its
                // vertices pass through one mirror (the parent's root), like a
                // model placed on its own; without it linked meshes come out
                // mirrored and inside out. (No resource names a `handlebone`,
                // the other branch.)
                e.matrix(0.0).then(&LINK_MIRROR).then(&bone.unwrap_or(Matrix34::IDENTITY).then(&pw))
            }
            (_, Some([x, y])) => {
                let ground = match constrain.as_deref() {
                    Some("water") => self.water,
                    Some("zero") => 0.0,
                    _ => self.hm.ground(x, y),
                };
                e.matrix(ground)
            }
            _ => return None,
        };
        world[i] = Some(w);
        Some(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_keys_turn_off_casting_and_receiving() {
        let flags_of = |src: &str| {
            let doc = m2_sdl::parse(src.as_bytes()).unwrap();
            let mut info = DefInfo::default();
            for n in doc.nodes() {
                shadow_keys(n, &mut info);
            }
            info.shadow_flags()
        };
        assert_eq!(flags_of(r#"{entity {skeleton {"shadow/caster" 0} {"shadow/receiver" 0}}}"#), 0);
        assert_eq!(flags_of(r#"{entity {skeleton {"shadow/receiver" 0}}}"#), flags::CAST);
        assert_eq!(flags_of(r#"{entity {skeleton {shadow {caster 0}}}}"#), flags::RECEIVE);
        assert_eq!(flags_of(r#"{entity {skeleton {"shadow/caster" 1}}}"#), flags::SHADOW);
        assert!(Layer::Ground.shadow_caster() && Layer::Water.shadow_caster());
        assert!(!Layer::GroundDecal.shadow_caster() && !Layer::Background.shadow_caster());
    }

    #[test]
    fn uv_animation_scrolls_and_wraps() {
        let doc = m2_sdl::parse(br#"{entity {Skeleton {animation {uv "run_01" {view "lava_01"} {shiftV 0 1 -0.001 random_start_phase}}}}}"#).unwrap();
        let a = doc.nodes().find_map(UvAnim::parse).unwrap();
        assert!(a.u.is_none());
        let v = a.v.unwrap();
        assert_eq!((v.from, v.to, v.random_start, v.pingpong), (0.0, 1.0, true, false));
        assert!((v.speed + 0.05).abs() < 1e-6);
        // -0.05 a second through [0, 1): 20 s a round.
        assert!((v.at(2.0, 0.0) - 0.9).abs() < 1e-4);
        assert!((v.at(22.0, 0.0) - 0.9).abs() < 1e-3);
        let pp = UvShift { from: 0.0, to: 1.0, speed: 0.5, pingpong: true, random_start: false };
        assert!((pp.at(3.0, 0.0) - 0.5).abs() < 1e-5);
        // A view with no shift does not move.
        let still = m2_sdl::parse(br#"{entity {animation {uv "run" {view "water"}}}}"#).unwrap();
        assert!(still.nodes().find_map(UvAnim::parse).is_none());
    }

    #[test]
    fn layers_follow_blend_modes() {
        assert_eq!(layer_for(None, Blend::None), Layer::EntityOpaque);
        assert_eq!(layer_for(None, Blend::Test), Layer::EntityAlphaTest);
        assert_eq!(layer_for(None, Blend::Add), Layer::Alpha);
        assert_eq!(layer_for(Layer::parse("water"), Blend::Blend), Layer::Water);
        assert_eq!(layer_for(Layer::parse("alphazwrite"), Blend::Blend), Layer::Alpha);
        assert_eq!(layer_for(Layer::parse("entity"), Blend::None), Layer::EntityOpaque);
        assert!(Layer::ALL.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn alpha_test_per_mode() {
        let mut d = DrawMaterial::simple(None);
        d.set_blend(Blend::Test, 200);
        assert_eq!((d.flags & flags::TEST != 0, d.alpharef), (true, 200));
        d.set_blend(Blend::Blend, 200);
        assert_eq!((d.flags & flags::TEST != 0, d.alpharef), (true, 0));
        // SetupBlend (render.dll 0x10019e10): modes 3..5 test GREATER 0, MOD2X does not.
        d.set_blend(Blend::Add, 200);
        assert_eq!((d.flags & flags::TEST != 0, d.alpharef), (true, 0));
        d.set_blend(Blend::Sub, 200);
        assert_eq!((d.flags & flags::TEST != 0, d.alpharef), (true, 0));
        d.set_blend(Blend::Mod2x, 200);
        assert_eq!(d.flags & (flags::TEST | flags::HAZE_BLACK), flags::HAZE_BLACK);
    }
}
